use mycelium_base::utils::errors::{execution_err, MappedErrors};
use std::{
    fs::File,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

/// Largest secret file the gateway reads: tokens, URLs and PEM chains fit
const MAX_SECRET_FILE_BYTES: u64 = 64 * 1024;

/// systemd sets it to the directory of the unit's credentials
const CREDENTIALS_DIRECTORY: &str = "CREDENTIALS_DIRECTORY";

/// Read a secret from a file
///
/// A relative path is resolved against `$CREDENTIALS_DIRECTORY`. Only a
/// regular file (symlinks followed) of at most 64 KiB, in UTF-8, is accepted;
/// one trailing line ending is trimmed. An empty or blank secret (for example
/// a file caught mid-write) is refused. Errors name the path and the cause,
/// never the content.
pub(crate) fn read_secret_file(path: &str) -> Result<String, MappedErrors> {
    let resolved = resolve_secret_file_path(path)?;

    let metadata = std::fs::metadata(&resolved)
        .or_else(|err| secret_file_error(path, describe_io_error(&err)))?;

    if !metadata.is_file() {
        return secret_file_error(path, "not a regular file".to_string());
    }

    if metadata.len() > MAX_SECRET_FILE_BYTES {
        return secret_file_error(path, too_large());
    }

    let bytes = read_at_most_the_limit(path, &resolved)?;

    let content = String::from_utf8(bytes)
        .or_else(|_| secret_file_error(path, "not UTF-8".to_string()))?;

    let secret = trim_one_line_ending(content);

    if secret.trim().is_empty() {
        return secret_file_error(path, "empty".to_string());
    }

    Ok(secret)
}

fn read_at_most_the_limit(
    path: &str,
    resolved: &Path,
) -> Result<Vec<u8>, MappedErrors> {
    let mut bytes = Vec::new();

    File::open(resolved)
        .and_then(|file| {
            file.take(MAX_SECRET_FILE_BYTES + 1).read_to_end(&mut bytes)
        })
        .or_else(|err| secret_file_error(path, describe_io_error(&err)))?;

    // The file may have grown between the size check and the read
    if bytes.len() as u64 > MAX_SECRET_FILE_BYTES {
        return secret_file_error(path, too_large());
    }

    Ok(bytes)
}

fn resolve_secret_file_path(path: &str) -> Result<PathBuf, MappedErrors> {
    let path_buf = Path::new(path);

    if path_buf.is_absolute() {
        return Ok(path_buf.to_path_buf());
    }

    match std::env::var(CREDENTIALS_DIRECTORY) {
        Ok(directory) if !directory.is_empty() => {
            Ok(Path::new(&directory).join(path_buf))
        }
        _ => secret_file_error(
            path,
            format!(
                "a relative path needs ${CREDENTIALS_DIRECTORY}, which is not \
                 set"
            ),
        ),
    }
}

fn trim_one_line_ending(mut content: String) -> String {
    let ending = match () {
        _ if content.ends_with("\r\n") => 2,
        _ if content.ends_with('\n') => 1,
        _ => 0,
    };

    content.truncate(content.len() - ending);
    content
}

fn describe_io_error(err: &std::io::Error) -> String {
    match err.kind() {
        ErrorKind::NotFound => "not found".to_string(),
        ErrorKind::PermissionDenied => "permission denied".to_string(),
        _ => err.to_string(),
    }
}

fn too_large() -> String {
    format!("larger than {MAX_SECRET_FILE_BYTES} bytes")
}

fn secret_file_error<T>(path: &str, cause: String) -> Result<T, MappedErrors> {
    execution_err(format!("Could not read secret file {path}: {cause}"))
        .as_error()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn scratch_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "myc-secret-file-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &Path, name: &str, content: &[u8]) -> String {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path.to_str().unwrap().to_string()
    }

    fn message(result: Result<String, MappedErrors>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn reads_the_content_and_trims_one_line_ending() {
        let dir = scratch_dir();

        assert_eq!(
            read_secret_file(&write(&dir, "lf", b"secret-01\n")).unwrap(),
            "secret-01"
        );
        assert_eq!(
            read_secret_file(&write(&dir, "crlf", b"secret-02\r\n")).unwrap(),
            "secret-02"
        );
        assert_eq!(
            read_secret_file(&write(&dir, "two", b"secret-03\n\n")).unwrap(),
            "secret-03\n"
        );
        assert_eq!(
            read_secret_file(&write(&dir, "spaces", b" secret-04 ")).unwrap(),
            " secret-04 "
        );
    }

    #[test]
    fn rereads_a_changed_file() {
        let dir = scratch_dir();
        let path = write(&dir, "rotated", b"before");

        assert_eq!(read_secret_file(&path).unwrap(), "before");

        write(&dir, "rotated", b"after");

        assert_eq!(read_secret_file(&path).unwrap(), "after");
    }

    #[test]
    fn refuses_a_file_larger_than_the_limit() {
        let dir = scratch_dir();
        let big = vec![b'a'; MAX_SECRET_FILE_BYTES as usize + 1];
        let path = write(&dir, "big", &big);

        assert!(message(read_secret_file(&path)).contains("larger than"));

        let exact = vec![b'a'; MAX_SECRET_FILE_BYTES as usize];
        let path = write(&dir, "exact", &exact);

        assert_eq!(read_secret_file(&path).unwrap().len(), exact.len());
    }

    #[test]
    fn errors_name_the_cause_never_the_content() {
        let dir = scratch_dir();

        let missing = dir.join("missing");
        let missing = missing.to_str().unwrap();
        let err = message(read_secret_file(missing));
        assert!(err.contains(missing) && err.contains("not found"));

        let err = message(read_secret_file(dir.to_str().unwrap()));
        assert!(err.contains("not a regular file"));

        for (name, content) in
            [("empty", ""), ("newline", "\n"), ("blank", " \t")]
        {
            let path = write(&dir, name, content.as_bytes());
            assert!(message(read_secret_file(&path)).contains("empty"));
        }

        let path = write(&dir, "latin1", b"s\xe9cret-05");
        let err = message(read_secret_file(&path));
        assert!(err.contains("not UTF-8") && !err.contains("cret-05"));
    }

    #[test]
    fn a_relative_path_needs_the_credentials_directory() {
        // The only test that reads `CREDENTIALS_DIRECTORY`; it is not set
        // when the test suite runs outside a systemd unit
        if std::env::var(CREDENTIALS_DIRECTORY).is_ok() {
            return;
        }

        let err = message(read_secret_file("database_url"));

        assert!(err.contains("CREDENTIALS_DIRECTORY"));
    }
}
