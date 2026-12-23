use mycelium_base::utils::errors::{execution_err, MappedErrors};
use std::{
    fs::{File, Metadata},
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
/// a file caught mid-write) is refused. Errors name the path (and the
/// resolved path, for a relative one) and the cause, never the content.
pub(crate) fn read_secret_file(path: &str) -> Result<String, MappedErrors> {
    if path.is_empty() {
        return secret_file_error(path, "the path is empty".to_string());
    }

    let resolved = resolve_secret_file_path(path)?;
    let label = label_secret_file(path, &resolved);

    let bytes = read_small_regular_file(&label, &resolved)?;

    let content = String::from_utf8(bytes)
        .or_else(|_| secret_file_error(&label, "not UTF-8".to_string()))?;

    let secret = trim_one_line_ending(&content);

    if secret.trim().is_empty() {
        return secret_file_error(&label, "empty".to_string());
    }

    Ok(secret.to_string())
}

/// The configured path, plus the resolved one when they differ
fn label_secret_file(path: &str, resolved: &Path) -> String {
    match resolved == Path::new(path) {
        true => path.to_string(),
        false => format!("{path} ({})", resolved.display()),
    }
}

fn read_small_regular_file(
    label: &str,
    resolved: &Path,
) -> Result<Vec<u8>, MappedErrors> {
    // Checked before opening: opening a FIFO would block
    let metadata = std::fs::metadata(resolved).or_else(io_error(label))?;
    ensure_small_regular_file(label, &metadata)?;

    let file = File::open(resolved).or_else(io_error(label))?;

    // Checked again on the open file: the path may have been swapped
    ensure_small_regular_file(
        label,
        &file.metadata().or_else(io_error(label))?,
    )?;

    let mut bytes = Vec::new();
    file.take(MAX_SECRET_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .or_else(io_error(label))?;

    // The file may have grown between the size check and the read
    if bytes.len() as u64 > MAX_SECRET_FILE_BYTES {
        return secret_file_error(label, too_large());
    }

    Ok(bytes)
}

fn ensure_small_regular_file(
    label: &str,
    metadata: &Metadata,
) -> Result<(), MappedErrors> {
    if !metadata.is_file() {
        return secret_file_error(label, "not a regular file".to_string());
    }

    if metadata.len() > MAX_SECRET_FILE_BYTES {
        return secret_file_error(label, too_large());
    }

    Ok(())
}

fn resolve_secret_file_path(path: &str) -> Result<PathBuf, MappedErrors> {
    let path_buf = Path::new(path);

    if path_buf.is_absolute() {
        return Ok(path_buf.to_path_buf());
    }

    match std::env::var_os(CREDENTIALS_DIRECTORY) {
        Some(directory) if !directory.is_empty() => {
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

fn trim_one_line_ending(content: &str) -> &str {
    content
        .strip_suffix("\r\n")
        .or_else(|| content.strip_suffix('\n'))
        .unwrap_or(content)
}

fn io_error<T>(
    label: &str,
) -> impl FnOnce(std::io::Error) -> Result<T, MappedErrors> + '_ {
    move |err| secret_file_error(label, describe_io_error(&err))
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

fn secret_file_error<T>(label: &str, cause: String) -> Result<T, MappedErrors> {
    execution_err(format!("Could not read secret file {label}: {cause}"))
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

    #[cfg(unix)]
    #[test]
    fn follows_a_symlink_swapped_to_a_new_target() {
        // The Kubernetes `..data` layout: the mounted name is a symlink
        let dir = scratch_dir();
        let first = write(&dir, "first", b"secret-06");
        let second = write(&dir, "second", b"secret-07");
        let link = dir.join("link");

        std::os::unix::fs::symlink(&first, &link).unwrap();
        let link_path = link.to_str().unwrap();
        assert_eq!(read_secret_file(link_path).unwrap(), "secret-06");

        let staged = dir.join("staged");
        std::os::unix::fs::symlink(&second, &staged).unwrap();
        std::fs::rename(&staged, &link).unwrap();
        assert_eq!(read_secret_file(link_path).unwrap(), "secret-07");
    }

    #[test]
    fn refuses_an_empty_path() {
        assert!(message(read_secret_file("")).contains("the path is empty"));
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
