use std::{env, io::Write, path::PathBuf, process::Stdio, time::Duration};

use tokio::{io::AsyncReadExt, process::Command};

use super::MAX_UPLOAD;

const MAX_OUTPUT: u64 = 36 * 1024 * 1024;

pub(super) async fn unpack(archive: Vec<u8>) -> Result<Vec<u8>, String> {
    let input = tokio::task::spawn_blocking(move || {
        let mut file = tempfile::tempfile()?;
        file.write_all(&archive)?;
        use std::io::{Seek, SeekFrom};
        file.seek(SeekFrom::Start(0))?;
        Ok::<_, std::io::Error>(file)
    })
    .await
    .map_err(|_| "archive_reader_unavailable")?
    .map_err(|_| "archive_reader_unavailable")?;

    let python = if cfg!(windows) { "python" } else { "python3" };
    let helper = env::var_os("SHIT_POOL_ARCHIVE_HELPER").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("imports/read_archive.py"),
        PathBuf::from,
    );
    let mut command = Command::new(python);
    command
        .arg("-I")
        .arg(helper)
        .env_clear()
        .env("LANG", "C.UTF-8")
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for name in ["PATH", "SystemRoot", "WINDIR"] {
        if let Some(value) = env::var_os(name) {
            command.env(name, value);
        }
    }
    let mut process = command.spawn().map_err(|_| "archive_reader_unavailable")?;
    let mut output = process.stdout.take().unwrap().take(MAX_OUTPUT + 1);
    let mut errors = process.stderr.take().unwrap().take(4096);
    let mut data = Vec::new();
    let mut message = String::new();
    let status = tokio::time::timeout(Duration::from_secs(30), async {
        tokio::try_join!(
            output.read_to_end(&mut data),
            errors.read_to_string(&mut message),
            process.wait()
        )
        .map(|(_, _, status)| status)
    })
    .await
    .map_err(|_| "archive_read_timeout")?
    .map_err(|_| "archive_reader_unavailable")?;
    if !status.success() {
        return Err(match message.as_str() {
            "invalid_archive"
            | "unsupported_archive_entry"
            | "too_many_archive_entries"
            | "invalid_archive_path"
            | "expanded_archive_too_large"
            | "archive_too_large" => message,
            "archive_reader_unavailable" => message,
            _ => "invalid_archive".into(),
        });
    }
    if data.len() as u64 > MAX_OUTPUT {
        return Err("expanded_archive_too_large".into());
    }
    Ok(data)
}

pub(crate) fn supported(data: &[u8]) -> bool {
    data.len() <= MAX_UPLOAD
        && [
            b"PK\x03\x04".as_slice(),
            b"7z\xbc\xaf\x27\x1c",
            b"Rar!\x1a\x07\x00",
            b"Rar!\x1a\x07\x01\x00",
        ]
        .into_iter()
        .any(|signature| data.starts_with(signature))
}
