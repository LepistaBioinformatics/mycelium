use super::{BrowserFamily, OsFamily};

/// A family matches when its `User-Agent` contains every marker of an entry
type FamilyMarkers<Family> = [(&'static [&'static str], Family)];

/// Checked in order: Edge, Opera and Samsung Internet embed `Chrome/`, and
/// Chrome embeds `Safari/`, so the more specific families come first.
const BROWSER_MARKERS: &FamilyMarkers<BrowserFamily> = &[
    (&["Edg/"], BrowserFamily::Edge),
    (&["EdgA/"], BrowserFamily::Edge),
    (&["EdgiOS/"], BrowserFamily::Edge),
    (&["Edge/"], BrowserFamily::Edge),
    (&["OPR/"], BrowserFamily::Opera),
    (&["OPiOS/"], BrowserFamily::Opera),
    (&["SamsungBrowser/"], BrowserFamily::SamsungInternet),
    (&["Firefox/"], BrowserFamily::Firefox),
    (&["FxiOS/"], BrowserFamily::Firefox),
    (&["Chrome/"], BrowserFamily::Chrome),
    (&["CriOS/"], BrowserFamily::Chrome),
    (&["Chromium/"], BrowserFamily::Chrome),
    (&["Version/", "Safari/"], BrowserFamily::Safari),
];

/// Checked in order: iOS says "like Mac OS X", Android and ChromeOS say
/// "Linux" or "X11".
const OS_MARKERS: &FamilyMarkers<OsFamily> = &[
    (&["Windows"], OsFamily::Windows),
    (&["iPhone"], OsFamily::Ios),
    (&["iPad"], OsFamily::Ios),
    (&["iPod"], OsFamily::Ios),
    (&["CrOS"], OsFamily::ChromeOs),
    (&["Android"], OsFamily::Android),
    (&["Macintosh"], OsFamily::MacOs),
    (&["Mac OS X"], OsFamily::MacOs),
    (&["Linux"], OsFamily::Linux),
];

pub(super) fn browser_family_of(user_agent: &str) -> BrowserFamily {
    first_family(user_agent, BROWSER_MARKERS).unwrap_or(BrowserFamily::Other)
}

pub(super) fn os_family_of(user_agent: &str) -> OsFamily {
    first_family(user_agent, OS_MARKERS).unwrap_or(OsFamily::Other)
}

fn first_family<Family: Copy>(
    user_agent: &str,
    markers: &FamilyMarkers<Family>,
) -> Option<Family> {
    markers
        .iter()
        .find(|(needles, _)| {
            needles.iter().all(|needle| user_agent.contains(needle))
        })
        .map(|(_, family)| *family)
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn families(user_agent: &str) -> (BrowserFamily, OsFamily) {
        (browser_family_of(user_agent), os_family_of(user_agent))
    }

    #[test]
    fn desktop_browsers() {
        let cases = [
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                (BrowserFamily::Chrome, OsFamily::Windows),
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 \
                 Edg/131.0.2903.70",
                (BrowserFamily::Edge, OsFamily::Windows),
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36 \
                 OPR/115.0.0.0",
                (BrowserFamily::Opera, OsFamily::Windows),
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) \
                 Gecko/20100101 Firefox/133.0",
                (BrowserFamily::Firefox, OsFamily::Windows),
            ),
            (
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
                 AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 \
                 Safari/605.1.15",
                (BrowserFamily::Safari, OsFamily::MacOs),
            ),
            (
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
                 AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 \
                 Safari/537.36",
                (BrowserFamily::Chrome, OsFamily::MacOs),
            ),
            (
                "Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:133.0) \
                 Gecko/20100101 Firefox/133.0",
                (BrowserFamily::Firefox, OsFamily::Linux),
            ),
            (
                "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                (BrowserFamily::Chrome, OsFamily::Linux),
            ),
            (
                "Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                (BrowserFamily::Chrome, OsFamily::ChromeOs),
            ),
        ];

        for (user_agent, expected) in cases {
            assert_eq!(families(user_agent), expected, "{user_agent}");
        }
    }

    #[test]
    fn mobile_browsers() {
        let cases = [
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) \
                 AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 \
                 Mobile/15E148 Safari/604.1",
                (BrowserFamily::Safari, OsFamily::Ios),
            ),
            (
                "Mozilla/5.0 (iPad; CPU OS 17_7 like Mac OS X) \
                 AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.7 \
                 Mobile/15E148 Safari/604.1",
                (BrowserFamily::Safari, OsFamily::Ios),
            ),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) \
                 AppleWebKit/605.1.15 (KHTML, like Gecko) \
                 CriOS/131.0.6778.73 Mobile/15E148 Safari/604.1",
                (BrowserFamily::Chrome, OsFamily::Ios),
            ),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) \
                 AppleWebKit/605.1.15 (KHTML, like Gecko) FxiOS/133.0 \
                 Mobile/15E148 Safari/605.1.15",
                (BrowserFamily::Firefox, OsFamily::Ios),
            ),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) \
                 AppleWebKit/605.1.15 (KHTML, like Gecko) \
                 EdgiOS/131.0.2903.68 Version/18.0 Mobile/15E148 \
                 Safari/604.1",
                (BrowserFamily::Edge, OsFamily::Ios),
            ),
            (
                "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36",
                (BrowserFamily::Chrome, OsFamily::Android),
            ),
            (
                "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36 \
                 EdgA/131.0.2903.70",
                (BrowserFamily::Edge, OsFamily::Android),
            ),
            (
                "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36 \
                 OPR/86.0.0.0",
                (BrowserFamily::Opera, OsFamily::Android),
            ),
            (
                "Mozilla/5.0 (Linux; Android 13; SAMSUNG SM-S918B) \
                 AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/23.0 \
                 Chrome/115.0.0.0 Mobile Safari/537.36",
                (BrowserFamily::SamsungInternet, OsFamily::Android),
            ),
            (
                "Mozilla/5.0 (Android 14; Mobile; rv:133.0) Gecko/133.0 \
                 Firefox/133.0",
                (BrowserFamily::Firefox, OsFamily::Android),
            ),
            (
                "Mozilla/5.0 (Linux; Android 13; Pixel 7 Build/TQ3A; wv) \
                 AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 \
                 Chrome/131.0.0.0 Mobile Safari/537.36",
                (BrowserFamily::Chrome, OsFamily::Android),
            ),
        ];

        for (user_agent, expected) in cases {
            assert_eq!(families(user_agent), expected, "{user_agent}");
        }
    }

    #[test]
    fn garbage_and_non_browser_agents_are_other() {
        for user_agent in ["curl/8.5.0", "!!!", "", "Mozilla/5.0"] {
            assert_eq!(
                families(user_agent),
                (BrowserFamily::Other, OsFamily::Other),
                "{user_agent}"
            );
        }
    }
}
