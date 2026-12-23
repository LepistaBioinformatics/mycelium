use myc_core::domain::dtos::security_group::PermissionedRole;
use myc_http_tools::Email;
use openssl::sha::Sha256;
use uuid::Uuid;

/// The entry and generation keys of one profile request
pub(crate) struct ProfileCacheKeys {
    pub(crate) entry_key: String,
    pub(crate) generation_key: String,
}

impl ProfileCacheKeys {
    pub(crate) fn for_request(
        email: &Email,
        tenant: Option<Uuid>,
        roles: &Option<Vec<PermissionedRole>>,
    ) -> Self {
        Self {
            entry_key: profile_entry_key(email, tenant, roles),
            generation_key: profile_generation_key(email),
        }
    }
}

/// The hex SHA-256 of the normalized email, shared by every key of a user
pub(crate) fn subject_tag(email: &Email) -> String {
    tag_of_normalized_email(&email.email())
}

/// `v2:profile:{<tag>}:<hash of tenant and roles>`
///
/// The braces are a Redis Cluster hash tag: every key of a user lands on
/// the same slot as the user's generation key.
pub(crate) fn profile_entry_key(
    email: &Email,
    tenant: Option<Uuid>,
    roles: &Option<Vec<PermissionedRole>>,
) -> String {
    let tag = subject_tag(email);
    let request_hash = hash_tenant_and_roles(&email.email(), tenant, roles);

    format!("v2:profile:{{{tag}}}:{request_hash}")
}

/// `v2:profile:{<tag>}:gen`
pub(crate) fn profile_generation_key(email: &Email) -> String {
    generation_key_of_normalized_email(&email.email())
}

/// The generation key of an email read from the database
///
/// The stored value is normalized like a request email; a value that does not
/// parse falls back to its trimmed lowercase form.
pub(crate) fn profile_generation_key_of_stored_email(email: &str) -> String {
    generation_key_of_normalized_email(&normalize_stored_email(email))
}

fn normalize_stored_email(email: &str) -> String {
    let trimmed = email.trim();

    Email::from_string(trimmed.to_owned())
        .map(|parsed| parsed.email())
        .unwrap_or_else(|_| trimmed.to_lowercase())
}

fn generation_key_of_normalized_email(normalized_email: &str) -> String {
    let tag = tag_of_normalized_email(normalized_email);

    format!("v2:profile:{{{tag}}}:gen")
}

fn tag_of_normalized_email(normalized_email: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(normalized_email.as_bytes());

    hex::encode(hasher.finish())
}

/// The tenant and roles of the request; an absent tenant or role list is
/// replaced by a uuid derived from the email, so the keys stay distinct
fn hash_tenant_and_roles(
    normalized_email: &str,
    tenant: Option<Uuid>,
    roles: &Option<Vec<PermissionedRole>>,
) -> String {
    let email_based_uuid =
        Uuid::new_v3(&Uuid::NAMESPACE_DNS, normalized_email.as_bytes());

    let mut hasher = Sha256::new();
    hasher.update(tenant.unwrap_or(email_based_uuid).as_bytes());

    let permissioned_roles = match roles {
        Some(roles) => join_permissioned_roles(roles),
        None => email_based_uuid.to_string(),
    };

    hasher.update(permissioned_roles.as_bytes());

    hex::encode(hasher.finish())
}

fn join_permissioned_roles(roles: &[PermissionedRole]) -> String {
    roles
        .iter()
        .map(|role| {
            format!(
                "{name}:{permission}",
                name = role.name,
                permission =
                    role.permission.clone().unwrap_or_default().to_i32()
            )
        })
        .collect::<Vec<_>>()
        .join("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use myc_core::domain::dtos::guest_role::Permission;

    fn email(raw: &str) -> Email {
        Email::from_string(raw.to_string()).unwrap()
    }

    fn role(name: &str, permission: Permission) -> PermissionedRole {
        PermissionedRole {
            name: name.to_string(),
            permission: Some(permission),
        }
    }

    fn tag_of(key: &str) -> &str {
        let start = key.find('{').unwrap();
        let end = key.find('}').unwrap();

        &key[start..=end]
    }

    #[test]
    fn generation_key_has_the_exact_format() {
        let user = email("user@example.com");
        let tag = subject_tag(&user);

        assert_eq!(tag.len(), 64);
        assert_eq!(
            profile_generation_key(&user),
            format!("v2:profile:{{{tag}}}:gen")
        );
    }

    #[test]
    fn entry_and_generation_keys_share_the_tag() {
        let user = email("user@example.com");
        let entry = profile_entry_key(&user, None, &None);
        let generation = profile_generation_key(&user);

        assert!(entry.starts_with("v2:profile:{"));
        assert_eq!(tag_of(&entry), tag_of(&generation));
        assert_ne!(entry, generation);
    }

    #[test]
    fn entry_keys_differ_by_tenant_and_roles() {
        let user = email("user@example.com");
        let tenant = Some(Uuid::from_u128(7));
        let readers = Some(vec![role("viewer", Permission::Read)]);
        let writers = Some(vec![role("viewer", Permission::Write)]);

        let keys = [
            profile_entry_key(&user, None, &None),
            profile_entry_key(&user, tenant, &None),
            profile_entry_key(&user, None, &readers),
            profile_entry_key(&user, None, &writers),
            profile_entry_key(&user, tenant, &readers),
        ];

        let distinct: std::collections::HashSet<_> = keys.iter().collect();
        assert_eq!(distinct.len(), keys.len());
    }

    #[test]
    fn absent_tenant_and_roles_stay_distinct_between_users() {
        let first = profile_entry_key(&email("a@example.com"), None, &None);
        let second = profile_entry_key(&email("b@example.com"), None, &None);

        assert_ne!(first, second);
    }

    #[test]
    fn keys_ignore_email_casing() {
        let lower = email("user@example.com");
        let upper = email("User@Example.COM");

        assert_eq!(subject_tag(&lower), subject_tag(&upper));
        assert_eq!(
            profile_entry_key(&lower, None, &None),
            profile_entry_key(&upper, None, &None)
        );
        assert_eq!(
            profile_generation_key(&lower),
            profile_generation_key_of_stored_email(" User@Example.COM ")
        );
    }

    #[test]
    fn unparsable_stored_email_falls_back_to_lowercase() {
        let fallback = profile_generation_key_of_stored_email(" NOT-AN-EMAIL ");

        assert_eq!(
            fallback,
            generation_key_of_normalized_email("not-an-email")
        );
    }

    #[test]
    fn for_request_builds_both_keys() {
        let user = email("user@example.com");
        let keys = ProfileCacheKeys::for_request(&user, None, &None);

        assert_eq!(keys.entry_key, profile_entry_key(&user, None, &None));
        assert_eq!(keys.generation_key, profile_generation_key(&user));
    }
}
