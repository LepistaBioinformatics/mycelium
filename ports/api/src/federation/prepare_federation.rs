use super::{FederationPostQuantumSigning, FederationSigning};

use myc_core::{
    domain::{
        dtos::{
            native_error_codes::NativeErrorCodes,
            profile_signature::{PostQuantumSignatureMode, SigningKeyVersion},
        },
        entities::InstanceSettingsRegistration,
    },
    models::{AccountLifeCycle, FederationConfig},
    use_cases::federation::get_or_mint_instance_id,
};
use myc_http_tools::{
    federation::LinkSecretKey,
    models::{
        KeyDerivationPurpose, MlDsaPublicJwk, VersionedEd25519Signer,
        VersionedMlDsaSigner,
    },
};
use mycelium_base::utils::errors::{execution_err, MappedErrors};
use std::{sync::Arc, time::Duration};
use tokio::time::timeout;
use uuid::Uuid;

/// Upper bound for resolving every HMAC secret (env or Vault), as for the
/// profile signing keys
const RESOLUTION_BUDGET: Duration = Duration::from_secs(60);

/// The federation signers derived from one HMAC secret version
struct VersionSigners {
    classical: VersionedEd25519Signer,
    post_quantum: Option<VersionedMlDsaSigner>,
}

/// What boot preparation of federation produces when `[core.federation]` is
/// present
#[derive(Clone, Debug)]
pub(crate) struct PreparedFederation {
    pub(crate) config: FederationConfig,
    pub(crate) instance_id: Uuid,
    pub(crate) signing: FederationSigning,
}

/// Prepare federation once, at boot
///
/// Nothing happens without `[core.federation]`. With it, one Ed25519 key is
/// derived from every `hmacSecrets` entry under the federation label (D-8),
/// the key of `hmacPrimaryVersion` signs, and the instance id is minted or
/// read back (FED-01). With `postQuantumSignatures = "dual"` an ML-DSA-65
/// key is derived from each of the same secrets, published under the same
/// `kid` and used for the second signature; `off` leaves the keys and the
/// self-description as they were. Any failure refuses the boot (FED-02).
/// The private keys only ever exist in memory (FED-05).
///
#[tracing::instrument(name = "prepare_federation", skip_all)]
pub(crate) async fn prepare_federation(
    config: Option<&FederationConfig>,
    life_cycle: &AccountLifeCycle,
    instance_settings_registration_repo: &dyn InstanceSettingsRegistration,
) -> Result<Option<PreparedFederation>, MappedErrors> {
    let Some(config) = config else {
        return Ok(None);
    };

    let primary = life_cycle.hmac_primary_version();
    let secrets = timeout(RESOLUTION_BUDGET, life_cycle.hmac_signing_keys())
        .await
        .map_err(|_| invalid(primary, "resolution_timeout"))?
        .map_err(|_| invalid(primary, "resolution_failed"))?;

    let mode = life_cycle.post_quantum_signatures;
    let signing = derive_federation_signing(&secrets, primary, mode)?;
    let instance_id =
        get_or_mint_instance_id(Box::new(instance_settings_registration_repo))
            .await?;

    tracing::info!(
        event = "federation.startup",
        instance_id = %instance_id,
        primary_key_version = primary,
        key_versions = signing.public_keys.len(),
        post_quantum_signatures = mode.is_dual(),
    );

    Ok(Some(PreparedFederation {
        config: config.clone(),
        instance_id,
        signing,
    }))
}

/// Derive the federation signers and public keys from the resolved secrets
///
/// Version `0` is never a `kid`. Unlike the profile signature, a primary
/// without a key is an error, not a disabled state: a peer cannot be served
/// without a signing key.
///
pub(super) fn derive_federation_signing(
    secrets: &[(u32, Vec<u8>)],
    primary: u32,
    mode: PostQuantumSignatureMode,
) -> Result<FederationSigning, MappedErrors> {
    let mut signers = Vec::with_capacity(secrets.len());
    for (raw_version, secret) in secrets {
        signers.extend(derive_signers(*raw_version, secret, mode)?);
    }

    let public_keys = signers
        .iter()
        .map(|one| one.classical.public_jwk().clone())
        .collect();
    let post_quantum_keys = post_quantum_public_keys(&signers);
    let primary_signers = signers
        .into_iter()
        .find(|one| one.classical.version().value() == primary)
        .ok_or_else(|| invalid(primary, "primary_without_key"))?;

    Ok(FederationSigning {
        primary: Arc::new(primary_signers.classical),
        public_keys,
        post_quantum: primary_signers.post_quantum.map(|signer| {
            FederationPostQuantumSigning::new(signer, post_quantum_keys)
        }),
        link_secrets: derive_link_secret_key(secrets, primary)?,
    })
}

fn post_quantum_public_keys(signers: &[VersionSigners]) -> Vec<MlDsaPublicJwk> {
    signers
        .iter()
        .filter_map(|one| one.post_quantum.as_ref())
        .map(|signer| signer.public_jwk().clone())
        .collect()
}

/// The signers of one HMAC version; `None` for the reserved version `0`
///
/// In `dual` mode a version without a usable ML-DSA key is an error, never
/// a version that silently signs with Ed25519 alone.
///
fn derive_signers(
    raw_version: u32,
    secret: &[u8],
    mode: PostQuantumSignatureMode,
) -> Result<Option<VersionSigners>, MappedErrors> {
    let Ok(version) = SigningKeyVersion::try_from(raw_version) else {
        return Ok(None);
    };

    let purpose = KeyDerivationPurpose::Federation;
    let classical =
        VersionedEd25519Signer::derive_from_secret(version, secret, purpose)?;
    let post_quantum = mode
        .is_dual()
        .then(|| {
            VersionedMlDsaSigner::derive_from_secret(version, secret, purpose)
        })
        .transpose()?;

    Ok(Some(VersionSigners {
        classical,
        post_quantum,
    }))
}

/// The key link secrets are derived from: the primary version's secret
/// under its own label, so every replica derives the same link secrets
fn derive_link_secret_key(
    secrets: &[(u32, Vec<u8>)],
    primary: u32,
) -> Result<LinkSecretKey, MappedErrors> {
    secrets
        .iter()
        .find(|(version, _)| *version == primary)
        .and_then(|(_, secret)| LinkSecretKey::derive_from_secret(secret))
        .ok_or_else(|| invalid(primary, "link_secret_derivation"))
}

fn invalid(version: u32, step: &str) -> MappedErrors {
    execution_err(format!(
        "federation_signing_key_invalid: version {version}, step {step}"
    ))
    .with_code(NativeErrorCodes::MYC00041)
}

/// TEST ONLY: the signing keys of an instance holding one secret, version 1
#[cfg(test)]
pub(crate) fn federation_signing_for_tests(
    secret: &[u8],
    mode: PostQuantumSignatureMode,
) -> FederationSigning {
    derive_federation_signing(&[(1, secret.to_vec())], 1, mode)
        .expect("test federation keys derive")
}

#[cfg(test)]
mod tests {
    use super::*;
    use myc_http_tools::federation::{derive_link_secret, LinkSecretPurpose};

    const OFF: PostQuantumSignatureMode = PostQuantumSignatureMode::Off;
    const DUAL: PostQuantumSignatureMode = PostQuantumSignatureMode::Dual;

    fn secrets(versions: &[u32]) -> Vec<(u32, Vec<u8>)> {
        versions
            .iter()
            .map(|version| {
                (*version, format!("secret-v{version}").into_bytes())
            })
            .collect()
    }

    fn derive(versions: &[u32], primary: u32) -> FederationSigning {
        derive_federation_signing(&secrets(versions), primary, OFF).unwrap()
    }

    fn kids(signing: &FederationSigning) -> Vec<u32> {
        signing
            .public_keys
            .iter()
            .map(|key| key.version().value())
            .collect()
    }

    fn link_secret(signing: &FederationSigning) -> String {
        derive_link_secret(
            &signing.link_secrets,
            LinkSecretPurpose::Pkce,
            Uuid::from_u128(1),
        )
        .unwrap()
    }

    #[test]
    fn one_key_per_version_with_the_version_as_kid() {
        assert_eq!(kids(&derive(&[1, 2, 3], 2)), [1, 2, 3]);
    }

    #[test]
    fn the_primary_version_signs() {
        let signing = derive(&[1, 2], 2);

        assert_eq!(signing.primary.version().value(), 2);
        assert_eq!(signing.primary.public_jwk(), &signing.public_keys[1]);
    }

    #[test]
    fn version_zero_never_becomes_a_kid() {
        assert_eq!(kids(&derive(&[0, 1], 1)), [1]);
    }

    #[test]
    fn a_primary_without_a_key_refuses() {
        for mode in [OFF, DUAL] {
            assert!(derive_federation_signing(&secrets(&[0]), 0, mode).is_err());
            assert!(derive_federation_signing(&secrets(&[1]), 2, mode).is_err());
        }
    }

    #[test]
    fn the_federation_key_differs_from_the_profile_key() {
        let signing = derive(&[1], 1);
        let profile = VersionedEd25519Signer::derive_from_secret(
            SigningKeyVersion::try_from(1).unwrap(),
            b"secret-v1",
            KeyDerivationPurpose::ProfileSigning,
        )
        .unwrap();

        assert_ne!(signing.primary.public_jwk().x(), profile.public_jwk().x());
    }

    #[test]
    fn off_derives_no_post_quantum_key() {
        assert!(derive(&[1, 2], 2).post_quantum.is_none());
    }

    #[test]
    fn dual_keeps_the_ed25519_keys_and_adds_one_ml_dsa_key_per_version() {
        let off = derive(&[0, 1, 2, 3], 2);
        let dual = derive_federation_signing(&secrets(&[0, 1, 2, 3]), 2, DUAL)
            .unwrap();
        let post_quantum = dual.post_quantum.as_ref().unwrap();
        let versions: Vec<u32> = post_quantum
            .public_keys
            .iter()
            .map(|key| key.version().value())
            .collect();

        assert_eq!(dual.public_keys, off.public_keys);
        assert_eq!(dual.primary.public_jwk(), off.primary.public_jwk());
        assert_eq!(versions, [1, 2, 3]);
        assert_eq!(post_quantum.primary.version().value(), 2);
        assert_eq!(
            post_quantum.primary.public_jwk(),
            &post_quantum.public_keys[1]
        );
    }

    #[test]
    fn the_ml_dsa_federation_key_differs_from_the_profile_key() {
        let dual = derive_federation_signing(&secrets(&[1]), 1, DUAL).unwrap();
        let profile = VersionedMlDsaSigner::derive_from_secret(
            SigningKeyVersion::try_from(1).unwrap(),
            b"secret-v1",
            KeyDerivationPurpose::ProfileSigning,
        )
        .unwrap();

        assert_ne!(
            dual.post_quantum.unwrap().primary.public_jwk(),
            profile.public_jwk()
        );
    }

    #[test]
    fn replicas_agree_on_link_secrets_which_follow_the_primary_secret() {
        let replica = derive(&[1, 2], 2);

        assert_eq!(link_secret(&derive(&[1, 2], 2)), link_secret(&replica));
        assert_ne!(link_secret(&derive(&[1, 2], 1)), link_secret(&replica));
        assert_eq!(
            link_secret(
                &derive_federation_signing(&secrets(&[1, 2]), 2, DUAL).unwrap()
            ),
            link_secret(&replica)
        );
    }
}
