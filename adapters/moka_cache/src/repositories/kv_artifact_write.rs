use crate::config::MokaCacheProvider;

use async_trait::async_trait;
use moka::ops::compute::Op;
use myc_core::domain::entities::KVArtifactWrite;
use mycelium_base::{
    entities::CreateResponseKind,
    utils::errors::{creation_err, MappedErrors},
};
use shaku::Component;
use std::{sync::Arc, time::Duration};

#[derive(Component)]
#[shaku(interface = KVArtifactWrite)]
pub struct KVArtifactWriteRepository {
    #[shaku(inject)]
    pub(crate) provider: Arc<dyn MokaCacheProvider>,
}

#[async_trait]
impl KVArtifactWrite for KVArtifactWriteRepository {
    #[tracing::instrument(name = "set_encoded_artifact", skip_all)]
    async fn set_encoded_artifact(
        &self,
        key: String,
        value: String,
        ttl: u64,
    ) -> Result<CreateResponseKind<String>, MappedErrors> {
        self.provider
            .get_cache()
            .insert(key, (value.to_owned(), Duration::from_secs(ttl)))
            .await;

        Ok(CreateResponseKind::Created(value))
    }

    #[tracing::instrument(
        name = "set_encoded_artifact_with_generation",
        skip_all
    )]
    async fn set_encoded_artifact_with_generation(
        &self,
        key: String,
        value: String,
        ttl: u64,
        generation_key: String,
        generation_ttl: u64,
    ) -> Result<CreateResponseKind<String>, MappedErrors> {
        let cache = self.provider.get_cache();

        cache
            .insert(key, (value.to_owned(), Duration::from_secs(ttl)))
            .await;

        // ? Refresh only an existing generation: the write never creates it
        cache
            .entry(generation_key)
            .and_compute_with(|existing| {
                let op = match existing {
                    Some(entry) => Op::Put((
                        entry.into_value().0,
                        Duration::from_secs(generation_ttl),
                    )),
                    None => Op::Nop,
                };

                std::future::ready(op)
            })
            .await;

        Ok(CreateResponseKind::Created(value))
    }

    #[tracing::instrument(name = "bump_generations", skip_all)]
    async fn bump_generations(
        &self,
        generation_keys: Vec<String>,
        generation_ttl: u64,
    ) -> Result<(), MappedErrors> {
        let cache = self.provider.get_cache();
        let ttl = Duration::from_secs(generation_ttl);

        for generation_key in generation_keys {
            let mut unparsable = None;

            cache
                .entry(generation_key)
                .and_compute_with(|existing| {
                    let next = match existing {
                        None => Some(1),
                        Some(entry) => match entry.value().0.parse::<u64>() {
                            Ok(generation) => Some(generation + 1),
                            Err(err) => {
                                unparsable = Some(err);
                                None
                            }
                        },
                    };

                    std::future::ready(match next {
                        Some(next) => Op::Put((next.to_string(), ttl)),
                        None => Op::Nop,
                    })
                })
                .await;

            if let Some(err) = unparsable {
                return creation_err(format!(
                    "Failed to parse generation: {err}"
                ))
                .as_error();
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MokaCacheProviderImpl;
    use crate::repositories::KVArtifactReadRepository;
    use myc_core::domain::entities::KVArtifactRead;
    use mycelium_base::entities::FetchResponseKind;

    fn repos() -> (KVArtifactWriteRepository, KVArtifactReadRepository) {
        let provider: Arc<dyn MokaCacheProvider> =
            Arc::new(MokaCacheProviderImpl::new());

        (
            KVArtifactWriteRepository {
                provider: provider.clone(),
            },
            KVArtifactReadRepository { provider },
        )
    }

    #[tokio::test]
    async fn set_then_get_round_trips_through_moka() {
        let (write_repo, read_repo) = repos();

        write_repo
            .set_encoded_artifact(
                "artifact-key".to_string(),
                "artifact-value".to_string(),
                60,
            )
            .await
            .unwrap();

        let found = read_repo
            .get_encoded_artifact("artifact-key".to_string())
            .await
            .unwrap();

        assert!(
            matches!(found, FetchResponseKind::Found(v) if v == "artifact-value")
        );
    }

    #[tokio::test]
    async fn missing_key_returns_not_found() {
        let (_, read_repo) = repos();

        let found = read_repo
            .get_encoded_artifact("missing-key".to_string())
            .await
            .unwrap();

        assert!(matches!(found, FetchResponseKind::NotFound(_)));
    }

    #[tokio::test]
    async fn entry_expires_after_its_own_ttl() {
        let (write_repo, read_repo) = repos();

        write_repo
            .set_encoded_artifact(
                "short-lived".to_string(),
                "value".to_string(),
                1,
            )
            .await
            .unwrap();

        tokio::time::sleep(Duration::from_millis(1_200)).await;

        let found = read_repo
            .get_encoded_artifact("short-lived".to_string())
            .await
            .unwrap();

        assert!(matches!(found, FetchResponseKind::NotFound(_)));
    }

    async fn generation_of(
        read_repo: &KVArtifactReadRepository,
        entry: &str,
    ) -> (Option<String>, u64) {
        read_repo
            .get_encoded_artifact_with_generation(
                entry.to_string(),
                "gen".to_string(),
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn entry_and_generation_round_trip_through_moka() {
        let (write_repo, read_repo) = repos();

        write_repo
            .set_encoded_artifact_with_generation(
                "entry".to_string(),
                "0.payload".to_string(),
                60,
                "gen".to_string(),
                600,
            )
            .await
            .unwrap();

        assert_eq!(
            generation_of(&read_repo, "entry").await,
            (Some("0.payload".to_string()), 0)
        );
    }

    #[tokio::test]
    async fn a_missing_generation_reads_as_zero() {
        let (_, read_repo) = repos();

        assert_eq!(generation_of(&read_repo, "entry").await, (None, 0));
    }

    #[tokio::test]
    async fn a_bump_creates_the_generation_at_one_then_increments_it() {
        let (write_repo, read_repo) = repos();

        for expected in [1, 2] {
            write_repo
                .bump_generations(vec!["gen".to_string()], 600)
                .await
                .unwrap();

            assert_eq!(
                generation_of(&read_repo, "entry").await,
                (None, expected)
            );
        }
    }

    #[tokio::test]
    async fn a_write_never_creates_a_generation() {
        let (write_repo, read_repo) = repos();

        write_repo
            .set_encoded_artifact_with_generation(
                "entry".to_string(),
                "0.payload".to_string(),
                60,
                "gen".to_string(),
                600,
            )
            .await
            .unwrap();

        let generation = read_repo
            .get_encoded_artifact("gen".to_string())
            .await
            .unwrap();

        assert!(matches!(generation, FetchResponseKind::NotFound(_)));
    }

    #[tokio::test]
    async fn a_write_refreshes_an_existing_generation() {
        let (write_repo, read_repo) = repos();

        write_repo
            .bump_generations(vec!["gen".to_string()], 1)
            .await
            .unwrap();

        write_repo
            .set_encoded_artifact_with_generation(
                "entry".to_string(),
                "1.payload".to_string(),
                60,
                "gen".to_string(),
                3,
            )
            .await
            .unwrap();

        tokio::time::sleep(Duration::from_millis(1_500)).await;

        assert_eq!(
            generation_of(&read_repo, "entry").await,
            (Some("1.payload".to_string()), 1)
        );
    }

    #[tokio::test]
    async fn a_generation_that_is_not_a_number_is_an_error() {
        let (write_repo, read_repo) = repos();

        write_repo
            .set_encoded_artifact("gen".to_string(), "nan".to_string(), 60)
            .await
            .unwrap();

        let read = read_repo
            .get_encoded_artifact_with_generation(
                "entry".to_string(),
                "gen".to_string(),
            )
            .await;

        assert!(read.is_err());
        assert!(write_repo
            .bump_generations(vec!["gen".to_string()], 60)
            .await
            .is_err());
    }
}
