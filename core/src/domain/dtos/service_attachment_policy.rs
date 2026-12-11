use super::mime_type_pattern::MimeTypePattern;

use serde::Serialize;
use utoipa::ToSchema;

const MIB: u64 = 1024 * 1024;

/// Most attachments a service may allow per message.
pub const MAX_ATTACHMENTS_CEILING: u32 = 10;

/// Most decoded attachment bytes a service may allow per message.
pub const MAX_ATTACHMENT_BYTES_CEILING: u64 = 20 * MIB;

/// Bound on `maxAttachmentBytes x maxRecipientsPerMessage`: each recipient
/// gets its own queued copy, so this caps what one request can store.
pub const MAX_QUEUED_ATTACHMENT_BYTES_PER_REQUEST: u64 = 50 * MIB;

/// Body limit of a send request when the service has no attachments, the
/// same as the actix default the endpoint used before attachments existed.
pub const SEND_REQUEST_BODY_BYTES_WITHOUT_ATTACHMENTS: u64 = 256 * 1024;

const DEFAULT_MAX_ATTACHMENT_BYTES: u64 = 5 * MIB;

/// Types refused whatever the service lists: they change the MIME structure
/// of the message itself.
const ALWAYS_DENIED_MAIN_TYPES: [&str; 2] = ["multipart", "message"];

const DEFAULT_ALLOWED_ATTACHMENT_TYPES: [&str; 6] = [
    "application/pdf",
    "text/csv",
    "text/plain",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "image/png",
    "image/jpeg",
];

const DEFAULT_DENIED_ATTACHMENT_TYPES: [&str; 19] = [
    "text/html",
    "application/xhtml+xml",
    "image/svg+xml",
    "text/javascript",
    "application/javascript",
    "application/ecmascript",
    "application/x-msdownload",
    "application/x-msdos-program",
    "application/x-dosexec",
    "application/vnd.microsoft.portable-executable",
    "application/x-msi",
    "application/x-executable",
    "application/x-sh",
    "application/x-bat",
    "application/java-archive",
    "application/hta",
    "application/vnd.ms-excel.sheet.macroenabled.12",
    "application/vnd.ms-word.document.macroenabled.12",
    "application/vnd.ms-powerpoint.presentation.macroenabled.12",
];

/// What a service may attach to its notification emails
///
/// Off unless `maxAttachments > 0`. A type is accepted when it matches the
/// allow list and no entry of the deny list (the deny list wins);
/// `multipart/*` and `message/*` are always refused.
#[derive(Debug, Clone, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ServiceAttachmentPolicy {
    /// Attachments per message. `0` (the default) turns them off.
    pub max_attachments: u32,

    /// Total decoded bytes of the attachments of one message.
    pub max_attachment_bytes: u64,

    pub allowed_attachment_types: Vec<MimeTypePattern>,

    pub denied_attachment_types: Vec<MimeTypePattern>,
}

impl Default for ServiceAttachmentPolicy {
    /// Attachments off, default limits and type lists.
    fn default() -> Self {
        Self {
            max_attachments: 0,
            max_attachment_bytes: DEFAULT_MAX_ATTACHMENT_BYTES,
            allowed_attachment_types: default_allowed_attachment_types(),
            denied_attachment_types: default_denied_attachment_types(),
        }
    }
}

impl ServiceAttachmentPolicy {
    pub fn enabled(&self) -> bool {
        self.max_attachments > 0
    }

    /// Whether `essence` (lowercase `type/subtype`) may be attached.
    pub fn accepts_type(&self, essence: &str) -> bool {
        let main_type = essence.split('/').next().unwrap_or_default();

        if ALWAYS_DENIED_MAIN_TYPES.contains(&main_type) {
            return false;
        }

        let matches = |pattern: &MimeTypePattern| pattern.matches(essence);

        self.allowed_attachment_types.iter().any(matches)
            && !self.denied_attachment_types.iter().any(matches)
    }

    /// Largest send request body this service can need, base64 overhead
    /// of the attachments included.
    pub fn max_request_body_bytes(&self) -> u64 {
        if !self.enabled() {
            return SEND_REQUEST_BODY_BYTES_WITHOUT_ATTACHMENTS;
        }

        SEND_REQUEST_BODY_BYTES_WITHOUT_ATTACHMENTS
            + self.max_attachment_bytes.div_ceil(3) * 4
    }

    /// Check the operator settings, given the service recipient cap.
    pub(crate) fn validate(&self, max_recipients: u32) -> Result<(), String> {
        if self.max_attachments > MAX_ATTACHMENTS_CEILING {
            return Err(format!(
                "notifications.maxAttachments must not exceed \
                 {MAX_ATTACHMENTS_CEILING}"
            ));
        }

        if !self.enabled() {
            return Ok(());
        }

        self.validate_bytes(max_recipients)
    }

    fn validate_bytes(&self, max_recipients: u32) -> Result<(), String> {
        let bytes = self.max_attachment_bytes;

        if bytes == 0 || bytes > MAX_ATTACHMENT_BYTES_CEILING {
            return Err(format!(
                "notifications.maxAttachmentBytes must be between 1 and \
                 {MAX_ATTACHMENT_BYTES_CEILING}"
            ));
        }

        if bytes * u64::from(max_recipients)
            > MAX_QUEUED_ATTACHMENT_BYTES_PER_REQUEST
        {
            return Err(format!(
                "notifications.maxAttachmentBytes x maxRecipientsPerMessage \
                 must not exceed {MAX_QUEUED_ATTACHMENT_BYTES_PER_REQUEST}: \
                 each recipient gets its own queued copy"
            ));
        }

        Ok(())
    }
}

pub(crate) fn default_max_attachment_bytes() -> u64 {
    DEFAULT_MAX_ATTACHMENT_BYTES
}

pub(crate) fn default_allowed_attachment_types() -> Vec<MimeTypePattern> {
    trusted_patterns(&DEFAULT_ALLOWED_ATTACHMENT_TYPES)
}

pub(crate) fn default_denied_attachment_types() -> Vec<MimeTypePattern> {
    trusted_patterns(&DEFAULT_DENIED_ATTACHMENT_TYPES)
}

fn trusted_patterns(patterns: &[&str]) -> Vec<MimeTypePattern> {
    patterns
        .iter()
        .map(|pattern| MimeTypePattern::from_trusted(pattern))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(max_attachments: u32, bytes: u64) -> ServiceAttachmentPolicy {
        ServiceAttachmentPolicy {
            max_attachments,
            max_attachment_bytes: bytes,
            allowed_attachment_types: default_allowed_attachment_types(),
            denied_attachment_types: default_denied_attachment_types(),
        }
    }

    fn pattern(value: &str) -> MimeTypePattern {
        MimeTypePattern::try_from(value.to_string()).unwrap()
    }

    #[test]
    fn defaults_are_valid_patterns() {
        for value in DEFAULT_ALLOWED_ATTACHMENT_TYPES
            .iter()
            .chain(DEFAULT_DENIED_ATTACHMENT_TYPES.iter())
        {
            assert_eq!(pattern(value).to_string(), *value);
        }
    }

    #[test]
    fn default_lists_accept_reports_and_refuse_html() {
        let policy = policy(1, MIB);

        assert!(policy.accepts_type("application/pdf"));
        assert!(policy.accepts_type("text/csv"));
        assert!(!policy.accepts_type("text/html"));
        assert!(!policy.accepts_type("application/zip"));
    }

    #[test]
    fn deny_list_wins_over_allow_list() {
        let mut policy = policy(1, MIB);
        policy.allowed_attachment_types = vec![pattern("*/*")];

        assert!(policy.accepts_type("application/zip"));
        assert!(!policy.accepts_type("application/x-msdownload"));
        assert!(!policy.accepts_type("text/html"));
    }

    #[test]
    fn multipart_and_message_are_always_refused() {
        let mut policy = policy(1, MIB);
        policy.allowed_attachment_types = vec![pattern("*/*")];
        policy.denied_attachment_types = vec![];

        assert!(!policy.accepts_type("multipart/mixed"));
        assert!(!policy.accepts_type("message/rfc822"));
    }

    #[test]
    fn body_limit_keeps_the_old_default_when_off() {
        assert_eq!(
            policy(0, 5 * MIB).max_request_body_bytes(),
            SEND_REQUEST_BODY_BYTES_WITHOUT_ATTACHMENTS
        );
        assert_eq!(
            policy(1, 3).max_request_body_bytes(),
            SEND_REQUEST_BODY_BYTES_WITHOUT_ATTACHMENTS + 4
        );
    }

    #[test]
    fn validation_enforces_the_ceilings() {
        policy(0, 0).validate(10).unwrap();
        policy(5, 5 * MIB).validate(10).unwrap();

        assert!(policy(MAX_ATTACHMENTS_CEILING + 1, MIB)
            .validate(1)
            .is_err());
        assert!(policy(1, 0).validate(1).is_err());
        assert!(policy(1, MAX_ATTACHMENT_BYTES_CEILING + 1)
            .validate(1)
            .is_err());
        assert!(policy(1, 6 * MIB).validate(10).is_err());
    }
}
