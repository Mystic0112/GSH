use std::io::Read;
use std::path::Path;

use crate::labels;

const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;

pub(crate) fn read_file(path: &Path) -> Result<(String, Vec<u8>), String> {
    let name = path.file_name().ok_or(labels::CLI_DELIVER_ABSOLUTE_FILE)?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let error = |error| labels::cli_deliver_read_error(path, &error);
    let file = options.open(path).map_err(error)?;
    let metadata = file.metadata().map_err(error)?;
    if !metadata.is_file() {
        return Err(labels::CLI_DELIVER_ABSOLUTE_FILE.into());
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(labels::CLI_DELIVER_TOO_LARGE.into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(labels::CLI_DELIVER_TOO_LARGE.into());
    }
    Ok((name.to_string_lossy().into_owned(), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_regular_files_within_the_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.md");
        std::fs::write(&path, b"hello").unwrap();
        assert_eq!(
            read_file(&path).unwrap(),
            ("report.md".to_owned(), b"hello".to_vec())
        );
        assert!(read_file(dir.path()).is_err());
        std::fs::File::create(&path)
            .unwrap()
            .set_len(MAX_FILE_BYTES + 1)
            .unwrap();
        assert_eq!(read_file(&path).unwrap_err(), labels::CLI_DELIVER_TOO_LARGE);
    }
}
