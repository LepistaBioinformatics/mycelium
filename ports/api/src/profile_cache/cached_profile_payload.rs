use base64::{engine::general_purpose, Engine};
use myc_http_tools::Profile;
use mycelium_base::utils::errors::{dto_err, MappedErrors};

/// `"<generation>.<base64 of the profile json>"`
///
/// The generation is the user's generation observed before the profile was
/// read from the database (PCE-01).
pub(crate) fn encode_cached_profile(
    generation: u64,
    profile: &Profile,
) -> Result<String, MappedErrors> {
    let serialized_profile = serde_json::to_string(profile).map_err(|err| {
        dto_err(format!("Unable to serialize the cached profile: {err}"))
    })?;

    let encoded_profile =
        general_purpose::STANDARD.encode(serialized_profile.as_bytes());

    Ok(format!("{generation}.{encoded_profile}"))
}

/// The generation and profile of a cached value; `None` when the value is
/// not in the current format
pub(crate) fn decode_cached_profile(payload: &str) -> Option<(u64, Profile)> {
    let (generation, encoded_profile) = payload.split_once('.')?;
    let generation = generation.parse::<u64>().ok()?;
    let profile_bytes =
        general_purpose::STANDARD.decode(encoded_profile).ok()?;
    let profile = serde_json::from_slice::<Profile>(&profile_bytes).ok()?;

    Some((generation, profile))
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn profile() -> Profile {
        Profile::new(
            vec![],
            Uuid::from_u128(42),
            false,
            false,
            false,
            true,
            true,
            true,
            false,
            false,
            None,
            None,
            None,
        )
    }

    #[test]
    fn encoded_profile_round_trips_with_its_generation() {
        let payload = encode_cached_profile(17, &profile()).unwrap();

        assert!(payload.starts_with("17."));
        assert_eq!(decode_cached_profile(&payload), Some((17, profile())));
    }

    #[test]
    fn generation_zero_round_trips() {
        let payload = encode_cached_profile(0, &profile()).unwrap();

        assert_eq!(decode_cached_profile(&payload), Some((0, profile())));
    }

    #[test]
    fn values_in_other_formats_do_not_decode() {
        let legacy = general_purpose::STANDARD
            .encode(serde_json::to_string(&profile()).unwrap());

        assert_eq!(decode_cached_profile(&legacy), None);
        assert_eq!(decode_cached_profile("x.e30="), None);
        assert_eq!(decode_cached_profile("3.not base64"), None);
        assert_eq!(decode_cached_profile("3.e30="), None);
        assert_eq!(decode_cached_profile(""), None);
    }
}
