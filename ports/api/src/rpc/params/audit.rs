use myc_core::domain::dtos::resource_audit_log::ResourceAuditResourceType;
use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::Deserialize;
use uuid::Uuid;

/// Resource types `audit.resourceTrail.fetch` accepts. The OpenRPC `enum`,
/// the invalid-params message and the parsing in the dispatcher all derive
/// from this list, so they cannot drift apart.
///
/// It holds every `ResourceAuditResourceType`, as REST accepts.
pub(crate) const RPC_AUDIT_RESOURCE_TYPES: [ResourceAuditResourceType; 9] = [
    ResourceAuditResourceType::Account,
    ResourceAuditResourceType::AccountMeta,
    ResourceAuditResourceType::User,
    ResourceAuditResourceType::Tenant,
    ResourceAuditResourceType::TenantMeta,
    ResourceAuditResourceType::GuestRole,
    ResourceAuditResourceType::Webhook,
    ResourceAuditResourceType::FederationResolution,
    ResourceAuditResourceType::FederationTranslation,
];

/// The camelCase wire names of [`RPC_AUDIT_RESOURCE_TYPES`], as serde writes
/// them.
pub(crate) fn rpc_audit_resource_type_names() -> Vec<String> {
    RPC_AUDIT_RESOURCE_TYPES
        .iter()
        .filter_map(|resource_type| {
            serde_json::to_value(resource_type)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
        })
        .collect()
}

/// Parses a wire name into one of [`RPC_AUDIT_RESOURCE_TYPES`].
pub(crate) fn parse_rpc_audit_resource_type(
    name: &str,
) -> Option<ResourceAuditResourceType> {
    let resource_type: ResourceAuditResourceType =
        serde_json::from_value(serde_json::Value::from(name)).ok()?;

    RPC_AUDIT_RESOURCE_TYPES
        .contains(&resource_type)
        .then_some(resource_type)
}

fn resource_type_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "description": "Type of the audited resource",
        "enum": rpc_audit_resource_type_names(),
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FetchResourceAuditTrailParams {
    #[schemars(schema_with = "resource_type_schema")]
    pub resource_type: String,
    pub resource_id: Uuid,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpc::openrpc::schema::param_schema_value;

    /// Fails to compile when a variant is added to
    /// `ResourceAuditResourceType`, so the new variant gets an explicit
    /// decision about JSON-RPC support.
    fn is_accepted_over_rpc(resource_type: &ResourceAuditResourceType) -> bool {
        match resource_type {
            ResourceAuditResourceType::Account
            | ResourceAuditResourceType::AccountMeta
            | ResourceAuditResourceType::User
            | ResourceAuditResourceType::Tenant
            | ResourceAuditResourceType::TenantMeta
            | ResourceAuditResourceType::GuestRole
            | ResourceAuditResourceType::Webhook
            | ResourceAuditResourceType::FederationResolution
            | ResourceAuditResourceType::FederationTranslation => true,
        }
    }

    #[test]
    fn accepted_list_matches_the_exhaustive_decision() {
        let all = [
            ResourceAuditResourceType::Account,
            ResourceAuditResourceType::AccountMeta,
            ResourceAuditResourceType::User,
            ResourceAuditResourceType::Tenant,
            ResourceAuditResourceType::TenantMeta,
            ResourceAuditResourceType::GuestRole,
            ResourceAuditResourceType::Webhook,
            ResourceAuditResourceType::FederationResolution,
            ResourceAuditResourceType::FederationTranslation,
        ];

        for resource_type in all {
            assert_eq!(
                RPC_AUDIT_RESOURCE_TYPES.contains(&resource_type),
                is_accepted_over_rpc(&resource_type),
                "{resource_type:?}"
            );
        }
    }

    #[test]
    fn schema_enum_lists_every_accepted_resource_type() {
        let schema = param_schema_value::<FetchResourceAuditTrailParams>();
        let resource_type = &schema["properties"]["resourceType"];

        assert_eq!(resource_type["type"], "string");
        assert_eq!(
            resource_type["enum"],
            serde_json::json!([
                "account",
                "accountMeta",
                "user",
                "tenant",
                "tenantMeta",
                "guestRole",
                "webhook",
                "federationResolution",
                "federationTranslation"
            ])
        );
    }

    #[test]
    fn every_listed_name_parses_and_others_are_refused() {
        for name in rpc_audit_resource_type_names() {
            assert!(parse_rpc_audit_resource_type(&name).is_some(), "{name}");
        }

        assert!(parse_rpc_audit_resource_type("federationResolution").is_some());
        assert!(parse_rpc_audit_resource_type("Account").is_none());
        assert!(parse_rpc_audit_resource_type("unknown").is_none());
    }
}
