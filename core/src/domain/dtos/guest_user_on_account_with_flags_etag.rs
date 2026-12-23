use super::{
    guest_flags_etag::GuestFlagsEtag, guest_user_on_account::GuestUserOnAccount,
};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A guest on an account with the tag of its current flag lists
///
/// Serialized as the guest's own fields plus `flagsEtag`, the value to send
/// back as `ifMatch` to replace the lists only if nobody changed them since.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestUserOnAccountWithFlagsEtag {
    /// The guest with its flag lists
    #[serde(flatten)]
    pub guest: GuestUserOnAccount,

    /// The tag of the guest's current permit and deny lists
    pub flags_etag: GuestFlagsEtag,
}

impl From<GuestUserOnAccount> for GuestUserOnAccountWithFlagsEtag {
    fn from(guest: GuestUserOnAccount) -> Self {
        Self {
            flags_etag: GuestFlagsEtag::of(&guest.flags()),
            guest,
        }
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    use chrono::Local;
    use uuid::Uuid;

    #[test]
    fn the_guest_fields_stay_and_the_etag_is_added() {
        let guest = GuestUserOnAccount {
            guest_user_id: Uuid::new_v4(),
            account_id: Uuid::new_v4(),
            created: Local::now(),
            permit_flags: vec!["alpha".to_string()],
            deny_flags: vec![],
        };

        let with_etag = GuestUserOnAccountWithFlagsEtag::from(guest.clone());
        let mut expected = serde_json::to_value(&guest).unwrap();
        expected["flagsEtag"] =
            serde_json::json!(GuestFlagsEtag::of(&guest.flags()).as_str());

        assert_eq!(serde_json::to_value(&with_etag).unwrap(), expected);
    }
}
