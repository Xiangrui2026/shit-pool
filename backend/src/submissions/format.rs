use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
};

use serde::{Deserialize, Serialize};

use crate::{
    images::{ImageStore, MAX_IMAGE_SIZE},
    questions::{NewQuestion, NewSolution},
};

use super::{MAX_EXPANDED, latex};

const MAX_QUESTIONS: usize = 100;
const MAX_IMAGES: usize = 8;
const MAX_SOLUTIONS: usize = 8;
const MAX_TEXT_BYTES: usize = 64 * 1024;
const ANSWER_MARKER: &str = "% SHITPOOL-ANSWER";

#[derive(Default)]
struct Files {
    tex: Option<FileRange>,
    metadata: Option<FileRange>,
    images: HashMap<String, FileRange>,
    solutions: HashMap<String, FileRange>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    category: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    solutions: Vec<SolutionMetadata>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SolutionMetadata {
    file: String,
    title: String,
    #[serde(default)]
    make_default: bool,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct DraftQuestion {
    pub question: NewQuestion,
    pub solutions: Vec<NewSolution>,
}

pub(super) struct Draft {
    pub questions: Vec<DraftQuestion>,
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
            ("solutions", Some(solution), None)
                if solution_filename(solution) && range.length <= MAX_TEXT_BYTES =>
            {
                if files.solutions.len() >= MAX_SOLUTIONS {
                    return Err(format!("{source}/{number} · too_many_solutions"));
                }
                files.solutions.insert(solution.to_owned(), range);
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
) -> Result<DraftQuestion, String> {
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

    let (stem, legacy) = split_legacy(&tex)?;
    if legacy.is_some() && (!metadata.solutions.is_empty() || !files.solutions.is_empty()) {
        return Err("mixed_solution_formats".into());
    }
    let declared_solutions = read_solutions(input, files.solutions, metadata.solutions)?;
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
    let stem = latex::rewrite(stem, &mut register_image)?;
    let mut solutions = Vec::new();
    if let Some(body) = legacy {
        let body = latex::rewrite(body, &mut register_image)?;
        if !body.is_empty() {
            solutions.push(
                NewSolution {
                    title: "默认解答".into(),
                    body,
                    make_default: true,
                }
                .validated()?,
            );
        }
    }
    for (file, mut solution) in declared_solutions {
        solution.body = latex::rewrite(&solution.body, &mut register_image)
            .map_err(|error| format!("{file} · {error}"))?;
        solutions.push(
            solution
                .validated()
                .map_err(|error| format!("{file} · {error}"))?,
        );
    }
    if files.images.len() != named.len() {
        return Err("unreferenced_image".into());
    }
    let question = NewQuestion {
        category: metadata.category,
        source: source.to_owned(),
        original_number: Some(number),
        stem,
        answer: String::new(),
        notes: metadata.notes,
        tags: metadata.tags.join(","),
    }
    .validated()
    .map_err(str::to_owned)?;
    Ok(DraftQuestion {
        question,
        solutions,
    })
}

fn read_solutions(
    input: &mut (impl Read + Seek),
    mut files: HashMap<String, FileRange>,
    manifest: Vec<SolutionMetadata>,
) -> Result<Vec<(String, NewSolution)>, String> {
    if manifest.len() > MAX_SOLUTIONS {
        return Err("too_many_solutions".into());
    }
    let mut solutions = Vec::with_capacity(manifest.len());
    let mut filenames = BTreeSet::new();
    let mut preferred = false;
    for item in manifest {
        if !solution_filename(&item.file) {
            return Err(format!("invalid_solution_filename {}", item.file));
        }
        if !filenames.insert(item.file.clone()) {
            return Err(format!("duplicate_solution_file {}", item.file));
        }
        if item.make_default && std::mem::replace(&mut preferred, true) {
            return Err("multiple_default_solutions".into());
        }
        let range = files
            .remove(&item.file)
            .ok_or_else(|| format!("missing_solution_file {}", item.file))?;
        let body = text(input, Some(range))
            .ok_or_else(|| format!("invalid_solution_tex {}", item.file))?;
        solutions.push((
            item.file,
            NewSolution {
                title: item.title,
                body,
                make_default: item.make_default,
            },
        ));
    }
    if let Some(unlisted) = files.keys().min() {
        return Err(format!("unlisted_solution_file {unlisted}"));
    }
    if !preferred && let Some((_, first)) = solutions.first_mut() {
        first.make_default = true;
    }
    Ok(solutions)
}

fn split_legacy(tex: &str) -> Result<(&str, Option<&str>), &'static str> {
    let mut offset = 0;
    let mut marker = None;
    for line in tex.split_inclusive('\n') {
        if line.trim() == ANSWER_MARKER && marker.replace((offset, offset + line.len())).is_some() {
            return Err("duplicate_answer_marker");
        }
        offset += line.len();
    }
    Ok(match marker {
        Some((start, end)) => (&tex[..start], Some(&tex[end..])),
        None => (tex, None),
    })
}

fn solution_filename(name: &str) -> bool {
    name.len() <= 100
        && name.ends_with(".tex")
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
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
        assert_eq!(parsed.questions[0].question.original_number, Some(2));
        assert_eq!(parsed.questions[1].question.original_number, Some(10));
        assert_eq!(parsed.questions[0].solutions[0].body, "答 $2$。");
        assert!(parsed.questions[1].solutions.is_empty());
        let saved = parsed.images.keys().next().unwrap();
        assert!(
            parsed.questions[0]
                .question
                .stem
                .contains(&format!("images/{saved}"))
        );
        assert_eq!(parsed.images.len(), 1);
    }

    fn solution_fixture(manifest: &str, stem: &str) -> Vec<u8> {
        let mut input = Vec::new();
        let prefix = "练习/1/";
        for (name, data) in [
            ("question.tex", stem.as_bytes()),
            ("metadata.md", format!("\x60\x60\x60json\n{{\"category\":\"数学\",\"solutions\":{manifest}}}\n\x60\x60\x60").as_bytes()),
            ("solutions/alternate.tex", r"另一解。\includegraphics{images/a.png}".as_bytes()),
            ("solutions/reference.tex", "参考解法 $x=2$。".as_bytes()),
        ] {
            add(&mut input, &format!("{prefix}{name}"), data);
        }
        add(
            &mut input,
            &format!("{prefix}images/a.png"),
            &crate::images::test_png(),
        );
        input
    }

    #[test]
    fn keeps_independent_solutions_in_manifest_order_with_answer_only_images() {
        let manifest = r#"[
            {"file":"alternate.tex","title":"另一解"},
            {"file":"reference.tex","title":"参考解法","make_default":true}
        ]"#;
        let draft = parse(std::io::Cursor::new(solution_fixture(manifest, "题干。"))).unwrap();
        let item = &draft.questions[0];
        assert_eq!(item.question.stem, "题干。");
        assert!(item.question.answer.is_empty());
        assert_eq!(item.solutions.len(), 2);
        assert_eq!(item.solutions[0].title, "另一解");
        assert!(!item.solutions[0].make_default);
        assert!(item.solutions[1].make_default);
        let saved = draft.images.keys().next().unwrap();
        assert!(item.solutions[0].body.contains(&format!("images/{saved}")));

        let without_default = manifest.replace(",\"make_default\":true", "");
        let draft = parse(std::io::Cursor::new(solution_fixture(
            &without_default,
            "题干。",
        )))
        .unwrap();
        assert!(draft.questions[0].solutions[0].make_default);
    }

    #[test]
    fn rejects_mixed_formats_and_inconsistent_solution_manifests() {
        let both =
            r#"[{"file":"alternate.tex","title":"甲"},{"file":"reference.tex","title":"乙"}]"#;
        let multiple_default =
            both.replace(".tex\",\"title\"", ".tex\",\"make_default\":true,\"title\"");
        for (manifest, stem, expected) in [
            (
                both,
                "题干。\n% SHITPOOL-ANSWER\n旧答案",
                "mixed_solution_formats",
            ),
            (
                multiple_default.as_str(),
                "题干。",
                "multiple_default_solutions",
            ),
            (
                r#"[{"file":"reference.tex","title":"乙"}]"#,
                "题干。",
                "unlisted_solution_file alternate.tex",
            ),
            (
                r#"[{"file":"missing.tex","title":"缺失"}]"#,
                "题干。",
                "missing_solution_file missing.tex",
            ),
        ] {
            let error = parse(std::io::Cursor::new(solution_fixture(manifest, stem)))
                .err()
                .unwrap();
            assert!(error.ends_with(expected), "{error}");
        }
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
