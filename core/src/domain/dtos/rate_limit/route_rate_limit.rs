use super::rate_limit_policy::RateLimitPolicy;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;
use utoipa::{
    openapi::{
        schema::{ObjectBuilder, OneOfBuilder, Schema, Type},
        Ref, RefOr,
    },
    PartialSchema, ToSchema,
};

/// Rate limit declared on a route: a policy, or `"unlimited"` to take the
/// route out of the service budget (the global `max` still applies).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteRateLimit {
    Limited(RateLimitPolicy),
    Unlimited,
}

const UNLIMITED: &str = "unlimited";

/// The wire format is a policy table or the string `"unlimited"`, which the
/// derive cannot describe: write the `oneOf` by hand.
impl PartialSchema for RouteRateLimit {
    fn schema() -> RefOr<Schema> {
        OneOfBuilder::new()
            .item(Ref::from_schema_name("RateLimitPolicy"))
            .item(
                ObjectBuilder::new()
                    .schema_type(Type::String)
                    .enum_values(Some([UNLIMITED])),
            )
            .into()
    }
}

impl ToSchema for RouteRateLimit {
    fn name() -> Cow<'static, str> {
        Cow::Borrowed("RouteRateLimit")
    }

    /// Registers `RateLimitPolicy`, so the `$ref` above always resolves.
    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        schemas
            .push((RateLimitPolicy::name().into(), RateLimitPolicy::schema()));
        <RateLimitPolicy as ToSchema>::schemas(schemas);
    }
}

impl<'de> Deserialize<'de> for RouteRateLimit {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;

        match value.as_str() {
            Some(UNLIMITED) => Ok(Self::Unlimited),
            Some(_) => Err(serde::de::Error::custom(
                "rateLimit accepts a table or \"unlimited\"",
            )),
            None => RateLimitPolicy::deserialize(value)
                .map(Self::Limited)
                .map_err(serde::de::Error::custom),
        }
    }
}

impl Serialize for RouteRateLimit {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Limited(policy) => policy.serialize(serializer),
            Self::Unlimited => serializer.serialize_str(UNLIMITED),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_limited_and_string_is_unlimited() {
        let limited: RouteRateLimit =
            serde_json::from_str(r#"{ "requests": 2, "periodSecs": 60 }"#)
                .unwrap();
        let unlimited: RouteRateLimit =
            serde_json::from_str(r#""unlimited""#).unwrap();

        assert!(matches!(limited, RouteRateLimit::Limited(_)));
        assert_eq!(unlimited, RouteRateLimit::Unlimited);
    }

    #[test]
    fn other_strings_are_rejected() {
        assert!(
            serde_json::from_str::<RouteRateLimit>(r#""Unlimited""#).is_err()
        );
        assert!(serde_json::from_str::<RouteRateLimit>(r#""none""#).is_err());
    }
}

#[cfg(test)]
mod schema_tests {
    use super::*;
    use utoipa::PartialSchema;

    #[test]
    fn the_schema_describes_a_policy_or_the_unlimited_string() {
        let json = serde_json::to_value(RouteRateLimit::schema()).unwrap();

        let one_of = json["oneOf"].as_array().unwrap();
        assert_eq!(one_of.len(), 2);
        assert_eq!(one_of[0]["$ref"], "#/components/schemas/RateLimitPolicy");
        assert_eq!(one_of[1]["enum"], serde_json::json!(["unlimited"]));
    }
}
