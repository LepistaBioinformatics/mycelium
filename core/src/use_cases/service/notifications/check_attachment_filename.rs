use super::invalid_notification_content;

use mycelium_base::utils::errors::MappedErrors;

/// Longest accepted attachment file name, in characters.
const MAX_FILENAME_CHARS: usize = 128;

/// Path separators and the quote that closes `filename="..."`.
const FORBIDDEN_FILENAME_CHARS: [char; 3] = ['/', '\\', '"'];

/// Unicode bidirectional controls: they make `report\u{202E}fdp.exe` render
/// as `reportexe.pdf`. Not caught by `char::is_control`.
const BIDI_CONTROL_CHARS: [char; 12] = [
    '\u{061C}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202B}', '\u{202C}',
    '\u{202D}', '\u{202E}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
];

/// Zero-width and invisible characters: they hide what follows them, e.g.
/// `report.exe\u{200B}`. Not caught by `char::is_control`.
const INVISIBLE_CHARS: [char; 6] = [
    '\u{00AD}', '\u{200B}', '\u{200C}', '\u{200D}', '\u{2060}', '\u{FEFF}',
];

/// Longest accepted extension, in characters.
const MAX_EXTENSION_CHARS: usize = 16;

/// Extensions a mail client may run or render as active content. Refused
/// for types the gateway does not map below.
const DANGEROUS_EXTENSIONS: [&str; 41] = [
    "exe", "dll", "com", "scr", "pif", "bat", "cmd", "msi", "msp", "ps1",
    "psm1", "vbs", "vbe", "js", "jse", "mjs", "wsf", "wsh", "hta", "jar",
    "lnk", "sh", "bash", "app", "apk", "reg", "cpl", "iso", "img", "vhd",
    "html", "htm", "xhtml", "svg", "xlsm", "docm", "pptm", "xlam", "dotm",
    "chm", "url",
];

/// The extensions each well-known type must use.
const KNOWN_TYPE_EXTENSIONS: [(&str, &[&str]); 21] = [
    ("application/pdf", &["pdf"]),
    ("text/csv", &["csv"]),
    ("text/plain", &["txt", "text", "log"]),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        &["xlsx"],
    ),
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        &["docx"],
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        &["pptx"],
    ),
    ("application/vnd.ms-excel", &["xls"]),
    ("application/msword", &["doc"]),
    ("application/vnd.oasis.opendocument.spreadsheet", &["ods"]),
    ("application/vnd.oasis.opendocument.text", &["odt"]),
    ("application/json", &["json"]),
    ("application/xml", &["xml"]),
    ("text/xml", &["xml"]),
    ("application/zip", &["zip"]),
    ("image/png", &["png"]),
    ("image/jpeg", &["jpg", "jpeg"]),
    ("image/gif", &["gif"]),
    ("image/webp", &["webp"]),
    ("text/html", &["html", "htm"]),
    ("image/svg+xml", &["svg"]),
    ("text/markdown", &["md"]),
];

/// Check an attachment file name against its (lowercase) content type
///
/// The name has 1 to 128 characters, no control, bidirectional or path
/// characters, no quote, does not start with a dot or end with a dot or a
/// space, and has an extension. A well-known type must use its own
/// extension; any other type must not use a dangerous one. MYC00038
/// otherwise; the name is never echoed.
pub(crate) fn check_attachment_filename(
    filename: &str,
    content_type: &str,
) -> Result<(), MappedErrors> {
    let Some(extension) = filename_extension(filename) else {
        return Err(invalid_notification_content(
            "Attachment file name is not valid",
        ));
    };

    if !extension_fits_type(&extension, content_type) {
        return Err(invalid_notification_content(
            "Attachment file name does not match its content type",
        ));
    }

    Ok(())
}

/// The lowercase extension of a well-formed file name.
fn filename_extension(filename: &str) -> Option<String> {
    let length = filename.chars().count();

    if length == 0
        || length > MAX_FILENAME_CHARS
        || filename.starts_with('.')
        || filename.ends_with(['.', ' '])
        || filename.chars().any(is_forbidden_char)
    {
        return None;
    }

    let (_, extension) = filename.rsplit_once('.')?;

    //
    // ASCII only, so no look-alike or padded extension can slip past the
    // dangerous list.
    //
    if extension.len() > MAX_EXTENSION_CHARS
        || !extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return None;
    }

    Some(extension.to_ascii_lowercase())
}

/// Control, bidirectional, invisible and non-ASCII-space whitespace
/// characters, path separators and the quote.
fn is_forbidden_char(character: char) -> bool {
    character.is_control()
        || (character.is_whitespace() && character != ' ')
        || FORBIDDEN_FILENAME_CHARS.contains(&character)
        || BIDI_CONTROL_CHARS.contains(&character)
        || INVISIBLE_CHARS.contains(&character)
}

fn extension_fits_type(extension: &str, content_type: &str) -> bool {
    let known = KNOWN_TYPE_EXTENSIONS
        .iter()
        .find(|(known_type, _)| *known_type == content_type);

    match known {
        Some((_, extensions)) => extensions.contains(&extension),
        None => !DANGEROUS_EXTENSIONS.contains(&extension),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::native_error_codes::NativeErrorCodes;

    fn assert_refused(filename: &str, content_type: &str) {
        let error =
            check_attachment_filename(filename, content_type).unwrap_err();

        assert!(error.is_in(vec![NativeErrorCodes::MYC00038]), "{error}");
        assert!(
            filename.is_empty() || !error.to_string().contains(filename),
            "{error}"
        );
    }

    #[test]
    fn accepts_names_matching_their_type() {
        for (filename, content_type) in [
            ("report.pdf", "application/pdf"),
            ("Relatório de vendas 2026.PDF", "application/pdf"),
            ("photo.jpeg", "image/jpeg"),
            ("photo.jpg", "image/jpeg"),
            ("data.parquet", "application/vnd.apache.parquet"),
        ] {
            check_attachment_filename(filename, content_type).unwrap();
        }
    }

    #[test]
    fn refuses_malformed_names() {
        for filename in [
            "",
            "report",
            ".pdf",
            "report.",
            "report.pdf ",
            "../report.pdf",
            "dir\\report.pdf",
            "re\"port.pdf",
            "report\r\nX-Evil: 1.pdf",
            "report\0.pdf",
            "report\u{202E}fdp.pdf",
            "report.pdf\u{200B}",
            "report\u{3000}.pdf",
            "report.pd\u{FF46}",
            "report.p-df",
            &format!("{}.pdf", "a".repeat(MAX_FILENAME_CHARS)),
        ] {
            assert_refused(filename, "application/pdf");
        }
    }

    #[test]
    fn refuses_an_extension_other_than_the_type() {
        assert_refused("report.exe", "application/pdf");
        assert_refused("report.pdf.exe", "application/pdf");
        assert_refused("report.html", "text/plain");
    }

    #[test]
    fn refuses_dangerous_extensions_for_unmapped_types() {
        assert_refused("setup.exe", "application/octet-stream");
        assert_refused("run.JS", "application/octet-stream");
        assert_refused("setup.exe\u{200B}", "application/octet-stream");
        assert_refused("setup.ex\u{00AD}e", "application/octet-stream");
        assert_refused("setup.exe\u{3000}", "application/octet-stream");
        assert_refused("setup.\u{FF45}xe", "application/octet-stream");
    }
}
