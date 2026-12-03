use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
};

use serde::Deserialize;

use crate::{
    images::{ImageStore, MAX_IMAGE_SIZE},
    questions::NewQuestion,
};

use super::{MAX_EXPANDED, latex};

const MAX_QUESTIONS: usize = 100;
const MAX_IMAGES: usize = 8;
const MAX_TEXT_BYTES: usize = 64 * 1024;
const ANSWER_MARKER: &str = "% SHITPOOL-ANSWER";

#[derive(Default)]
struct Files {
    tex: Option<FileRange>,
    metadata: Option<FileRange>,
    images: HashMap<String, FileRange>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    category: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    notes: String,
}

pub(super) struct Draft {
    pub questions: Vec<NewQuestion>,
    pub images: BTreeMap<String, FileRange>,
    pub image_file: File,
}

#[derive(Clone, Copy)]
pub(super) struct FileRange {
    pub offset: u64,
    pub length: usize,
}

impl FileRange {
    fn read(self, input: &mut (impl Read + Seek)) -> std::io::Result<Vec<u8>> {
        input.seek(SeekFrom::Start(self.offset))?;
        let mut data = vec![0; self.length];
        input.read_exact(&mut data)?;
        Ok(data)
    }
}

pub(super) fn parse(mut input: impl Read + Seek) -> Result<Draft, String> {
    let mut grouped = BTreeMap::<(String, i32), Files>::new();
    let mut paths = BTreeSet::new();
    let file_end = input
        .seek(SeekFrom::End(0))
        .map_err(|_| "invalid_archive")?;
    input.rewind().map_err(|_| "invalid_archive")?;
    while let Some((name, range)) = file(&mut input, file_end).map_err(|_| "invalid_archive")? {
        if !paths.insert(name.clone()) {
            return Err(format!("duplicate_archive_path {name}"));
        }
        let mut parts = name.split('/');
        let source = parts
            .next()
            .filter(|part| valid_component(part))
            .ok_or("invalid_archive_path")?;
        let ordinal = parts.next().ok_or("invalid_archive_path")?;
        let number: i32 = ordinal
            .parse()
            .map_err(|_| format!("invalid_original_number {name}"))?;
        if number <= 0 || ordinal != number.to_string() {
            return Err(format!("invalid_original_number {name}"));
        }
        let filename = parts
            .next()
            .filter(|part| valid_component(part))
            .ok_or("invalid_archive_path")?;
        let files = grouped.entry((source.to_owned(), number)).or_default();
        match (filename, parts.next(), parts.next()) {
            ("images", Some(image), None)
                if valid_component(image) && files.images.len() < MAX_IMAGES =>
            {
                files.images.insert(image.to_owned(), range);
            }
            (name, None, None)
                if name.ends_with(".tex")
                    && files.tex.is_none()
                    && range.length <= MAX_TEXT_BYTES =>
            {
                files.tex = Some(range);
            }
            (name, None, None)
                if name.ends_with(".md")
                    && files.metadata.is_none()
                    && range.length <= MAX_TEXT_BYTES =>
            {
                files.metadata = Some(range);
            }
            _ => return Err(format!("unexpected_archive_file {name}")),
        }
        if grouped.len() > MAX_QUESTIONS {
            return Err("too_many_questions".into());
        }
    }
    if grouped.is_empty() {
        return Err("empty_archive".into());
    }
    let mut draft = Draft {
        questions: Vec::new(),
        images: BTreeMap::new(),
        image_file: tempfile::tempfile().map_err(|_| "archive_reader_unavailable")?,
    };
    for ((source, number), files) in grouped {
        let question = normalize(&source, number, files, &mut input, &mut draft)
            .map_err(|error| format!("{source}/{number} · {error}"))?;
        draft.questions.push(question);
    }
    Ok(draft)
}

fn normalize(
    source: &str,
    number: i32,
    files: Files,
    input: &mut (impl Read + Seek),
    draft: &mut Draft,
) -> Result<NewQuestion, String> {
    let tex = text(input, files.tex).ok_or("missing_or_invalid_tex")?;
    let metadata = text(input, files.metadata).ok_or("missing_or_invalid_markdown")?;
    let json = metadata
        .trim()
        .strip_prefix("\x60\x60\x60json")
        .and_then(|text| text.strip_suffix("\x60\x60\x60"))
        .ok_or("invalid_metadata_json")?;
    let metadata: Metadata = serde_json::from_str(json).map_err(|_| "invalid_metadata_json")?;
    if metadata
        .tags
        .iter()
        .any(|tag| tag.trim().is_empty() || tag.contains([',', '，']))
    {
        return Err("invalid_tags".into());
    }

    let mut stem = String::new();
    let mut answer = String::new();
    let mut in_answer = false;
    for line in tex.split_inclusive('\n') {
        if line.trim() == ANSWER_MARKER {
            if in_answer {
                return Err("duplicate_answer_marker".into());
            }
            in_answer = true;
        } else if in_answer {
            answer.push_str(line);
        } else {
            stem.push_str(line);
        }
    }
    let mut named = HashMap::new();
    let mut register_image = |name: &str| {
        if let Some(saved) = named.get(name) {
            return Ok::<_, String>(String::clone(saved));
        }
        let range = files
            .images
            .get(name)
            .ok_or_else(|| format!("missing_image {name}"))?;
        let bytes = range.read(input).map_err(|_| "invalid_archive")?;
        let image =
            ImageStore::prepare_public(&bytes).map_err(|_| format!("invalid_image {name}"))?;
        let saved = image.name.clone();
        named.insert(name.to_owned(), saved.clone());
        if let std::collections::btree_map::Entry::Vacant(entry) = draft.images.entry(saved.clone())
        {
            let offset = draft
                .image_file
                .stream_position()
                .map_err(|_| "archive_reader_unavailable")?;
            let length = image.data.len();
            if offset + length as u64 > MAX_EXPANDED as u64 {
                return Err("expanded_archive_too_large".into());
            }
            draft
                .image_file
                .write_all(&image.data)
                .map_err(|_| "archive_reader_unavailable")?;
            entry.insert(FileRange { offset, length });
        }
        Ok(saved)
    };
    let stem = latex::rewrite(&stem, &mut register_image)?;
    let answer = latex::rewrite(&answer, &mut register_image)?;
    if files.images.len() != named.len() {
        return Err("unreferenced_image".into());
    }
    NewQuestion {
        category: metadata.category,
        source: source.to_owned(),
        original_number: Some(number),
        stem,
        answer,
        notes: metadata.notes,
        tags: metadata.tags.join(","),
    }
    .validated()
    .map_err(str::to_owned)
}

fn text(input: &mut (impl Read + Seek), range: Option<FileRange>) -> Option<String> {
    let mut data = range?.read(input).ok()?;
    if data.starts_with(b"\xef\xbb\xbf") {
        data.drain(..3);
    }
    String::from_utf8(data).ok()
}

fn valid_component(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && part.trim() == part
        && !part.contains(['\\', ':'])
        && !part.chars().any(char::is_control)
}

fn file(
    input: &mut (impl Read + Seek),
    file_end: u64,
) -> std::io::Result<Option<(String, FileRange)>> {
    let mut header = [0; 8];
    if input.stream_position()? == file_end {
        return Ok(None);
    }
    input.read_exact(&mut header)?;
    let (name_len, length) = header.split_first_chunk::<4>().unwrap();
    let name_len = u32::from_be_bytes(*name_len) as usize;
    let length = u32::from_be_bytes(length.try_into().unwrap()) as usize;
    let invalid = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    if name_len == 0 || name_len > 2048 || length > MAX_IMAGE_SIZE {
        return Err(invalid());
    }
    let mut name = vec![0; name_len];
    input.read_exact(&mut name)?;
    let name = String::from_utf8(name).map_err(|_| invalid())?;
    let offset = input.stream_position()?;
    if offset + length as u64 > file_end {
        return Err(invalid());
    }
    input.seek(SeekFrom::Start(offset + length as u64))?;
    Ok(Some((name, FileRange { offset, length })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(buffer: &mut Vec<u8>, name: &str, data: &[u8]) {
        buffer.extend_from_slice(&(name.len() as u32).to_be_bytes());
        buffer.extend_from_slice(&(data.len() as u32).to_be_bytes());
        buffer.extend_from_slice(name.as_bytes());
        buffer.extend_from_slice(data);
    }

    #[test]
    fn retains_question_order_answer_and_registered_image() {
        let mut input = Vec::new();
        for (number, body) in [
            (10, "题干。"),
            (
                2,
                "题干 $x^2$。\n\\includegraphics{images/a.png}\n% SHITPOOL-ANSWER\n答 $2$。",
            ),
        ] {
            add(
                &mut input,
                &format!("模拟卷/{number}/question.tex"),
                body.as_bytes(),
            );
            add(
                &mut input,
                &format!("模拟卷/{number}/metadata.md"),
                "\x60\x60\x60json\n{\"category\":\"数学\",\"tags\":[\"极限\"]}\n\x60\x60\x60"
                    .as_bytes(),
            );
        }
        add(
            &mut input,
            "模拟卷/2/images/a.png",
            &crate::images::test_png(),
        );
        let parsed = parse(std::io::Cursor::new(input)).unwrap();
        assert_eq!(parsed.questions[0].original_number, Some(2));
        assert_eq!(parsed.questions[1].original_number, Some(10));
        assert_eq!(parsed.questions[0].answer, "答 $2$。");
        let saved = parsed.images.keys().next().unwrap();
        assert!(
            parsed.questions[0]
                .stem
                .contains(&format!("images/{saved}"))
        );
        assert_eq!(parsed.images.len(), 1);
    }

    #[test]
    fn rejects_out_of_tree_paths_and_unsafe_or_missing_references() {
        let mut input = Vec::new();
        add(&mut input, "../1/question.tex", "题干".as_bytes());
        assert!(
            matches!(parse(std::io::Cursor::new(input)), Err(e) if e == "invalid_archive_path")
        );

        let no_images = |_: &str| Err("missing_image".to_owned());
        assert!(
            matches!(latex::rewrite(r"\includegraphics{images/unknown.png}", no_images), Err(e) if e == "missing_image")
        );
        assert!(
            matches!(latex::rewrite(r"\includegraphics{../file.png}", no_images), Err(e) if e == "invalid_image_reference")
        );
        assert!(latex::rewrite(r"\begin{document}Math\end{document}", no_images).is_err());
        assert!(latex::rewrite(r"\invalidCommand{example}", no_images).is_err());
        assert!(latex::rewrite(r"$x^^41$", no_images).is_err());
    }
}
