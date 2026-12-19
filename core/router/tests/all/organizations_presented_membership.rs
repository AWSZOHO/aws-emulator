// SPDX-License-Identifier: CC0-1.0

//! The organization membership a mounted AWS Organizations control plane records, and the
//! two standings a suite in this test crate arranges from it.
//!
//! Mounting that control plane records NO organization for the account this emulator
//! serves: belonging to one is what a REQUEST records — `CreateOrganization`, which makes
//! the calling account the organization's management account, or `AcceptHandshake` on an
//! invitation to join one another account manages — so a freshly mounted control plane
//! leaves the account standalone, and every organization-scoped read answers
//! `AWSOrganizationsNotInUseException` until one of those requests is served.
//!
//! A suite whose subject is the STANDALONE account therefore needs nothing from here;
//! [`leave_the_presented_organization`] is what a suite calls to hold that standing
//! whatever a store it shares was left in, through the one definition of it the
//! Organizations crate owns (`clear_membership`), so no suite spells out its own idea of
//! belonging to no organization. A suite whose subject is a MEMBER of an organization
//! another account manages arranges it with
//! [`become_a_member_of_another_accounts_organization`], through that crate's one
//! definition of that record.
//!
//! They live here, ONCE, because a suite that reaches into the Organizations store itself
//! drifts from the others the moment that store grows another membership slot.

use std::sync::Arc;

use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;

/// Hold the account this emulator serves in NO organization — neither one it manages nor
/// one it joined — which is the standing a mount leaves and the one a suite that
/// establishes its own organization starts from.
///
/// `engine` is the one engine the suite's services share, so the store this writes is the
/// very store those services' handlers answer from.
pub(crate) fn leave_the_presented_organization(engine: &Arc<engine::InMemoryEngine>) {
    organizations::service_state(&**engine)
        .expect("the engine bears the AWS Organizations store")
        .lock()
        .clear_membership();
}

/// Record the account this emulator serves as a MEMBER of an organization ANOTHER account
/// manages, so the management account every organization-scoped answer names is never the
/// caller's own.
///
/// The record is the Organizations crate's own (`join_member_organization`), which is the
/// shortest way to that TOPOLOGY; the REQUEST a client reaches it with is `AcceptHandshake`
/// on the invitation that account has received.
pub(crate) fn become_a_member_of_another_accounts_organization(
    engine: &Arc<engine::InMemoryEngine>,
) {
    organizations::service_state(&**engine)
        .expect("the engine bears the AWS Organizations store")
        .lock()
        .join_member_organization(organizations::DEFAULT_FEATURE_SET);
}

#[cfg(test)]
mod tests {
    use super::*;

    use smithy_server_runtime::MultiServiceRouter;

    /// Mounting the control plane records no membership, and each fixture above is what
    /// arranges the standing a suite needs.
    #[test]
    fn mounting_records_no_membership_and_each_fixture_arranges_one() {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(
            service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );

        let state = organizations::service_state(&*engine).expect("the store");
        assert!(
            state.lock().caller_organization().is_none(),
            "mounting records no membership, got {:?}",
            state.lock().caller_organization()
        );

        become_a_member_of_another_accounts_organization(&engine);
        let joined = state
            .lock()
            .caller_organization()
            .map(|organization| organization.master_account_id.clone());
        assert!(
            joined
                .as_deref()
                .is_some_and(|management| management != engine::emulator_account_id()),
            "the member fixture records an organization another account manages, got {joined:?}"
        );

        leave_the_presented_organization(&engine);
        assert!(
            state.lock().caller_organization().is_none(),
            "past the standalone fixture the account belongs to no organization, got {:?}",
            state.lock().caller_organization()
        );
    }
}
