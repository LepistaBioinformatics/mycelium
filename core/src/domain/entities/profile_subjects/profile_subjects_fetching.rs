use async_trait::async_trait;
use mycelium_base::utils::errors::MappedErrors;
use shaku::Interface;
use uuid::Uuid;

/// Emails whose resolved profile, and the grants asserted to federated peers,
/// a local change affects (FED-22, PCE-09)
#[async_trait]
pub trait ProfileSubjectsFetching: Interface + Send + Sync {
    /// The account's own users and its guests
    async fn emails_of_account(
        &self,
        account_id: Uuid,
    ) -> Result<Vec<String>, MappedErrors>;

    /// Guests holding the role
    async fn emails_of_guest_role(
        &self,
        guest_role_id: Uuid,
    ) -> Result<Vec<String>, MappedErrors>;

    /// Users owning the tenant
    async fn emails_of_tenant_owners(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<String>, MappedErrors>;

    /// The user's email, if the user exists
    async fn email_of_user(
        &self,
        user_id: Uuid,
    ) -> Result<Option<String>, MappedErrors>;

    /// The guest user's email, if the guest user exists
    async fn email_of_guest_user(
        &self,
        guest_user_id: Uuid,
    ) -> Result<Option<String>, MappedErrors>;

    /// The given emails plus every user email on the accounts they belong
    /// to, sorted and deduplicated
    ///
    /// A profile carries the access of every address of its account
    /// (PROF-03, PROF-04), so a change to one address affects them all.
    async fn emails_sharing_account_with(
        &self,
        emails: &[String],
    ) -> Result<Vec<String>, MappedErrors>;
}
