use crate::{
    rest::{
        self,
        audit::resource_audit_trail_endpoints as audit_resource_audit_trail_endpoints,
        hosted_login::configure as configure_hosted_login_endpoints,
        instance as instance_endpoints,
        manager::{
            account_endpoints as manager_account_endpoints,
            guest_role_endpoints as manager_guest_role_endpoints,
            tenant_endpoints as manager_tenant_endpoints,
        },
        role_scoped::configure as configure_standard_endpoints,
        shared::insert_role_header,
        staff::account_endpoints as staff_account_endpoints,
        staff::user_endpoints as staff_user_endpoints,
    },
    rpc,
    settings::ADMIN_API_SCOPE,
};

use actix_web::{dev::Service, web};

// ? ---------------------------------------------------------------------------
// ? CREATE THE ADMIN SCOPE
//
// Here you can find endpoints for the mycelium management (admin
// scope). There include super users endpoints endpoints and role scoped
// endpoints.
//
// ? ---------------------------------------------------------------------------

/// Mount the admin scope (`ADMIN_API_SCOPE`): super users, instance, hosted
/// login, JSON-RPC, audit, notifications and the role scoped endpoints
pub(super) fn configure_admin_scope(config: &mut web::ServiceConfig) {
    let admin_scope = web::scope(ADMIN_API_SCOPE)
        //
        // Super Users
        //
        // Super user endpoints allow to perform manage the staff and
        // manager users actions, including determine new staffs and
        // managers.
        //
        .service(
            web::scope(rest::shared::UrlScope::Staffs.str())
                //
                // Inject a header to be collected by the
                // MyceliumProfileData extractor.
                //
                // An empty role header was injected to allow only the
                // super users with Staff status to access the staff
                // endpoints.
                //
                .wrap_fn(|req, srv| {
                    let req = insert_role_header(req, vec![]);

                    srv.call(req)
                })
                //
                // Configure endpoints
                //
                .configure(staff_account_endpoints::configure)
                .configure(staff_user_endpoints::configure),
        )
        //
        // Manager Users
        //
        .service(
            web::scope(rest::shared::UrlScope::Managers.str())
                //
                // Inject a header to be collected by the
                // MyceliumProfileData extractor.
                //
                // An empty role header was injected to allow only the
                // super users with Managers status to access the
                // managers endpoints.
                //
                .wrap_fn(|req, srv| {
                    let req = insert_role_header(req, vec![]);

                    srv.call(req)
                })
                //
                // Configure endpoints
                //
                .configure(manager_tenant_endpoints::configure)
                .configure(manager_guest_role_endpoints::configure)
                .configure(manager_account_endpoints::configure),
        )
        //
        // Instance (public, unauthenticated staff bootstrap flow --
        // feature staff-bootstrap. No `wrap_fn`/role header: these
        // routes must work before any Staff account exists.)
        //
        .service(
            web::scope("instance").configure(instance_endpoints::configure),
        )
        //
        // Hosted email login (public -- the gateway pages collect the
        // email and code, then hand the client an authorization code).
        //
        .service(
            web::scope("hosted-login")
                .configure(configure_hosted_login_endpoints),
        )
        //
        // JSON-RPC (single + batch at _adm/rpc)
        //
        .service(
            web::scope("rpc")
                .wrap_fn(|req, srv| {
                    let req = insert_role_header(req, vec![]);

                    srv.call(req)
                })
                .configure(rpc::configure),
        )
        //
        // Resource audit trail (shared, not role scoped -- staff,
        // tenant owners/managers, and personal-account owners all call
        // this same route; permission branching happens inside
        // `fetch_resource_audit_trail`. No `wrap_fn`/role header, same
        // as `tenant-owner` and `rpc` above.)
        //
        .service(
            web::scope("audit")
                .configure(audit_resource_audit_trail_endpoints::configure),
        )
        //
        // Downstream service notifications. Authenticated only by a
        // notification connection string inside the handler: no
        // `wrap_fn`/role header and no JWT extractor.
        //
        .service(
            web::scope("notifications")
                .configure(rest::notifications::configure),
        )
        //
        // Role Scoped Endpoints
        //
        .configure(configure_standard_endpoints);

    config.service(admin_scope);
}
