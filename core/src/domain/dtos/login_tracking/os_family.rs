use serde::{Deserialize, Serialize};
use std::{
    fmt::{self, Display},
    str::FromStr,
};
use utoipa::ToSchema;

/// Operating system family read from a `User-Agent`
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum OsFamily {
    Windows,
    MacOs,
    Ios,
    Android,
    Linux,
    ChromeOs,

    /// A `User-Agent` none of the families above matches
    Other,

    /// No `User-Agent` at all
    Unknown,
}

impl OsFamily {
    fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::MacOs => "macos",
            Self::Ios => "ios",
            Self::Android => "android",
            Self::Linux => "linux",
            Self::ChromeOs => "chromeos",
            Self::Other => "other",
            Self::Unknown => "unknown",
        }
    }
}

impl Display for OsFamily {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for OsFamily {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "windows" => Ok(Self::Windows),
            "macos" => Ok(Self::MacOs),
            "ios" => Ok(Self::Ios),
            "android" => Ok(Self::Android),
            "linux" => Ok(Self::Linux),
            "chromeos" => Ok(Self::ChromeOs),
            "other" => Ok(Self::Other),
            "unknown" => Ok(Self::Unknown),
            _ => Err(format!("Invalid OS family: {value}")),
        }
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [OsFamily; 8] = [
        OsFamily::Windows,
        OsFamily::MacOs,
        OsFamily::Ios,
        OsFamily::Android,
        OsFamily::Linux,
        OsFamily::ChromeOs,
        OsFamily::Other,
        OsFamily::Unknown,
    ];

    #[test]
    fn display_round_trips_through_from_str_and_serde() {
        for family in ALL {
            let text = family.to_string();
            let json = serde_json::to_string(&family).unwrap();

            assert_eq!(text.parse::<OsFamily>().unwrap(), family);
            assert_eq!(json, format!("\"{text}\""));
        }
    }

    #[test]
    fn unknown_token_is_rejected() {
        assert!("beos".parse::<OsFamily>().is_err());
    }
}
