use crate::domain::dtos::{
    security_group::{PermissionedRole, SecurityGroup},
    service::Service,
};

/// Every role named by a route group or by a JSON-RPC method rule, repeats
/// included.
pub(super) fn collect_declared_roles(
    services: &[Service],
) -> impl Iterator<Item = &PermissionedRole> {
    services
        .iter()
        .flat_map(|service| &service.routes)
        .flat_map(|route| {
            let rule_groups = route
                .json_rpc
                .iter()
                .flat_map(|policy| policy.methods.as_slice())
                .filter_map(|rule| rule.group.as_ref());

            std::iter::once(&route.security_group).chain(rule_groups)
        })
        .filter_map(|group| match group {
            SecurityGroup::ProtectedByRoles(roles) => Some(roles),
            _ => None,
        })
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_of_routes_and_method_rules_are_collected() {
        let service: Service = serde_json::from_value(serde_json::json!({
            "name": "service-01",
            "host": "localhost:8080",
            "healthCheckPath": "/health",
            "protocol": "http",
            "routes": [{
                "group": { "protectedByRoles": [{ "name": "reader" }] },
                "methods": ["POST"],
                "path": "/rpc",
                "jsonRpc": { "methods": [
                    { "method": "a" },
                    {
                        "method": "b",
                        "group": {
                            "protectedByRoles": [{ "name": "admin" }]
                        }
                    }
                ]}
            }]
        }))
        .unwrap();

        let names: Vec<_> =
            collect_declared_roles(std::slice::from_ref(&service))
                .map(|role| role.name.as_str())
                .collect();

        assert_eq!(names, ["reader", "admin"]);
    }
}
