use base64::{engine::general_purpose, Engine};
use lettre::message::{header::ContentType, Attachment, MultiPart, SinglePart};
use myc_core::domain::dtos::email_attachment::EmailAttachment;
use mycelium_base::utils::errors::{creation_err, MappedErrors};

/// Build the `multipart/mixed` body of a message with attachments
///
/// The rendered HTML is the first part, then one attachment part per file.
/// The type and content were validated when the message was queued; they
/// are parsed again here because the queue is not trusted to be intact.
/// Errors never repeat the file name or type.
pub(super) fn build_lettre_attachments(
    html: &str,
    attachments: &[EmailAttachment],
) -> Result<MultiPart, MappedErrors> {
    attachments.iter().try_fold(
        MultiPart::mixed().singlepart(SinglePart::html(html.to_owned())),
        |body, attachment| {
            Ok(body.singlepart(build_attachment_part(attachment)?))
        },
    )
}

fn build_attachment_part(
    attachment: &EmailAttachment,
) -> Result<SinglePart, MappedErrors> {
    let content_type = ContentType::parse(&attachment.content_type)
        .map_err(|_| creation_err("Invalid attachment content type"))?;

    let content = general_purpose::STANDARD
        .decode(&attachment.content)
        .map_err(|_| creation_err("Invalid attachment content"))?;

    Ok(Attachment::new(attachment.filename.to_owned())
        .body(content, content_type))
}
