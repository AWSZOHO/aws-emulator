// SPDX-License-Identifier: CC0-1.0

//! The organization membership a mounted AWS Organizations control plane presents, and the
//! one way a suite in this test crate leaves it.
//!
//! Mounting that control plane presents the environment it serves: the single account this
//! emulator serves is a MEMBER of an organization ANOTHER account manages — the position an
//! account the organization's management account created inside the organization holds
//! without a request of its own — so `DescribeOrganization` reports that organization and
//! every call another service reserves to the organization's management account is refused
//! for this caller.
//!
//! A suite whose subject is a DIFFERENT standing — the account that MANAGES its own
//! organization, or one that belongs to none — starts by leaving the presented one, which is
//! what [`leave_the_presented_organization`] does: the same thing that member account's own
//! `LeaveOrganization` does, through the one definition of it the Organizations crate owns
//! (`clear_membership`), so no suite spells out its own idea of belonging to no
//! organization.
//!
//! It lives here, ONCE, because a suite that reaches into the Organizations store itself
//! drifts from the others the moment that store grows another membership slot.

use std::sync::Arc;

use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;

/// Leave the organization a mounted Organizations control plane presents, so the account
/// this emulator serves belongs to NO organization — the standing a suite that establishes
/// its own starts from.
///
/// `engine` is the one engine the suite's services share, so the store this writes is the
/// very store those services' handlers answer from.
pub(crate) fn leave_the_presented_organization(engine: &Arc<engine::InMemoryEngine>) {
    organizations::service_state(&**engine)
        .expect("the engine bears the AWS Organizations store")
        .lock()
        .clear_membership();
}

#[cfg(test)]
mod tests {
    use super::*;

    use smithy_server_runtime::MultiServiceRouter;

    /// Mounting the control plane presents a membership of an organization another account
    /// manages, and this fixture is what leaves it.
    #[test]
    fn mounting_presents_a_membership_this_fixture_leaves() {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(
            service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );

        let state = organizations::service_state(&*engine).expect("the store");
        let presented = state
            .lock()
            .caller_organization()
            .map(|organization| organization.master_account_id.clone());
        assert!(
            presented
                .as_deref()
                .is_some_and(|management| management != engine::emulator_account_id()),
            "mounting presents an organization another account manages, got {presented:?}"
        );

        leave_the_presented_organization(&engine);
        assert!(
            state.lock().caller_organization().is_none(),
            "past the fixture the account belongs to no organization, got {:?}",
            state.lock().caller_organization()
        );
    }
}
