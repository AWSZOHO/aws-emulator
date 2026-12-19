// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a MOUNTED control plane records about this account's
//! organization membership, and for the round trip a client can drive out of it and back
//! into it.
//!
//! RULE: an account belongs to an organization only once a REQUEST has put it in one — it
//! creates one, which makes it that organization's management account ("the account whose
//! user is calling the `CreateOrganization` operation automatically becomes the management
//! account of the new organization"), or it accepts an invitation to join one another
//! account manages ("Only a member account can accept the following handshakes: Invitation
//! to join (`INVITE`)", `AcceptHandshake`). So a store no such request has reached records
//! no organization for this account, whatever else was mounted over it, and every
//! organization-scoped read answers the modelled HTTP 404
//! `AWSOrganizationsNotInUseException` ("Your account is not a member of an organization.")
//! until one of those requests is served — while a call that is NOT organization-scoped,
//! such as the listing of the handshakes this account has received, is served in that same
//! state.
//!
//! Which topology the account stands in therefore stays the client's to choose, in BOTH
//! directions and over the wire: `CreateOrganization` makes it the management account of an
//! organization of its own and `DeleteOrganization` dissolves it, accepting the standing
//! invitation this environment presents makes it a member of an organization another
//! account manages and `LeaveOrganization` takes it out again — and after either exit every
//! organization-scoped read refuses once more.
//!
//! Asserted as a TABLE over what the rule generalises over: several independent boots, one
//! mount of the service and repeated mounts on the SAME engine, every organization-scoped
//! call of the implemented slice, each read taken twice (a read must not change what the
//! next caller sees), the store's own records read directly so what a mount records covers
//! the slots a read does not reach, and the full round trip driven over the model's whole
//! `OrganizationFeatureSet` catalogue plus the create that names none.
//!
//! The wire harness is `organization_hierarchy_lifecycle`'s, so these assertions are about
//! the same deserialize → handle → serialize walk a client drives.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_organizations_awsorganizationsv20161128::ops::types::ORGANIZATION_FEATURE_SET_VALUES;
use service_com_amazonaws_organizations_awsorganizationsv20161128::state::ComAmazonawsOrganizationsAwsorganizationsv20161128State;
use smithy_server_runtime::MultiServiceRouter;

use crate::default_organization_membership::{assert_not_in_use, organization_scoped_calls};
use crate::organization_hierarchy_lifecycle::{
    account_id, call, mounted_router, router_over, Answer,
};

/// How many independent boots each rule is asserted over, so a store that happened to be
/// right once cannot carry the assertion.
const BOOTS: usize = 3;

/// How many times the service is mounted on one engine: mounting is what this suite is
/// about, so a second and a third mount are driven too.
const MOUNTS: usize = 3;

/// Whether `account` is a well-formed account id, as `AccountId`'s modelled pattern
/// `^\d{12}$` spells it.
fn is_account_id(account: &str) -> bool {
    account.len() == 12 && account.chars().all(|digit| digit.is_ascii_digit())
}

/// Assert the store behind `engine` records NO organization for this account — neither one
/// it manages nor one it joined, and so nothing that hangs off either — and that it does
/// hold the one invitation this environment presents.
fn assert_store_records_no_membership(case: &str, engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsOrganizationsAwsorganizationsv20161128State>();
    let store = state.lock();
    assert!(
        store.organization.is_none(),
        "case {case}: this account manages no organization until it creates one, got {:?}",
        store.organization
    );
    assert!(
        store.member_organization.is_none(),
        "case {case}: this account is a member of no organization until it accepts an \
         invitation, got {:?}",
        store.member_organization
    );
    assert!(
        store.caller_organization().is_none(),
        "case {case}: the one membership answer must report no organization, got {:?}",
        store.caller_organization()
    );
    assert!(
        store.roots.is_empty(),
        "case {case}: an account that manages no organization holds no root, got {:?}",
        store.roots
    );
    assert!(
        store.organizational_units.is_empty(),
        "case {case}: an account that manages no organization holds no organizational \
         unit, got {:?}",
        store.organizational_units
    );
    assert!(
        store.children.is_empty(),
        "case {case}: an account that manages no organization holds no hierarchy edge, \
         got {:?}",
        store.children
    );
    assert!(
        store.accounts.is_empty(),
        "case {case}: an account that manages no organization holds no account roster, \
         got {:?}",
        store.accounts
    );
    assert_eq!(
        store.invitations.len(),
        1,
        "case {case}: the environment presents one invitation this account has received, \
         got {:?}",
        store.invitations
    );
}

/// The `Organization` `DescribeOrganization` reports, asserted served.
async fn described_organization(router: &MultiServiceRouter, case: &str) -> Value {
    let answer = call(router, "DescribeOrganization", &json!({})).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: the account reads its organization back, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["Organization"].clone()
}

/// The handshakes this account has received, asserted served: the positive control of every
/// refusal below, since this listing is not organization-scoped.
async fn received_handshakes(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let answer = call(router, "ListHandshakesForAccount", &json!({})).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: a listing that is not organization-scoped must be served, got {} \
         with {:?}",
        answer.status, answer.body
    );
    answer.body["Handshakes"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case}: expected a Handshakes list, got {:?}", answer.body)
        })
}

/// Assert `answer` is a served call whose modelled output is `smithy.api#Unit`.
fn assert_served(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.error.is_none(),
        "case {case}: expected no error, got {:?} with {:?}",
        answer.error,
        answer.body
    );
}

/// Every organization-scoped call of the implemented slice is refused while this account
/// belongs to no organization, and a second identical call is refused identically — nothing
/// about a read establishes the membership it needed.
async fn assert_every_organization_scoped_call_refuses(router: &MultiServiceRouter, world: &str) {
    for (operation, body) in organization_scoped_calls() {
        for round in 1..=2 {
            assert_not_in_use(
                &format!("{operation} in {world}, call {round}"),
                &call(router, operation, &body).await,
            );
        }
    }
}

/// Mounting the control plane — once, or repeatedly on the same engine — records no
/// membership: every organization-scoped call is refused the modelled not-in-use failure,
/// the listing that is not organization-scoped is served, and the store holds no
/// organization of any kind.
#[tokio::test]
async fn mounting_the_control_plane_records_no_membership() {
    for boot in 1..=BOOTS {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut routers: Vec<MultiServiceRouter> = Vec::new();
        for mount in 1..=MOUNTS {
            routers.push(router_over(Arc::clone(&engine)));
            assert_store_records_no_membership(&format!("boot {boot}, mount {mount}"), &engine);
        }

        for (mount, router) in routers.iter().enumerate() {
            let world = format!("boot {boot}, mount {}", mount + 1);
            assert_every_organization_scoped_call_refuses(router, &world).await;
            // The positive control: the account itself is still served by a call that does
            // not need an organization, so the refusals above are the standalone state and
            // not a blanket endpoint refusal.
            let handshakes = received_handshakes(router, &world).await;
            assert_eq!(
                handshakes.len(),
                1,
                "case {world}: the environment presents one invitation to answer, got \
                 {handshakes:?}"
            );
            // ...and nothing any of those calls did recorded a membership.
            assert_store_records_no_membership(
                &format!("boot {boot}, after the calls of mount {}", mount + 1),
                &engine,
            );
        }
    }
}

/// The membership is the client's to establish and to leave, in both directions over the
/// wire: the standalone account a mount records creates an organization it then manages,
/// deletes it and is standalone again, answers the standing invitation and is a member of
/// an organization another account manages, and leaves that organization to be standalone
/// once more — for every feature set the model declares, and for the create that names none.
#[tokio::test]
async fn the_account_establishes_and_leaves_each_topology_over_the_wire() {
    // The model's own `OrganizationFeatureSet` catalogue, plus `None` for a create that
    // omits the optional member.
    let mut cases: Vec<Option<&str>> = vec![None];
    cases.extend(ORGANIZATION_FEATURE_SET_VALUES.iter().copied().map(Some));

    for requested in cases {
        let case = format!("FeatureSet={requested:?}");
        let router = mounted_router();

        // As mounted, the account belongs to no organization at all.
        assert_every_organization_scoped_call_refuses(&router, &format!("{case}, as mounted"))
            .await;

        // It may create an organization of its own, which it MANAGES.
        let created = call(
            &router,
            "CreateOrganization",
            &match requested {
                Some(value) => json!({ "FeatureSet": value }),
                None => json!({}),
            },
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case}: a standalone account may create an organization, got {} with {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.body["Organization"]["MasterAccountId"].as_str(),
            Some(account_id()),
            "case {case}: the create makes the calling account the management account, \
             got {:?}",
            created.body
        );
        let managed = described_organization(&router, &format!("{case}, after the create")).await;
        assert_eq!(
            managed, created.body["Organization"],
            "case {case}: the read must report what the create persisted, got {managed:?}"
        );

        // Deleting it leaves the account in no organization again.
        let deleted = call(&router, "DeleteOrganization", &json!({})).await;
        assert_served(&format!("{case}, DeleteOrganization"), &deleted);
        assert_every_organization_scoped_call_refuses(&router, &format!("{case}, after the delete"))
            .await;

        // And the standing invitation is the way into a membership of an organization
        // another account manages.
        let invitations = received_handshakes(&router, &format!("{case}, before the accept")).await;
        assert_eq!(
            invitations.len(),
            1,
            "case {case}: the environment presents one invitation to answer, got \
             {invitations:?}"
        );
        let handshake_id = invitations[0]["Id"].as_str().unwrap_or_default().to_owned();
        let accepted = call(
            &router,
            "AcceptHandshake",
            &json!({ "HandshakeId": handshake_id }),
        )
        .await;
        assert_eq!(
            accepted.status, 200,
            "case {case}: a standalone account may accept its invitation, got {} with {:?}",
            accepted.status, accepted.body
        );
        let joined = described_organization(&router, &format!("{case}, after the accept")).await;
        let management = joined["MasterAccountId"].as_str().unwrap_or_default();
        assert!(
            is_account_id(management),
            "case {case}: expected a MasterAccountId matching ^\\d{{12}}$, got {joined:?}"
        );
        assert_ne!(
            management,
            account_id(),
            "case {case}: the organization it joined is managed by another account, \
             got {joined:?}"
        );
        assert_ne!(
            joined["Id"], managed["Id"],
            "case {case}: the organization it joined is not the one it created, got \
             {joined:?}"
        );

        // ...and its own leave takes it back out, where every read refuses once more.
        let left = call(&router, "LeaveOrganization", &json!({})).await;
        assert_served(&format!("{case}, LeaveOrganization"), &left);
        assert_every_organization_scoped_call_refuses(&router, &format!("{case}, after the leave"))
            .await;
    }
}
