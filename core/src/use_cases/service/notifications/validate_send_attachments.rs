use super::{check_attachment_filename, invalid_notification_content};
use crate::domain::dtos::{
    email_attachment::EmailAttachment,
    mime_type_pattern::concrete_mime_type_essence,
    service_attachment_policy::ServiceAttachmentPolicy,
};

use base64::{engine::general_purpose, Engine};
use mycelium_base::utils::errors::MappedErrors;

/// Check the attachments of a send request against the service policy
///
/// No attachment is always fine. Otherwise the service must enable them,
/// and every attachment needs a bare MIME type the policy accepts, a file
/// name that fits that type (`check_attachment_filename`) and non-empty,
/// strict standard base64 content. The decoded total must not exceed
/// `maxAttachmentBytes`; oversized content is refused from its length
/// before it is decoded. Every violation is MYC00038.
pub(crate) fn validate_send_attachments(
    attachments: &[EmailAttachment],
    policy: &ServiceAttachmentPolicy,
) -> Result<(), MappedErrors> {
    if attachments.is_empty() {
        return Ok(());
    }

    if !policy.enabled() {
        return Err(invalid_notification_content(
            "Attachments are not enabled for this service",
        ));
    }

    if attachments.len() > policy.max_attachments as usize {
        return Err(invalid_notification_content(&format!(
            "At most {} attachments are accepted",
            policy.max_attachments
        )));
    }

    attachments
        .iter()
        .try_fold(policy.max_attachment_bytes, |remaining, attachment| {
            validate_attachment(attachment, policy, remaining)
        })
        .map(|_| ())
}

/// Validate one attachment; returns the byte budget left after it.
fn validate_attachment(
    attachment: &EmailAttachment,
    policy: &ServiceAttachmentPolicy,
    remaining: u64,
) -> Result<u64, MappedErrors> {
    let Some(essence) = concrete_mime_type_essence(&attachment.content_type)
    else {
        return Err(invalid_notification_content(
            "Attachment content type must be a bare type/subtype",
        ));
    };

    if !policy.accepts_type(&essence) {
        return Err(invalid_notification_content(
            "Attachment content type is not allowed for this service",
        ));
    }

    check_attachment_filename(&attachment.filename, &essence)?;

    let size = decoded_size(&attachment.content, policy, remaining)?;

    Ok(remaining - size)
}

fn decoded_size(
    content: &str,
    policy: &ServiceAttachmentPolicy,
    remaining: u64,
) -> Result<u64, MappedErrors> {
    let too_large = || {
        invalid_notification_content(&format!(
            "Attachments exceed {} bytes",
            policy.max_attachment_bytes
        ))
    };

    //
    // Valid base64 of n characters decodes to at least n / 4 * 3 - 2 bytes.
    //
    let least_size = (content.len() as u64 / 4 * 3).saturating_sub(2);

    if least_size > remaining {
        return Err(too_large());
    }

    let size = general_purpose::STANDARD
        .decode(content)
        .map_err(|_| {
            invalid_notification_content(
                "Attachment content must be standard base64",
            )
        })?
        .len() as u64;

    if size == 0 {
        return Err(invalid_notification_content(
            "Attachment content must not be empty",
        ));
    }

    if size > remaining {
        return Err(too_large());
    }

    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::{
        mime_type_pattern::MimeTypePattern,
        native_error_codes::NativeErrorCodes,
    };

    fn policy(max_attachments: u32, bytes: u64) -> ServiceAttachmentPolicy {
        ServiceAttachmentPolicy {
            max_attachments,
            max_attachment_bytes: bytes,
            ..Default::default()
        }
    }

    fn attachment(
        filename: &str,
        content_type: &str,
        bytes: &[u8],
    ) -> EmailAttachment {
        EmailAttachment {
            filename: filename.to_string(),
            content_type: content_type.to_string(),
            content: general_purpose::STANDARD.encode(bytes),
        }
    }

    fn pdf(size: usize) -> EmailAttachment {
        attachment("report.pdf", "application/pdf", &vec![b'x'; size])
    }

    fn assert_invalid(result: Result<(), MappedErrors>) {
        let error = result.unwrap_err();

        assert!(error.is_in(vec![NativeErrorCodes::MYC00038]), "{error}");
        assert!(error.expected());
    }

    #[test]
    fn no_attachment_is_fine_even_when_off() {
        validate_send_attachments(&[], &policy(0, 0)).unwrap();
    }

    #[test]
    fn refuses_attachments_when_the_service_has_them_off() {
        assert_invalid(validate_send_attachments(&[pdf(1)], &policy(0, 10)));
    }

    #[test]
    fn accepts_attachments_within_the_policy() {
        let attachments =
            [pdf(6), attachment("data.csv", "Text/CSV", b"a,b\n1,2")];

        validate_send_attachments(&attachments, &policy(2, 13)).unwrap();
    }

    #[test]
    fn refuses_too_many_attachments() {
        assert_invalid(validate_send_attachments(
            &[pdf(1), pdf(1)],
            &policy(1, 10),
        ));
    }

    #[test]
    fn total_size_boundary_is_inclusive() {
        validate_send_attachments(&[pdf(4), pdf(6)], &policy(2, 10)).unwrap();
        assert_invalid(validate_send_attachments(
            &[pdf(4), pdf(7)],
            &policy(2, 10),
        ));
    }

    #[test]
    fn refuses_huge_content_before_decoding() {
        let mut huge = pdf(1);
        huge.content = "!".repeat(1024);

        let error =
            validate_send_attachments(&[huge], &policy(1, 10)).unwrap_err();

        assert!(error.to_string().contains("exceed"), "{error}");
    }

    #[test]
    fn refuses_invalid_or_empty_content() {
        let mut not_base64 = pdf(1);
        not_base64.content = "not base64!".to_string();

        assert_invalid(validate_send_attachments(
            &[not_base64],
            &policy(1, 100),
        ));
        assert_invalid(validate_send_attachments(&[pdf(0)], &policy(1, 100)));
    }

    #[test]
    fn refuses_types_outside_the_policy() {
        for content_type in [
            "text/html",
            "application/zip",
            "multipart/mixed",
            "application/pdf; name=x.exe",
            "application/*",
        ] {
            assert_invalid(validate_send_attachments(
                &[attachment("report.pdf", content_type, b"x")],
                &policy(1, 100),
            ));
        }
    }

    #[test]
    fn operator_lists_decide_the_types() {
        let mut open = policy(1, 100);
        open.allowed_attachment_types =
            vec![MimeTypePattern::try_from("*/*".to_string()).unwrap()];

        validate_send_attachments(
            &[attachment("archive.zip", "application/zip", b"x")],
            &open,
        )
        .unwrap();

        open.denied_attachment_types = vec![];

        assert_invalid(validate_send_attachments(
            &[attachment("mail.eml", "message/rfc822", b"x")],
            &open,
        ));
    }

    #[test]
    fn refuses_a_name_that_does_not_fit_the_type() {
        assert_invalid(validate_send_attachments(
            &[attachment("report.exe", "application/pdf", b"x")],
            &policy(1, 100),
        ));
    }
}
