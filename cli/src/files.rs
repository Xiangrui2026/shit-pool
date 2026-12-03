use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

use crate::error::{CliError, Result};

pub(crate) fn read_image(path: &Path) -> Result<Vec<u8>> {
    read_file(path, 8, "image")
}

pub(crate) fn read_archive(path: &Path) -> Result<Vec<u8>> {
    read_file(path, 16, "submission archive")
}

fn read_file(path: &Path, max_mib: u64, kind: &str) -> Result<Vec<u8>> {
    let limit = max_mib * 1024 * 1024;
    if !fs::metadata(path).is_ok_and(|metadata| metadata.is_file()) {
        return Err(CliError::io(format!("Provide a regular {kind} file.")));
    }
    let mut data = Vec::new();
    File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_end(&mut data))
        .map_err(|_| CliError::io(format!("Could not read the {kind} file.")))?;
    if data.is_empty() || data.len() as u64 > limit {
        return Err(CliError::usage(format!(
            "Provide a non-empty {kind} up to {max_mib} MiB."
        )));
    }
    Ok(data)
}

pub(crate) fn write_zip(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| {
            CliError::io("Could not create the output file. Existing files are not overwritten.")
        })?;
    if file.write_all(data).is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(CliError::io("Could not write the ZIP file."));
    }
    Ok(())
}
