# Service notification e-mails: file attachments (#279)

**Status:** Implemented on `feat/279`, awaiting user UAT before commit
**Scope:** Large (core DTO + config + validation, notifier MIME builder, queue adapters, endpoint, OpenAPI, book)
**Issue:** LepistaBioinformatics/mycelium#279

---

## Problem

`POST /_adm/notifications/email` only renders an operator-deployed template. A downstream
service (e.g. an AI agent that produced a PDF/XLSX/CSV report) cannot attach the file it wants
to deliver.

## Security review (done before implementation)

Attachments break the endpoint's current invariant: *the caller never chooses any content of the
mail*. A caller holding a notification connection string could send arbitrary files from the
operator's domain (SPF/DKIM pass). Findings and the mitigation each requirement implements:

| # | Risk | Mitigation |
|---|---|---|
| S1 | Malware / phishing under the operator's domain reputation, worst with `recipientPolicy = "any"` | R2 (off by default), R4 (allow + deny lists, fixed floor), R5 (extension check) |
| S2 | `web::Bytes` is an extractor: actix buffers the whole body **before** the handler authenticates. Raising its 256 KiB default lets anonymous callers make the gateway buffer MiBs per request | R8 (stream `web::Payload` after authentication, per-service cap) |
| S3 | Queue amplification: one message per recipient, base64(JSON with base64 content) ≈ 1.78 × bytes × recipients per transaction; the dispatcher loads whole claim batches | R3 (hard ceilings, config-time per-request bound) |
| S4 | Data at rest: sent messages are deleted, but `Failed` ones stay forever | R9 (attachments dropped when a message becomes `Failed`) |
| S5 | Header / MIME injection through `filename` or `contentType` | R5, R6 (strict filename, strict MIME parse); errors never echo values |
| S6 | Docs/tests promise the caller cannot shape the mail | R10 |

Residual risk (documented, out of scope): a malicious file of an allowed type (e.g. a crafted
PDF) still passes. No antivirus scanning.

## User decisions

- **D1** Attachments are **off** unless the service sets `maxAttachments > 0`.
- **D2** Both an allow-list and a deny-list, configurable per service. Accepted iff the type
  matches the allow-list and does not match the deny-list (deny wins). `multipart/*` and
  `message/*` are always refused (fixed floor: they change the MIME structure).

## Requirements

| ID | Requirement |
|---|---|
| **R1** | `SendServiceEmailRequest` gains optional `attachments: [{filename, contentType, content}]` (`content` = standard base64, `deny_unknown_fields` on the item). Absent or empty = today's behavior. |
| **R2** | `[<service>.notifications]` gains `maxAttachments` (default `0` = off), `maxAttachmentBytes` (total decoded bytes per message, default 5 MiB), `allowedAttachmentTypes`, `deniedAttachmentTypes`. Attachments sent to a service with `maxAttachments = 0` are MYC00038. |
| **R3** | Config load refuses: `maxAttachments > 10`; `maxAttachmentBytes` = 0 or > 20 MiB when attachments are on; `maxAttachmentBytes × maxRecipientsPerMessage > 50 MiB`; type patterns that are not `type/subtype`, `type/*` or `*/*`. |
| **R4** | Default allow-list: `application/pdf`, `text/csv`, `text/plain`, xlsx, `image/png`, `image/jpeg`. Default deny-list: `text/html`, scriptable/executable types (svg, xhtml, js, exe/msi/dosexec, sh, bat, jar, hta, macro-enabled Office). Matching is case-insensitive on the type essence (parameters ignored). |
| **R5** | `filename`: 1–128 chars, no control chars, no `/ \ "`, does not start with `.`, has an extension. For known types the extension must match the type; for unknown types the extension must not be in a fixed dangerous list (exe, js, bat, …). |
| **R6** | `contentType` must be a bare RFC 2045 `type/subtype` (token chars only, no parameters), checked in core (core cannot depend on lettre); the notifier parses it again with lettre `ContentType`. It must pass R4 and the floor. |
| **R7** | `content` is strict standard base64, non-empty; total decoded size ≤ `maxAttachmentBytes`. The size is estimated from the base64 length before decoding. Every violation is MYC00038 / 422 and never repeats the request values. |
| **R8** | The endpoint takes `web::Payload`, authenticates first, resolves the service config, then reads the body up to `256 KiB + ceil(maxAttachmentBytes / 3) × 4`. Services with attachments off keep today's 256 KiB limit. Over the cap = MYC00038 / 422. |
| **R9** | `Message` gains `attachments: Vec<EmailAttachment>` (`serde(default, skip_serializing_if = "Vec::is_empty")`, base64 `String` content, so stored rows stay compatible). When the dispatcher marks a message `Failed`, attachments are dropped from the stored row (postgres and sqlite). |
| **R10** | `build_lettre_message`: no attachments → current single `text/html` part; with attachments → `multipart/mixed` (HTML first, one `Attachment` per file), one top-level `Content-Type`. DTO docs, the "rejects every field" test, OpenAPI 422 text and `06-downstream-apis.md` (+ pt-BR) updated. |
| **R11** | Quota unchanged (one message per recipient). |

## Design notes

- Shared DTO `EmailAttachment` (`core/src/domain/dtos/email_attachment.rs`) used by both the
  request and `Message`.
- Type/filename/size policy lives in `core/src/use_cases/service/notifications/validate_send_attachments.rs`;
  defaults and ceilings live with `ServiceNotificationConfig`.
- `ServiceNotificationConfig::max_request_body_bytes()` gives the endpoint its cap; the endpoint
  resolves the config through `fetch_service_notification_config` from the string's `SVC` bean.
- No new dependency: base64 (already in core), lettre (multipart, in the notifier only).

## Implementation map

| Req | Where |
|---|---|
| R1 | `core/src/domain/dtos/email_attachment.rs`, `send_service_email_request.rs` |
| R2–R4 | `core/src/domain/dtos/service_attachment_policy.rs`, `mime_type_pattern.rs`, `service_notification_config.rs` |
| R5 | `core/src/use_cases/service/notifications/check_attachment_filename.rs` (also refuses bidi controls and trailing dot/space) |
| R6–R7 | `validate_send_attachments.rs` (called from `validate_send_request.rs`), errors via `invalid_notification_content.rs` |
| R8 | `resolve_send_request_body_limit.rs`, `ports/api/src/rest/notifications/read_send_request_body.rs`, endpoint |
| R9 | `core/src/domain/dtos/message.rs`, `adapters/notifier/src/executor/mod.rs`, postgres + sqlite `update_message_event` |
| R10 | `adapters/notifier/src/repositories/build_lettre_attachments.rs`, `shared.rs`; book chapter 06 + pt-BR; settings examples |

Deferred: recording attachment metadata (count, sizes, hashes) in `notification_dispatch` for audit; storing attachments once per request instead of per recipient.
