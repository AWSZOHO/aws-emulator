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
//!
//! This module carries no test of its own. The one it held drove neither the router it
//! built nor any service over the wire — it mounted the control plane and then read back
//! the very fixtures below through the store they write, so what it asserted was its own
//! arrangement rather than anything the emulator answers. Every rule about what a membership
//! MEANS on the wire is read by the suites that call these fixtures and then drive the
//! organization-scoped operations, and the Organizations crate's own suites pin
//! `clear_membership` and `join_member_organization` against its handlers. The test is gone
//! rather than kept because this crate's one integration-test target links every service
//! crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate holds it to.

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
