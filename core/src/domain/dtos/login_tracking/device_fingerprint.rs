use super::{
    normalize_user_agent::{browser_family_of, os_family_of},
    BrowserFamily, OsFamily, UserAgentText,
};

use serde::{Deserialize, Serialize};
use std::{
    fmt::{self, Display},
    str::FromStr,
};
use utoipa::ToSchema;

/// Coarse device signal: browser family + OS family
///
/// Its text form (`chrome/windows`) is what storage keeps and compares.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct DeviceFingerprint {
    pub browser_family: BrowserFamily,
    pub os_family: OsFamily,
}

impl DeviceFingerprint {
    /// Missing or blank `User-Agent` → `unknown/unknown`
    pub fn from_user_agent(user_agent: Option<&UserAgentText>) -> Self {
        let Some(text) = user_agent.map(UserAgentText::as_str) else {
            return Self::unknown();
        };

        if text.trim().is_empty() {
            return Self::unknown();
        }

        Self {
            browser_family: browser_family_of(text),
            os_family: os_family_of(text),
        }
    }

    fn unknown() -> Self {
        Self {
            browser_family: BrowserFamily::Unknown,
            os_family: OsFamily::Unknown,
        }
    }
}

impl Display for DeviceFingerprint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.browser_family, self.os_family)
    }
}

impl FromStr for DeviceFingerprint {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (browser, os) = value
            .split_once('/')
            .ok_or_else(|| format!("Invalid device fingerprint: {value}"))?;

        Ok(Self {
            browser_family: browser.parse()?,
            os_family: os.parse()?,
        })
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const CHROME_WINDOWS: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
        AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 \
        Safari/537.36";

    #[test]
    fn fingerprint_is_read_from_the_user_agent() {
        let user_agent = UserAgentText::new(CHROME_WINDOWS);

        let fingerprint = DeviceFingerprint::from_user_agent(Some(&user_agent));

        assert_eq!(fingerprint.browser_family, BrowserFamily::Chrome);
        assert_eq!(fingerprint.os_family, OsFamily::Windows);
        assert_eq!(fingerprint.to_string(), "chrome/windows");
    }

    #[test]
    fn missing_or_blank_user_agent_is_unknown() {
        let blank = UserAgentText::new("  ");

        for user_agent in [None, Some(&blank)] {
            assert_eq!(
                DeviceFingerprint::from_user_agent(user_agent).to_string(),
                "unknown/unknown"
            );
        }
    }

    #[test]
    fn fingerprint_ignores_browser_version() {
        let old = UserAgentText::new(CHROME_WINDOWS);
        let new = UserAgentText::new(
            &CHROME_WINDOWS.replace("Chrome/131", "Chrome/140"),
        );

        assert_eq!(
            DeviceFingerprint::from_user_agent(Some(&old)),
            DeviceFingerprint::from_user_agent(Some(&new))
        );
    }

    #[test]
    fn text_form_round_trips() {
        let fingerprint = DeviceFingerprint {
            browser_family: BrowserFamily::SamsungInternet,
            os_family: OsFamily::Android,
        };

        assert_eq!(
            "samsung-internet/android".parse::<DeviceFingerprint>(),
            Ok(fingerprint)
        );
        assert!("chrome".parse::<DeviceFingerprint>().is_err());
        assert!("chrome/beos".parse::<DeviceFingerprint>().is_err());
    }
}
