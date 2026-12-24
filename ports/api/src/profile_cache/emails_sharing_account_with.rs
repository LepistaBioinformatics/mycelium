use myc_core::domain::entities::ProfileSubjectsFetching;

/// The emails plus every other address of their accounts (MAIL-08)
///
/// A lookup failure is logged and keeps the given emails: the eviction still
/// reaches them, and `profileTtl` bounds the others (PCE-07).
#[tracing::instrument(name = "emails_sharing_account_with", skip_all)]
pub(crate) async fn emails_sharing_account_with(
    profile_subjects: &dyn ProfileSubjectsFetching,
    emails: &[String],
) -> Vec<String> {
    profile_subjects
        .emails_sharing_account_with(emails)
        .await
        .unwrap_or_else(|err| {
            tracing::error!(
                stage = "identity.profile.cache",
                outcome = "error",
                "Unable to read the addresses sharing an account: {err}"
            );

            emails.to_vec()
        })
}
