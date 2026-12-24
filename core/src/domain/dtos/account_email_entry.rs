use super::user::User;

use chrono::{DateTime, Local};
use mycelium_base::utils::errors::{dto_err, MappedErrors};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// One address of the caller's account, as shown to its own person
///
/// The user's second factor, provider and names stay server side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountEmailEntry {
    /// The user that holds the address; the key to remove it or make it
    /// the principal
    pub user_id: Uuid,

    pub email: String,

    /// The address that receives the account's notices and holds its
    /// second factor
    pub is_principal: bool,

    pub created: DateTime<Local>,
}

impl TryFrom<User> for AccountEmailEntry {
    type Error = MappedErrors;

    fn try_from(user: User) -> Result<Self, Self::Error> {
        let Some(user_id) = user.id else {
            return dto_err("An account address must have a user id")
                .as_error();
        };

        Ok(Self {
            user_id,
            email: user.email.email(),
            is_principal: user.is_principal(),
            created: user.created,
        })
    }
}

impl AccountEmailEntry {
    /// The entries of the account's users, in the order given
    pub fn from_users(users: Vec<User>) -> Result<Vec<Self>, MappedErrors> {
        users.into_iter().map(Self::try_from).collect()
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::dtos::{email::Email, user::Provider};

    fn user(is_principal: bool) -> User {
        User::new_secondary_with_provider(
            None,
            Email::from_string("user-01@example.com".to_string()).unwrap(),
            Provider::Internal,
            None,
            None,
        )
        .unwrap()
        .with_principal(is_principal)
    }

    #[test]
    fn keeps_only_the_address_fields() {
        let mut user = user(true);
        let user_id = Uuid::new_v4();
        user.id = Some(user_id);

        let entry = AccountEmailEntry::try_from(user.clone()).unwrap();

        assert_eq!(entry.user_id, user_id);
        assert_eq!(entry.email, "user-01@example.com");
        assert!(entry.is_principal);
        assert_eq!(entry.created, user.created);

        let json = serde_json::to_value(&entry).unwrap();
        let mut keys: Vec<&String> = json.as_object().unwrap().keys().collect();
        keys.sort();

        assert_eq!(keys, ["created", "email", "isPrincipal", "userId"]);
    }

    #[test]
    fn converts_every_user_in_order() {
        let mut principal = user(true);
        principal.id = Some(Uuid::new_v4());
        let mut secondary = user(false);
        secondary.id = Some(Uuid::new_v4());

        let entries =
            AccountEmailEntry::from_users(vec![principal, secondary]).unwrap();

        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_principal);
        assert!(!entries[1].is_principal);
    }

    #[test]
    fn refuses_a_user_without_id() {
        assert!(AccountEmailEntry::try_from(user(false)).is_err());
    }
}
