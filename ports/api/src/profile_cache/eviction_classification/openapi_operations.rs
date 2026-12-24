use super::*;

/// Operation ids of the OpenAPI document. `list_guest_roles` names two
/// operations (guest manager and subscriptions manager); both are reads.
pub(super) const OPENAPI_OPERATIONS: &[(&str, Eviction)] = &[
    //
    // Index, audit and service
    //
    ("check_service_health", READ_ONLY),
    ("get_server_datetime", READ_ONLY),
    ("list_public_error_codes", READ_ONLY),
    ("fetch_resource_audit_trail", READ_ONLY),
    ("list_discoverable_services", READ_ONLY),
    ("send_service_email", SENDS_EMAIL),
    //
    // Staff and instance bootstrap
    //
    ("upgrade_account_privileges", EVICTS),
    ("downgrade_account_privileges", EVICTS),
    ("reset_user_totp", TOTP),
    ("staff_bootstrap_request_code", SENDS_EMAIL),
    ("staff_bootstrap_complete", EVICTS),
    //
    // Managers
    //
    ("create_system_level_account", NEW_RECORD),
    ("create_system_level_guest_roles", NEW_RECORD),
    ("create_tenant", EVICTS),
    ("list_tenants", READ_ONLY),
    ("delete_tenant", EVICTS),
    ("register_tenant_owner", EVICTS),
    ("exclude_tenant_owner", EVICTS),
    //
    // Account manager
    //
    ("guest_to_children_account", EVICTS),
    ("list_guest_roles_as_account_manager", READ_ONLY),
    ("fetch_guest_role_details_as_account_manager", READ_ONLY),
    //
    // Beginners
    //
    ("create_default_account", NO_PROFILE_YET),
    ("get_my_account_details", READ_ONLY),
    ("update_own_account_name", EVICTS),
    ("delete_my_account", EVICTS),
    ("request_account_email_addition", SENDS_EMAIL),
    ("confirm_account_email_addition", EVICTS),
    ("list_account_emails", READ_ONLY),
    ("remove_account_email", EVICTS),
    ("make_account_email_principal", EVICTS),
    ("list_own_login_events", READ_ONLY),
    ("create_account_meta", ACCOUNT_META),
    ("update_account_meta", ACCOUNT_META),
    ("delete_account_meta", ACCOUNT_META),
    ("fetch_my_mycelium_profile", READ_ONLY),
    ("fetch_tenant_public_info", READ_ONLY),
    ("create_connection_string", TOKENS),
    ("create_notification_connection_string", TOKENS),
    ("list_my_connection_strings", READ_ONLY),
    ("check_email_registration_status", READ_ONLY),
    ("create_default_user", NO_PROFILE_YET),
    ("totp_start_activation", TOTP),
    ("totp_finish_activation", TOTP),
    ("totp_disable", TOTP),
    //
    // Gateway manager
    //
    ("list_routes_by_service", READ_ONLY),
    ("list_services", READ_ONLY),
    ("list_operations", READ_ONLY),
    //
    // Guest manager
    //
    ("create_guest_role", NEW_RECORD),
    ("list_guest_roles", READ_ONLY),
    ("delete_guest_role", EVICTS),
    ("update_guest_role_name_and_description", ROLE_RENAME),
    ("update_guest_role_permissions", EVICTS),
    ("set_role_child", ROLE_CHILDREN),
    ("remove_role_child", ROLE_CHILDREN),
    //
    // Subscriptions manager
    //
    ("create_subscription_account", NEW_RECORD),
    ("create_role_associated_account", NEW_RECORD),
    ("list_accounts_by_type", READ_ONLY),
    ("get_account_details", READ_ONLY),
    ("update_account_name_and_flags", EVICTS),
    (
        "propagate_existing_subscription_account",
        WEBHOOK_SIDE_EFFECT,
    ),
    ("list_licensed_accounts_of_email", READ_ONLY),
    ("guest_user", EVICTS),
    ("update_flags_from_subscription_account", EVICTS),
    ("uninvite_guest", EVICTS),
    ("list_guest_on_subscription_account", READ_ONLY),
    ("fetch_guest_role_details", READ_ONLY),
    ("register_account_tag", TAGS),
    ("update_account_tag", TAGS),
    ("delete_account_tag", TAGS),
    //
    // System manager
    //
    ("register_error_code", ERROR_CODES),
    ("list_error_codes", READ_ONLY),
    ("get_error_code", READ_ONLY),
    ("update_error_code_message_and_details", ERROR_CODES),
    ("delete_error_code", ERROR_CODES),
    ("create_webhook", WEBHOOKS),
    ("list_webhooks", READ_ONLY),
    ("list_webhook_executions", READ_ONLY),
    ("summarize_webhook_executions", READ_ONLY),
    ("update_webhook", WEBHOOKS),
    ("delete_webhook", WEBHOOKS),
    //
    // Tenant manager
    //
    ("create_subscription_manager_account", NEW_RECORD),
    ("delete_subscription_account", EVICTS),
    ("guest_user_to_subscription_manager_account", EVICTS),
    ("revoke_user_guest_to_subscription_manager_account", EVICTS),
    ("register_tenant_tag", TAGS),
    ("update_tenant_tag", TAGS),
    ("delete_tenant_tag", TAGS),
    ("get_tenant_details", READ_ONLY),
    //
    // Tenant owner
    //
    ("create_management_account", NEW_RECORD),
    ("delete_tenant_manager_account", EVICTS),
    ("register_tenant_meta", TENANT_META),
    ("delete_tenant_meta", TENANT_META),
    ("guest_tenant_owner", EVICTS),
    ("revoke_tenant_owner", EVICTS),
    ("update_tenant_name_and_description", EVICTS),
    ("update_tenant_archiving_status", TENANT_STATUS),
    ("update_tenant_trashing_status", TENANT_STATUS),
    ("update_tenant_verifying_status", TENANT_STATUS),
    //
    // Users manager
    //
    ("approve_account", EVICTS),
    ("disapprove_account", EVICTS),
    ("activate_account", EVICTS),
    ("deactivate_account", EVICTS),
    ("archive_account", EVICTS),
    ("unarchive_account", EVICTS),
];
