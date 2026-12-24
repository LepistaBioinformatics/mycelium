use mycelium_base::{
    entities::FetchManyResponseKind,
    utils::errors::{fetching_err, MappedErrors},
};
use serde::Serialize;

/// The records of a listing that must not be paginated; `what` names the
/// listing in the error
pub(super) fn unpaginated_records<T: Serialize>(
    response: FetchManyResponseKind<T>,
    what: &str,
) -> Result<Vec<T>, MappedErrors> {
    match response {
        FetchManyResponseKind::NotFound => Ok(Vec::new()),
        FetchManyResponseKind::Found(records) => Ok(records),
        FetchManyResponseKind::FoundPaginated { .. } => fetching_err(format!(
            "Paginated {what} not supported when fetch profile from email"
        ))
        .as_error(),
    }
}
