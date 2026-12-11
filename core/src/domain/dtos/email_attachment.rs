use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A file attached to an email
///
/// `content` stays standard base64 everywhere (request, queue, notifier), so
/// a queued message never serializes the bytes as a JSON number array.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmailAttachment {
    /// File name shown to the recipient, with its extension.
    pub filename: String,

    /// Bare `type/subtype` MIME type, without parameters.
    pub content_type: String,

    /// File content, standard base64 (with padding).
    pub content: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_camel_case_and_rejects_unknown_fields() {
        let attachment: EmailAttachment =
            serde_json::from_value(serde_json::json!({
                "filename": "report.pdf",
                "contentType": "application/pdf",
                "content": "JVBERg==",
            }))
            .unwrap();

        assert_eq!(attachment.content_type, "application/pdf");

        let with_header =
            serde_json::from_value::<EmailAttachment>(serde_json::json!({
                "filename": "report.pdf",
                "contentType": "application/pdf",
                "content": "JVBERg==",
                "headers": "X-Evil: 1",
            }));

        assert!(with_header.is_err());
    }
}
