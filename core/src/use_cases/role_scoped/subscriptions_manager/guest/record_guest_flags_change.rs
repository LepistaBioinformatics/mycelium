use crate::{
    domain::{
        dtos::{
            guest_flags_transition::GuestFlagsTransition,
            resource_audit_log::{
                ResourceAuditEventKind, ResourceAuditResourceType,
            },
            written_by::WrittenBy,
        },
        entities::ResourceAuditLogRegistration,
    },
    use_cases::shared::audit::emit_resource_audit_event,
};

use uuid::Uuid;

/// Record a written guest flags change in the account's audit trail
///
/// The metadata names the guest by its user id and role id, never by email,
/// and carries the flags the change added and removed, per kind.
#[tracing::instrument(name = "record_guest_flags_change", skip_all)]
pub(super) async fn record_guest_flags_change(
    audit_repo: Box<&dyn ResourceAuditLogRegistration>,
    actor_account_id: Uuid,
    tenant_id: Uuid,
    guest_role_id: Uuid,
    transition: &GuestFlagsTransition,
) {
    let diff = transition.diff();

    emit_resource_audit_event(
        audit_repo,
        ResourceAuditResourceType::Account,
        transition.guest.account_id,
        Some(tenant_id),
        ResourceAuditEventKind::Updated,
        WrittenBy::new_from_account(actor_account_id),
        serde_json::json!({
            "action": "update_guest_flags",
            "guestUserId": transition.guest.guest_user_id,
            "guestRoleId": guest_role_id,
            "added": diff.added,
            "removed": diff.removed,
        }),
    )
    .await;
}
