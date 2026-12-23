use super::email_attachment::EmailAttachment;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::ToSchema;

/// Body of a downstream service email request
///
/// Only these five fields exist, and unknown fields are rejected, so the
/// caller can never choose the sender, the reply address, the subject, raw
/// HTML or any mail header: those come from the gateway config and the
/// operator-deployed template. The only content the caller supplies is
/// `attachments`, which the service must enable and whose types it limits.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SendServiceEmailRequest {
    /// Recipient addresses, one message each (recipients never see each
    /// other). Each entry must be a single bare address.
    pub to: Vec<String>,

    /// Name of a template declared in the service `templates` list.
    pub template: String,

    /// Flat object of strings, numbers and booleans used by the template.
    /// At most 8192 bytes once serialized as compact JSON.
    #[schema(value_type = Object)]
    pub variables: Map<String, Value>,

    /// Preferred locale. Falls back to the tenant, the instance and finally
    /// the default locale of the service templates.
    #[serde(default)]
    pub locale: Option<String>,

    /// Files attached to every message. Refused unless the service sets
    /// `maxAttachments`; limited in count, total size and type by the
    /// service settings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<EmailAttachment>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_five_fields() {
        let request: SendServiceEmailRequest =
            serde_json::from_value(serde_json::json!({
                "to": ["user@example.com"],
                "template": "welcome",
                "variables": { "name": "User" },
                "locale": "pt-br",
                "attachments": [{
                    "filename": "report.pdf",
                    "contentType": "application/pdf",
                    "content": "JVBERg==",
                }],
            }))
            .unwrap();

        assert_eq!(request.to, vec!["user@example.com".to_string()]);
        assert_eq!(request.locale.as_deref(), Some("pt-br"));
        assert_eq!(request.attachments.len(), 1);
    }

    #[test]
    fn attachments_default_to_none() {
        let request: SendServiceEmailRequest =
            serde_json::from_value(serde_json::json!({
                "to": ["user@example.com"],
                "template": "welcome",
                "variables": {},
            }))
            .unwrap();

        assert!(request.attachments.is_empty());
    }

    #[test]
    fn rejects_every_field_that_would_shape_the_mail() {
        for field in [
            "from", "replyTo", "subject", "body", "headers", "html", "cc",
        ] {
            let mut body = serde_json::json!({
                "to": ["user@example.com"],
                "template": "welcome",
                "variables": {},
            });
            body[field] = serde_json::json!("value");

            let result =
                serde_json::from_value::<SendServiceEmailRequest>(body);

            assert!(result.is_err(), "{field} must be rejected");
        }
    }
}
