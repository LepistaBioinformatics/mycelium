use super::{
    burst_size::BurstSize, period_secs::PeriodSecs, request_count::RequestCount,
};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A rate limit policy: `requests` per `periodSecs`, with a `burst` tolerance.
///
/// In shadow mode (`shadow = true`) the policy is evaluated and measured but
/// never rejects a request.
#[derive(Debug, Clone, Copy, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitPolicy {
    pub requests: RequestCount,
    pub period_secs: PeriodSecs,
    /// Optional in the TOML: defaults to `requests`.
    #[schema(required = false)]
    pub burst: BurstSize,
    #[serde(default)]
    pub shadow: bool,
}

/// Raw TOML shape of a [`RateLimitPolicy`].
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RateLimitPolicyConfig {
    pub requests: u32,
    pub period_secs: u32,
    pub burst: Option<u32>,
    #[serde(default)]
    pub shadow: bool,
}

impl TryFrom<RateLimitPolicyConfig> for RateLimitPolicy {
    type Error = String;

    fn try_from(config: RateLimitPolicyConfig) -> Result<Self, Self::Error> {
        let requests = RequestCount::try_from(config.requests)?;
        let period_secs = PeriodSecs::try_from(config.period_secs)?;
        let burst = BurstSize::new(
            config.burst.unwrap_or(config.requests),
            config.requests,
        )?;

        Ok(Self {
            requests,
            period_secs,
            burst,
            shadow: config.shadow,
        })
    }
}

impl<'de> Deserialize<'de> for RateLimitPolicy {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let config = RateLimitPolicyConfig::deserialize(deserializer)?;

        Self::try_from(config).map_err(serde::de::Error::custom)
    }
}

impl RateLimitPolicy {
    /// Emission interval in microseconds: `ceil(periodSecs * 1e6 / requests)`.
    pub fn rate_micros(&self) -> u64 {
        let period = u64::from(self.period_secs.value()) * 1_000_000;
        let requests = u64::from(self.requests.value());

        period.div_ceil(requests)
    }

    /// Stable text used inside rate limit keys: `requests.period.burst`.
    pub fn fingerprint(&self) -> String {
        format!(
            "{}.{}.{}",
            self.requests.value(),
            self.period_secs.value(),
            self.burst.value()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_and_shadow_are_optional_in_the_schema() {
        use utoipa::PartialSchema;
        let json = serde_json::to_value(RateLimitPolicy::schema()).unwrap();

        let required: Vec<&str> = json["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        assert_eq!(required, vec!["requests", "periodSecs"]);
    }

    fn parse(json: &str) -> Result<RateLimitPolicy, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    #[test]
    fn burst_defaults_to_requests() {
        let policy = parse(r#"{ "requests": 60, "periodSecs": 60 }"#).unwrap();

        assert_eq!(policy.burst.value(), 60);
        assert!(!policy.shadow);
    }

    #[test]
    fn invalid_values_name_the_field() {
        let err = parse(r#"{ "requests": 0, "periodSecs": 60 }"#).unwrap_err();
        assert!(err.contains("rateLimit.requests"));

        let err =
            parse(r#"{ "requests": 1, "periodSecs": 86401 }"#).unwrap_err();
        assert!(err.contains("rateLimit.periodSecs"));

        let err = parse(r#"{ "requests": 5, "periodSecs": 1, "burst": 6 }"#)
            .unwrap_err();
        assert!(err.contains("rateLimit.burst"));
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let err = parse(r#"{ "requests": 1, "periodSecs": 60, "period": 60 }"#)
            .unwrap_err();

        assert!(err.contains("period"));
    }

    #[test]
    fn rate_micros_rounds_up() {
        let policy = parse(r#"{ "requests": 7, "periodSecs": 1 }"#).unwrap();

        assert_eq!(policy.rate_micros(), 142_858);
    }
}
