mod account_email_code_issuance;
mod connection_string;
mod meta;
mod token;

pub use account_email_code_issuance::*;
pub use connection_string::*;
pub use meta::*;
pub use token::*;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

// ? ---------------------------------------------------------------------------
// ? MultiTypeToken
//
// Data struct used to store different types of tokens
//
// ? ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub enum MultiTypeMeta {
    /// This is the user account token
    UserAccountConnectionString(UserAccountConnectionString),

    /// Email ownership one-time code (staff bootstrap)
    EmailOwnership(EmailOwnershipTokenMeta),
}

// ? ---------------------------------------------------------------------------
// ? Token
//
// Data struct used to store a token
//
// ? ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Token {
    id: Option<i32>,
    pub expiration: DateTime<Local>,
    pub meta: MultiTypeMeta,
}

impl Token {
    pub fn get_id(&self) -> Option<i32> {
        self.id
    }

    pub fn new(
        id: Option<i32>,
        expiration: DateTime<Local>,
        meta: MultiTypeMeta,
    ) -> Self {
        Self {
            id,
            expiration,
            meta,
        }
    }
}
