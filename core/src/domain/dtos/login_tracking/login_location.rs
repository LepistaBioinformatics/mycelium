use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Where a login came from, as resolved by the optional GeoIP database
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginLocation {
    /// ISO 3166-1 alpha-2 country code (e.g. `BR`)
    pub country_code: String,

    /// City name, when the database provides one
    pub city: Option<String>,
}
