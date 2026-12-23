use myc_core::domain::dtos::rate_limit::policy_clamp_notice::PolicyClampNotice;

/// One boot warning per declared policy that `api.rateLimit.max` lowered.
pub(crate) fn warn_policy_clamps(notices: &[PolicyClampNotice]) {
    for notice in notices {
        tracing::warn!(
            scope = notice.scope.label(),
            service = notice.service.as_deref().unwrap_or("-"),
            route = notice.route_path.as_deref().unwrap_or("-"),
            "rate limit policy lowered by api.rateLimit.max"
        );
    }
}
