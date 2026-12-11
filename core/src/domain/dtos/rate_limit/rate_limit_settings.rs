use super::{
    backend_timeout::BackendTimeout,
    global_rate_limits::GlobalRateLimits,
    ipv6_prefix_length::Ipv6PrefixLength,
    rate_limit_key_prefix::RateLimitKeyPrefix,
    rate_limit_keying::RateLimitKeying,
    rate_limit_mode::{
        RateLimitFailureMode, RateLimitHeadersMode, RateLimitMode,
    },
    rate_limit_policy::RateLimitPolicy,
    rate_limit_resilience::RateLimitResilience,
};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Validated `[api.rateLimit]` section.
#[derive(Debug, Clone, Default, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitSettings {
    pub mode: RateLimitMode,
    pub limits: GlobalRateLimits,
    pub keying: RateLimitKeying,
    pub resilience: RateLimitResilience,
    pub headers: RateLimitHeadersMode,
}

/// Raw flat TOML shape of `[api.rateLimit]`: every key sits at the same level.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RateLimitSettingsConfig {
    #[serde(default)]
    pub mode: RateLimitMode,
    pub max: Option<RateLimitPolicy>,
    pub default: Option<RateLimitPolicy>,
    pub per_client_ip: Option<RateLimitPolicy>,
    pub key_prefix: Option<String>,
    pub ipv6_prefix_length: Option<u8>,
    #[serde(default)]
    pub headers: RateLimitHeadersMode,
    #[serde(default)]
    pub failure_mode: RateLimitFailureMode,
    pub backend_timeout_ms: Option<u64>,
}

impl TryFrom<RateLimitSettingsConfig> for RateLimitSettings {
    type Error = String;

    fn try_from(config: RateLimitSettingsConfig) -> Result<Self, Self::Error> {
        if config.max.is_some_and(|max| max.shadow) {
            return Err(
                "api.rateLimit.max cannot be shadow: the ceiling is a hard \
                 limit"
                    .into(),
            );
        }

        let keying = RateLimitKeying {
            key_prefix: match config.key_prefix {
                Some(prefix) => RateLimitKeyPrefix::try_from(prefix)?,
                None => RateLimitKeyPrefix::default(),
            },
            ipv6_prefix_length: match config.ipv6_prefix_length {
                Some(length) => Ipv6PrefixLength::try_from(length)?,
                None => Ipv6PrefixLength::default(),
            },
        };

        let resilience = RateLimitResilience {
            failure_mode: config.failure_mode,
            backend_timeout: match config.backend_timeout_ms {
                Some(millis) => BackendTimeout::try_from(millis)?,
                None => BackendTimeout::default(),
            },
        };

        Ok(Self {
            mode: config.mode,
            limits: GlobalRateLimits {
                max: config.max,
                default: config.default,
                per_client_ip: config.per_client_ip,
            },
            keying,
            resilience,
            headers: config.headers,
        })
    }
}

impl<'de> Deserialize<'de> for RateLimitSettings {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let config = RateLimitSettingsConfig::deserialize(deserializer)?;

        Self::try_from(config).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Result<RateLimitSettings, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    #[test]
    fn empty_section_uses_defaults() {
        let settings = parse("{}").unwrap();

        assert_eq!(settings, RateLimitSettings::default());
        assert_eq!(settings.keying.ipv6_prefix_length.value(), 64);
        assert_eq!(settings.resilience.backend_timeout.millis(), 100);
    }

    #[test]
    fn max_cannot_be_shadow() {
        let err = parse(
            r#"{ "max": { "requests": 10, "periodSecs": 60, "shadow": true } }"#,
        )
        .unwrap_err();

        assert!(err.contains("api.rateLimit.max"));
    }

    #[test]
    fn out_of_range_values_are_rejected() {
        assert!(parse(r#"{ "ipv6PrefixLength": 31 }"#).is_err());
        assert!(parse(r#"{ "backendTimeoutMs": 0 }"#).is_err());
        assert!(parse(r#"{ "keyPrefix": "has space" }"#).is_err());
        assert!(parse(r#"{ "mode": "maybe" }"#).is_err());
        assert!(parse(r#"{ "failureMode": "ajar" }"#).is_err());
        assert!(parse(r#"{ "headers": "verbose" }"#).is_err());
    }

    #[test]
    fn unknown_keys_fail_the_boot() {
        assert!(parse(r#"{ "backendTimeout": 100 }"#).is_err());
    }

    #[test]
    fn a_zero_period_or_burst_is_refused() {
        assert!(
            parse(r#"{ "max": { "requests": 10, "periodSecs": 0 } }"#).is_err()
        );
        assert!(parse(
            r#"{ "default": { "requests": 10, "periodSecs": 60, "burst": 0 } }"#
        )
        .is_err());
    }

    #[test]
    fn unlimited_is_not_accepted_as_a_ceiling() {
        assert!(parse(r#"{ "max": "unlimited" }"#).is_err());
    }
}
