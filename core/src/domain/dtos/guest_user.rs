use super::{
    account::Account, email::Email, guest_flags_change::GuestFlags,
    guest_flags_etag::GuestFlagsEtag, guest_role::GuestRole,
};

use chrono::{DateTime, Local};
use mycelium_base::{
    dtos::{Children, Parent},
    utils::errors::{dto_err, MappedErrors},
};
use serde::{Deserialize, Serialize};
use utoipa::{ToResponse, ToSchema};
use uuid::Uuid;

#[derive(
    Clone, Debug, Deserialize, Serialize, ToSchema, Eq, PartialEq, ToResponse,
)]
#[serde(rename_all = "camelCase")]
pub struct GuestUser {
    /// The guest user id
    pub id: Option<Uuid>,

    /// The guest user email
    ///
    /// The email is used to identify the guest user connection with the target
    /// account.
    ///
    pub email: Email,

    /// The guest user role
    pub guest_role: Parent<GuestRole, Uuid>,

    /// The guesting date
    pub created: DateTime<Local>,

    /// The last updated date
    pub updated: Option<DateTime<Local>>,

    /// The account which the guest user is connected to
    pub accounts: Option<Children<Account, Uuid>>,

    /// The guest user is verified
    ///
    /// WHile the user is not verified, the user will not be able to access
    /// the account.
    ///
    pub was_verified: bool,

    /// The permit flags of the guest on the listed account
    ///
    /// Filled only when guests are listed for one account; absent from every
    /// other response.
    ///
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permit_flags: Option<Vec<String>>,

    /// The deny flags of the guest on the listed account
    ///
    /// Filled only when guests are listed for one account; absent from every
    /// other response.
    ///
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deny_flags: Option<Vec<String>>,

    /// The tag of the guest's flag lists on the listed account
    ///
    /// Send it back as `ifMatch` to replace the lists only if nobody changed
    /// them since. Filled only when guests are listed for one account.
    ///
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags_etag: Option<GuestFlagsEtag>,
}

impl GuestUser {
    pub fn guest_role_id(&self) -> Result<Uuid, MappedErrors> {
        match self.guest_role.to_owned() {
            Parent::Id(id) => Ok(id),
            Parent::Record(record) => match record.id {
                Some(id) => Ok(id),
                None => dto_err("Guest role id is required").as_error(),
            },
        }
    }

    pub fn build_role_url(&self, base_url: String) -> Result<String, ()> {
        match self.guest_role.to_owned() {
            Parent::Id(id) => Ok(format!("{}/{}", base_url, id)),
            Parent::Record(record) => match record.id {
                Some(id) => Ok(format!("{}/{}", base_url, id)),
                None => Err(()),
            },
        }
    }

    /// The guest with the tag of its flag lists, when the lists are present
    ///
    /// A missing list counts as empty.
    pub fn with_flags_etag(self) -> Self {
        if self.permit_flags.is_none() && self.deny_flags.is_none() {
            return self;
        }

        let flags = GuestFlags {
            permit: self.permit_flags.to_owned().unwrap_or_default(),
            deny: self.deny_flags.to_owned().unwrap_or_default(),
        };

        Self {
            flags_etag: Some(GuestFlagsEtag::of(&flags)),
            ..self
        }
    }

    pub fn new_unverified(
        email: Email,
        guest_role: Parent<GuestRole, Uuid>,
        accounts: Option<Children<Account, Uuid>>,
    ) -> Self {
        Self {
            id: None,
            email,
            guest_role,
            created: Local::now(),
            updated: None,
            accounts,
            was_verified: false,
            permit_flags: None,
            deny_flags: None,
            flags_etag: None,
        }
    }

    pub fn new_existing(
        id: Uuid,
        email: Email,
        guest_role: Parent<GuestRole, Uuid>,
        created: DateTime<Local>,
        updated: Option<DateTime<Local>>,
        accounts: Option<Children<Account, Uuid>>,
        was_verified: bool,
    ) -> Self {
        Self {
            id: Some(id),
            email,
            guest_role,
            created,
            updated,
            accounts,
            was_verified,
            permit_flags: None,
            deny_flags: None,
            flags_etag: None,
        }
    }
}
