// SPDX-License-Identifier: CC0-1.0

//! The role Cost Optimization Hub links to itself when an account opts in.
//!
//! `UpdateEnrollmentStatus` documents a cross-service effect beside the
//! enrollment it writes: "when you opt in, Cost Optimization Hub automatically
//! creates a service-linked role in your account to access its data"
//! (`smithy_query(query="doc", shape="UpdateEnrollmentStatus")`). The role is an
//! IAM record of the account, not a record of this service, so the opt-in writes
//! it where IAM holds its roles — over the one shared engine — and every IAM read
//! of the account's roles reports it from there.
//!
//! This module is the seam that reaches THAT store, the counterpart of
//! [`super::opted_into_compute_optimizer`] for a write: the name, the path and
//! the trust policy of the role all come from IAM's own catalog and its own
//! `insert_service_linked_role`, the one place such a record is built, so the
//! role this service links to itself cannot differ from the one
//! `iam:CreateServiceLinkedRole` would have written for the same principal.
//!
//! Opting OUT leaves the role in place: AWS deletes a service-linked role only
//! when the account asks IAM to, which is why the role survives an opt-out and is
//! removed through `iam:DeleteServiceLinkedRole`.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

/// The service principal Cost Optimization Hub acts under, which is also the
/// principal its service-linked role is linked to and the path segment IAM files
/// that role under.
///
/// A service principal is the service's endpoint prefix followed by
/// `amazonaws.com` — the prefix this service publishes
/// (`smithy_query(query="service_info")`, `endpointPrefix`), which is also the
/// namespace its IAM actions carry (`crate::service::authorization`).
pub const SERVICE_PRINCIPAL: &str = "cost-optimization-hub.amazonaws.com";

/// The name AWS publishes for this service's service-linked role, read from IAM's
/// own registry of published names rather than spelled a second time here, so the
/// role this service links to itself is the one `iam:CreateServiceLinkedRole`
/// mints for the same principal and the one a client reads back under.
///
/// `None` only where that registry carries no row for this principal, in which
/// case there is no published name to write a record under.
#[must_use]
pub fn service_linked_role_name() -> Option<&'static str> {
    iam::published_service_linked_role_name(SERVICE_PRINCIPAL)
}

/// Create this service's service-linked role in the account's IAM, unless the
/// account already holds a role under that name.
///
/// Called by the opt-in, which is the call the effect is documented for; a repeat
/// opt-in establishes no second role, because the account already holds it.
///
/// Call it with THIS service's store NOT held: it takes IAM's. It does nothing
/// when the shared engine bears no IAM store, when the account already holds the
/// role, or when the account is at IAM's own role quota, where a create would
/// have been refused too.
pub fn ensure_service_linked_role<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(role_name) = service_linked_role_name() else {
        return;
    };
    let Some(iam_state) = iam::service_state(engine) else {
        return;
    };
    let mut store = iam_state.lock();
    if store.roles.contains_key(&iam::name_key(role_name))
        || store.roles.len() >= iam::MAX_ROLES_PER_ACCOUNT
    {
        return;
    }
    let role = iam::insert_service_linked_role(&mut store, SERVICE_PRINCIPAL, role_name, None);
    ::tracing::debug!(
        role_arn = %role.arn,
        "the service-linked role this account's enrollment is served through was created"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the role this service links to itself is the one IAM publishes for
    /// this service's principal, filed under the path IAM reserves for such a
    /// role — so the name the opt-in writes under is the name a client reads back.
    #[test]
    fn the_published_name_and_path_come_from_iams_own_catalog() {
        let name = service_linked_role_name();
        assert_eq!(
            name,
            Some("AWSServiceRoleForCostOptimizationHub"),
            "case published name: expected IAM's registry to publish this service's \
             service-linked role for {SERVICE_PRINCIPAL:?}, got {name:?}"
        );
        let path = iam::service_linked_role_path(SERVICE_PRINCIPAL);
        assert_eq!(
            path,
            format!("/aws-service-role/{SERVICE_PRINCIPAL}/"),
            "case reserved path: expected the role filed under this principal's reserved \
             path, got {path:?}"
        );
    }

    /// RULE: opting in establishes the role in IAM's store, and a repeat opt-in
    /// establishes no second one — the record is created only where the account
    /// does not already hold it.
    #[test]
    fn the_role_is_created_once_and_read_back_from_iams_store() {
        let engine = ::engine::InMemoryEngine::new();
        let name = service_linked_role_name().expect("IAM publishes a name for this service");
        let held = || {
            iam::service_state(&engine)
                .expect("IAM has a store in this engine")
                .lock()
                .roles
                .get(&iam::name_key(name))
                .map(|role| (role.arn.clone(), role.path.clone(), role.role_id.clone()))
        };
        assert_eq!(
            held(),
            None,
            "case before the opt-in: expected the account to hold no such role, got {:?}",
            held()
        );

        ensure_service_linked_role(&engine);
        let created = held().expect("the opt-in establishes the role");
        assert_eq!(
            created.0,
            iam::role_arn(&iam::service_linked_role_path(SERVICE_PRINCIPAL), name),
            "case after the opt-in: expected the published ARN, got {:?}",
            created.0
        );
        assert_eq!(
            created.1,
            iam::service_linked_role_path(SERVICE_PRINCIPAL),
            "case after the opt-in: expected the reserved path, got {:?}",
            created.1
        );

        ensure_service_linked_role(&engine);
        assert_eq!(
            held(),
            Some(created.clone()),
            "case a repeated opt-in: expected the role established once to be left as it \
             stands, got {:?}",
            held()
        );
    }
}
