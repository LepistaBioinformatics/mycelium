use schemars::JsonSchema;
use serde::Deserialize;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Account emails (add, confirm, remove, make principal)
// ---------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AddAccountEmailParams {
    #[schemars(description = "Address to add to the caller's account")]
    pub email: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmAccountEmailParams {
    #[schemars(description = "Address the code was sent to")]
    pub email: String,
    #[schemars(description = "The 8-digit code received by email")]
    pub code: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoveAccountEmailParams {
    #[schemars(description = "User holding the address (userId of the list)")]
    pub user_id: Uuid,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MakeAccountEmailPrincipalParams {
    #[schemars(description = "User holding the address (userId of the list)")]
    pub user_id: Uuid,
}
