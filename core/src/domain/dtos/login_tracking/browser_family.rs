use serde::{Deserialize, Serialize};
use std::{
    fmt::{self, Display},
    str::FromStr,
};
use utoipa::ToSchema;

/// Browser family read from a `User-Agent`, stable across browser updates
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum BrowserFamily {
    Edge,
    Opera,
    SamsungInternet,
    Firefox,
    Chrome,
    Safari,

    /// A `User-Agent` none of the families above matches
    Other,

    /// No `User-Agent` at all
    Unknown,
}

impl BrowserFamily {
    fn as_str(self) -> &'static str {
        match self {
            Self::Edge => "edge",
            Self::Opera => "opera",
            Self::SamsungInternet => "samsung-internet",
            Self::Firefox => "firefox",
            Self::Chrome => "chrome",
            Self::Safari => "safari",
            Self::Other => "other",
            Self::Unknown => "unknown",
        }
    }

    /// The browser's product name, `None` when it was not recognized
    pub fn product_name(self) -> Option<&'static str> {
        match self {
            Self::Edge => Some("Microsoft Edge"),
            Self::Opera => Some("Opera"),
            Self::SamsungInternet => Some("Samsung Internet"),
            Self::Firefox => Some("Firefox"),
            Self::Chrome => Some("Chrome"),
            Self::Safari => Some("Safari"),
            Self::Other | Self::Unknown => None,
        }
    }
}

impl Display for BrowserFamily {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for BrowserFamily {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "edge" => Ok(Self::Edge),
            "opera" => Ok(Self::Opera),
            "samsung-internet" => Ok(Self::SamsungInternet),
            "firefox" => Ok(Self::Firefox),
            "chrome" => Ok(Self::Chrome),
            "safari" => Ok(Self::Safari),
            "other" => Ok(Self::Other),
            "unknown" => Ok(Self::Unknown),
            _ => Err(format!("Invalid browser family: {value}")),
        }
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [BrowserFamily; 8] = [
        BrowserFamily::Edge,
        BrowserFamily::Opera,
        BrowserFamily::SamsungInternet,
        BrowserFamily::Firefox,
        BrowserFamily::Chrome,
        BrowserFamily::Safari,
        BrowserFamily::Other,
        BrowserFamily::Unknown,
    ];

    #[test]
    fn display_round_trips_through_from_str_and_serde() {
        for family in ALL {
            let text = family.to_string();
            let json = serde_json::to_string(&family).unwrap();

            assert_eq!(text.parse::<BrowserFamily>().unwrap(), family);
            assert_eq!(json, format!("\"{text}\""));
        }
    }

    #[test]
    fn unknown_token_is_rejected() {
        assert!("netscape".parse::<BrowserFamily>().is_err());
    }

    #[test]
    fn only_recognized_families_have_a_product_name() {
        assert_eq!(BrowserFamily::Edge.product_name(), Some("Microsoft Edge"));
        assert_eq!(BrowserFamily::Other.product_name(), None);
        assert_eq!(BrowserFamily::Unknown.product_name(), None);
    }
}
