use super::{
    build_totp_generator, decrypt_totp_secret, fetch_system_totp_encryption,
};
use crate::{
    domain::{dtos::user::User, entities::EncryptionKeyFetching},
    models::AccountLifeCycle,
};

use chrono::Utc;
use mycelium_base::utils::errors::{use_case_err, MappedErrors};
use subtle::ConstantTimeEq;
use totp_rs::TOTP;

/// Check a TOTP code against the user's secret.
///
/// Returns the time step the code belongs to, or `None` when it does not
/// match. A code of a step at or before the user's last accepted step is
/// refused like a wrong code (replay protection); callers persist the
/// returned step. Two parallel requests with the same code can both pass
/// before either persists its step.
///
/// The user must be loaded without redaction. A secret that cannot be
/// decrypted is an error, never a match.
#[tracing::instrument(name = "verify_totp_code", skip_all)]
pub async fn verify_totp_code(
    user: &User,
    code: &str,
    life_cycle_settings: &AccountLifeCycle,
    encryption_key_fetching_repo: Box<&dyn EncryptionKeyFetching>,
) -> Result<Option<u64>, MappedErrors> {
    let encryption = fetch_system_totp_encryption(
        life_cycle_settings,
        encryption_key_fetching_repo,
    )
    .await?;
    let secret =
        decrypt_totp_secret(user, &encryption, life_cycle_settings).await?;
    let generator = build_totp_generator(&secret, &user.email)?;

    Ok(matching_step(
        &generator,
        code,
        unix_now()?,
        user.mfa().totp.last_verified_step(),
    ))
}

fn unix_now() -> Result<u64, MappedErrors> {
    u64::try_from(Utc::now().timestamp())
        .map_err(|err| use_case_err(format!("Invalid system time: {err}")))
}

/// Highest step of the skew window around `now` whose code is `code`,
/// newer than `last_step`.
pub(crate) fn matching_step(
    generator: &TOTP,
    code: &str,
    now: u64,
    last_step: Option<u64>,
) -> Option<u64> {
    let current = now / generator.step;
    let skew = u64::from(generator.skew);

    (current.saturating_sub(skew)..=current + skew)
        .rev()
        .filter(|step| last_step.is_none_or(|last| *step > last))
        .find(|step| {
            generator
                .generate(step * generator.step)
                .as_bytes()
                .ct_eq(code.as_bytes())
                .into()
        })
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        domain::{
            dtos::{
                email::Email,
                totp_secret_digest::TotpSecretDigest,
                user::{MultiFactorAuthentication, Totp},
            },
            entities::{MockEncryptionKeyFetching, MockUserUpdating},
            utils::{build_aad, AAD_FIELD_TOTP_SECRET},
        },
        models::{HmacSecretEntry, HmacSecretSet},
        use_cases::shared::totp::provision_pending_totp,
    };

    use chrono::Local;
    use myc_config::secret_resolver::SecretResolver;
    use mycelium_base::entities::UpdatingResponseKind;
    use std::sync::{Arc, Mutex};
    use uuid::Uuid;

    const DEK: [u8; 32] = [7; 32];
    const OTHER_DEK: [u8; 32] = [9; 32];

    fn life_cycle() -> AccountLifeCycle {
        AccountLifeCycle {
            domain_name: SecretResolver::Value("example.com".to_string()),
            domain_url: None,
            locale: None,
            token_expiration: SecretResolver::Value(3600),
            noreply_name: None,
            noreply_email: SecretResolver::Value(
                "noreply@example.com".to_string(),
            ),
            support_name: None,
            support_email: SecretResolver::Value(
                "support@example.com".to_string(),
            ),
            token_secret: SecretResolver::Value(Uuid::new_v4().to_string()),
            hmac_primary_version: 1,
            hmac_secrets: HmacSecretSet::new(vec![HmacSecretEntry {
                version: 1,
                secret: SecretResolver::Value("test-hmac".to_string()),
            }]),
            staff_bootstrap_secret: None,
            post_quantum_signatures: Default::default(),
        }
    }

    fn user() -> User {
        User::new(
            Some(Uuid::new_v4()),
            "user-01".to_string(),
            Email::from_string("user-01@example.com".to_string()).unwrap(),
            None,
            None,
            true,
            Local::now(),
            None,
            None,
            None,
        )
    }

    /// The system DEK is always requested (`tenant_id = None`).
    fn system_dek_repo(dek: [u8; 32]) -> MockEncryptionKeyFetching {
        let mut repo = MockEncryptionKeyFetching::new();
        repo.expect_get_or_provision_dek()
            .withf(|tenant_id, _| tenant_id.is_none())
            .returning(move |_, _| Ok(dek));
        repo
    }

    fn capturing_user_repo(
        stored: Arc<Mutex<Option<MultiFactorAuthentication>>>,
    ) -> MockUserUpdating {
        let mut repo = MockUserUpdating::new();
        repo.expect_update_mfa().times(1).returning(move |_, mfa| {
            *stored.lock().unwrap() = Some(mfa);
            Ok(UpdatingResponseKind::Updated(true))
        });
        repo
    }

    async fn plaintext_secret(
        user: &User,
        config: &AccountLifeCycle,
    ) -> String {
        let aad = build_aad(None, AAD_FIELD_TOTP_SECRET);
        match user
            .mfa()
            .totp
            .decrypt_me(&DEK, config, &aad)
            .await
            .unwrap()
        {
            Totp::Enabled {
                secret: Some(secret),
                ..
            } => secret,
            other => panic!("unexpected totp: {other:?}"),
        }
    }

    fn code_outside_window(secret: &str, email: &Email) -> String {
        let generator = build_totp_generator(secret, email).unwrap();
        let now = generator.generate_current().unwrap();
        let step = chrono::Utc::now().timestamp() as u64;
        let window =
            [step - 30, step, step + 30].map(|t| generator.generate(t));

        ["000000", "111111", "222222", "333333"]
            .into_iter()
            .map(str::to_string)
            .find(|candidate| *candidate != now && !window.contains(candidate))
            .unwrap()
    }

    async fn provisioned_user(config: &AccountLifeCycle) -> (User, String) {
        let stored = Arc::new(Mutex::new(None));
        let mut user = user();

        let pending = provision_pending_totp(
            &user,
            false,
            config,
            Box::new(&capturing_user_repo(stored.clone())),
            Box::new(&system_dek_repo(DEK)),
        )
        .await
        .unwrap();

        user.with_mfa(stored.lock().unwrap().clone().unwrap());
        let secret = plaintext_secret(&user, config).await;
        assert_eq!(pending.secret_digest, TotpSecretDigest::of_secret(&secret));
        assert!(pending.otpauth_url.contains(&secret));

        (user, secret)
    }

    #[tokio::test]
    async fn verify_totp_code_accepts_code_of_provisioned_secret(
    ) -> Result<(), MappedErrors> {
        let config = life_cycle();
        let (user, secret) = provisioned_user(&config).await;
        let code = build_totp_generator(&secret, &user.email)?
            .generate_current()
            .unwrap();

        let verified = verify_totp_code(
            &user,
            &code,
            &config,
            Box::new(&system_dek_repo(DEK)),
        )
        .await?;

        assert!(verified.is_some());
        assert!(matches!(
            user.mfa().totp,
            Totp::Enabled {
                verified: false,
                ..
            }
        ));
        Ok(())
    }

    #[tokio::test]
    async fn verify_totp_code_rejects_wrong_code() -> Result<(), MappedErrors> {
        let config = life_cycle();
        let (user, secret) = provisioned_user(&config).await;
        let wrong_code = code_outside_window(&secret, &user.email);

        let verified = verify_totp_code(
            &user,
            &wrong_code,
            &config,
            Box::new(&system_dek_repo(DEK)),
        )
        .await?;

        assert_eq!(verified, None);
        Ok(())
    }

    #[tokio::test]
    async fn verify_totp_code_undecryptable_secret_is_err() {
        let config = life_cycle();
        let (user, secret) = provisioned_user(&config).await;
        let code = build_totp_generator(&secret, &user.email)
            .unwrap()
            .generate_current()
            .unwrap();

        let result = verify_totp_code(
            &user,
            &code,
            &config,
            Box::new(&system_dek_repo(OTHER_DEK)),
        )
        .await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn verify_totp_code_without_totp_is_err() {
        let result = verify_totp_code(
            &user(),
            "123456",
            &life_cycle(),
            Box::new(&system_dek_repo(DEK)),
        )
        .await;

        assert!(result.unwrap_err().has_str_code("MYC00022"));
    }

    #[tokio::test]
    async fn provision_pending_totp_refuses_verified_totp() {
        let mut verified_user = user();
        verified_user.with_mfa(MultiFactorAuthentication {
            totp: Totp::Enabled {
                verified: true,
                issuer: "Mycelium".to_string(),
                secret: Some("encrypted".to_string()),
                last_verified_step: None,
            },
        });
        let mut user_repo = MockUserUpdating::new();
        user_repo.expect_update_mfa().times(0);

        let result = provision_pending_totp(
            &verified_user,
            false,
            &life_cycle(),
            Box::new(&user_repo),
            Box::new(&system_dek_repo(DEK)),
        )
        .await;

        assert!(result.unwrap_err().has_str_code("MYC00021"));
    }

    // ? -----------------------------------------------------------------------
    // ? Replay protection
    // ? -----------------------------------------------------------------------

    const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
    const NOW: u64 = 1_800_000_015;

    fn generator() -> TOTP {
        build_totp_generator(
            SECRET,
            &Email::from_string("user-01@example.com".to_string()).unwrap(),
        )
        .unwrap()
    }

    fn code_of_step(step: u64) -> String {
        generator().generate(step * 30)
    }

    #[test]
    fn matching_step_returns_step_of_code_in_window() {
        let current = NOW / 30;

        for step in [current - 1, current, current + 1] {
            assert_eq!(
                matching_step(&generator(), &code_of_step(step), NOW, None),
                Some(step)
            );
        }
    }

    #[test]
    fn matching_step_refuses_code_outside_window() {
        let current = NOW / 30;

        assert_eq!(
            matching_step(&generator(), &code_of_step(current - 2), NOW, None),
            None
        );
    }

    #[test]
    fn matching_step_refuses_same_code_twice() {
        let code = code_of_step(NOW / 30);

        let first = matching_step(&generator(), &code, NOW, None);
        let second = matching_step(&generator(), &code, NOW, first);

        assert_eq!(first, Some(NOW / 30));
        assert_eq!(second, None);
    }

    #[test]
    fn matching_step_refuses_older_step() {
        let current = NOW / 30;

        assert_eq!(
            matching_step(
                &generator(),
                &code_of_step(current - 1),
                NOW,
                Some(current)
            ),
            None
        );
    }

    #[test]
    fn matching_step_accepts_newer_step() {
        let current = NOW / 30;

        assert_eq!(
            matching_step(
                &generator(),
                &code_of_step(current + 1),
                NOW,
                Some(current)
            ),
            Some(current + 1)
        );
    }

    #[tokio::test]
    async fn verify_totp_code_refuses_code_of_last_verified_step(
    ) -> Result<(), MappedErrors> {
        let config = life_cycle();
        let (mut user, secret) = provisioned_user(&config).await;
        let generator = build_totp_generator(&secret, &user.email)?;
        let code = generator.generate_current().unwrap();

        let step = verify_totp_code(
            &user,
            &code,
            &config,
            Box::new(&system_dek_repo(DEK)),
        )
        .await?
        .unwrap();

        let Totp::Enabled {
            verified,
            issuer,
            secret,
            ..
        } = user.mfa().totp
        else {
            panic!("expected enabled totp");
        };
        user.with_mfa(MultiFactorAuthentication {
            totp: Totp::Enabled {
                verified,
                issuer,
                secret,
                last_verified_step: Some(step),
            },
        });

        let replayed = verify_totp_code(
            &user,
            &code,
            &config,
            Box::new(&system_dek_repo(DEK)),
        )
        .await?;

        assert_eq!(replayed, None);
        Ok(())
    }
}
