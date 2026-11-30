use crate::{
    domain::{
        dtos::{
            email::Email,
            login_tracking::{LoginActivityEntry, LoginEvent},
        },
        entities::{LoginEventFetching, UserFetching},
    },
    use_cases::role_scoped::beginner::user::fetch_registered_user,
};

use mycelium_base::{
    entities::FetchManyResponseKind,
    utils::errors::{use_case_err, MappedErrors},
};

/// Page size when none is given
pub const LOGIN_ACTIVITY_DEFAULT_PAGE_SIZE: i32 = 10;

/// Largest page size accepted; bigger requests are capped
pub const LOGIN_ACTIVITY_MAX_PAGE_SIZE: i32 = 100;

/// The caller's own login events, newest first
///
/// The user is the owner of the authenticated `email`; there is no way to
/// ask for another user's events. `page` starts at 1.
#[tracing::instrument(name = "list_own_login_events", skip_all)]
pub async fn list_own_login_events(
    email: Email,
    page: Option<i32>,
    page_size: Option<i32>,
    user_fetching_repo: Box<&dyn UserFetching>,
    login_event_fetching_repo: Box<&dyn LoginEventFetching>,
) -> Result<FetchManyResponseKind<LoginActivityEntry>, MappedErrors> {
    let user = fetch_registered_user(&email, user_fetching_repo).await?;

    let user_id = user.id.ok_or_else(|| {
        use_case_err(format!("User has no id: {}", user.email.email()))
    })?;

    let size = page_size
        .unwrap_or(LOGIN_ACTIVITY_DEFAULT_PAGE_SIZE)
        .clamp(1, LOGIN_ACTIVITY_MAX_PAGE_SIZE);

    let skip = (page.unwrap_or(1).max(1) - 1).saturating_mul(size);

    let events = login_event_fetching_repo
        .list_by_user(user_id, size, skip)
        .await?;

    Ok(to_activity_entries(events))
}

fn to_activity_entries(
    events: FetchManyResponseKind<LoginEvent>,
) -> FetchManyResponseKind<LoginActivityEntry> {
    match events {
        FetchManyResponseKind::Found(records) => FetchManyResponseKind::Found(
            records.into_iter().map(LoginActivityEntry::from).collect(),
        ),
        FetchManyResponseKind::FoundPaginated {
            count,
            skip,
            size,
            records,
        } => FetchManyResponseKind::FoundPaginated {
            count,
            skip,
            size,
            records: records
                .into_iter()
                .map(LoginActivityEntry::from)
                .collect(),
        },
        FetchManyResponseKind::NotFound => FetchManyResponseKind::NotFound,
    }
}

// * ---------------------------------------------------------------------------
// * TESTS
// * ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        dtos::{
            login_tracking::{
                BrowserFamily, DeviceFingerprint, LoginChannel, OsFamily,
            },
            native_error_codes::NativeErrorCodes,
            user::User,
        },
        entities::{MockLoginEventFetching, MockUserFetching},
    };

    use chrono::{DateTime, Local, Utc};
    use mycelium_base::{dtos::Parent, entities::FetchResponseKind};
    use uuid::Uuid;

    const CALLER_ID: Uuid = Uuid::from_u128(11);

    fn email() -> Email {
        Email::from_string("user-01@example.com".to_string()).unwrap()
    }

    fn caller() -> User {
        User::new(
            Some(CALLER_ID),
            "user-01".to_string(),
            email(),
            None,
            None,
            true,
            Local::now(),
            None,
            Some(Parent::Id(Uuid::new_v4())),
            None,
        )
    }

    fn event(user_id: Uuid, seconds: i64) -> LoginEvent {
        LoginEvent {
            id: Uuid::new_v4(),
            user_id,
            device_id_digest: None,
            fingerprint: DeviceFingerprint {
                browser_family: BrowserFamily::Chrome,
                os_family: OsFamily::Windows,
            },
            ip: None,
            user_agent: None,
            channel: LoginChannel::HostedLogin,
            location: None,
            is_new_device: false,
            alert_sent: false,
            created_at: DateTime::<Utc>::from_timestamp(seconds, 0).unwrap(),
        }
    }

    fn user_repo() -> MockUserFetching {
        let mut repo = MockUserFetching::new();
        repo.expect_get_not_redacted_user_by_email()
            .withf(|asked| asked == &email())
            .returning(|_| Ok(FetchResponseKind::Found(caller())));
        repo
    }

    /// Answers only for the caller and records the page asked for
    fn event_repo(
        expected_size: i32,
        expected_skip: i32,
    ) -> MockLoginEventFetching {
        let mut repo = MockLoginEventFetching::new();
        repo.expect_list_by_user()
            .withf(move |user_id, size, skip| {
                *user_id == CALLER_ID
                    && *size == expected_size
                    && *skip == expected_skip
            })
            .times(1)
            .returning(|user_id, size, skip| {
                Ok(FetchManyResponseKind::FoundPaginated {
                    count: 2,
                    skip: Some(i64::from(skip)),
                    size: Some(i64::from(size)),
                    records: vec![event(user_id, 200), event(user_id, 100)],
                })
            });
        repo
    }

    #[tokio::test]
    async fn lists_only_the_callers_events_newest_first(
    ) -> Result<(), MappedErrors> {
        let result = list_own_login_events(
            email(),
            None,
            None,
            Box::new(&user_repo()),
            Box::new(&event_repo(LOGIN_ACTIVITY_DEFAULT_PAGE_SIZE, 0)),
        )
        .await?;

        let FetchManyResponseKind::FoundPaginated { records, count, .. } =
            result
        else {
            panic!("expected a paginated result");
        };

        assert_eq!(count, 2);
        assert_eq!(records.len(), 2);
        assert!(records[0].created_at > records[1].created_at);

        Ok(())
    }

    #[tokio::test]
    async fn translates_the_page_into_a_skip() -> Result<(), MappedErrors> {
        list_own_login_events(
            email(),
            Some(3),
            Some(20),
            Box::new(&user_repo()),
            Box::new(&event_repo(20, 40)),
        )
        .await?;

        Ok(())
    }

    #[tokio::test]
    async fn bounds_the_page_and_the_page_size() -> Result<(), MappedErrors> {
        list_own_login_events(
            email(),
            Some(0),
            Some(10_000),
            Box::new(&user_repo()),
            Box::new(&event_repo(LOGIN_ACTIVITY_MAX_PAGE_SIZE, 0)),
        )
        .await?;

        list_own_login_events(
            email(),
            Some(-4),
            Some(0),
            Box::new(&user_repo()),
            Box::new(&event_repo(1, 0)),
        )
        .await?;

        Ok(())
    }

    #[tokio::test]
    async fn an_unknown_caller_is_refused() {
        let mut users = MockUserFetching::new();
        users
            .expect_get_not_redacted_user_by_email()
            .returning(|_| Ok(FetchResponseKind::NotFound(None)));
        let events = MockLoginEventFetching::new();

        let err = list_own_login_events(
            email(),
            None,
            None,
            Box::new(&users),
            Box::new(&events),
        )
        .await
        .unwrap_err();

        assert!(err.is_in(vec![NativeErrorCodes::MYC00009.as_str()]));
    }
}
