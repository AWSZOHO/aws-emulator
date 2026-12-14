// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the organization membership a MOUNTED control plane presents, and
//! for the round trip a client can drive out of it and back into it.
//!
//! RULE: the organization an account belongs to is part of the environment a control plane
//! presents, not something that account's own write has to establish — an account the
//! organization's management account creates inside the organization ("creates an Amazon
//! Web Services account that is automatically a member of the organization",
//! `CreateAccount`) belongs to it without ever having called Organizations — so the single
//! account this emulator serves is a MEMBER of an organization another account manages:
//! `DescribeOrganization` ("This operation can be called from any account in the
//! organization") answers it with that organization, whose `MasterAccountId` is a
//! well-formed account id other than the caller's, and nothing UNDER that organization is
//! this account's to read. `AWSOrganizationsNotInUseException` ("Your account isn't a
//! member of an organization") is the answer once a request has taken the account out of
//! it, and never before.
//!
//! Membership stays the client's to choose, in BOTH directions and over the wire: the
//! member account's own `LeaveOrganization` makes it standalone, where every
//! organization-scoped read is refused and it may create an organization it then manages,
//! `DeleteOrganization` makes it standalone again, and accepting the standing invitation
//! this environment also presents makes it a member of an organization another account
//! manages once more.
//!
//! Asserted as a TABLE over what the rule generalises over: several independent boots, one
//! mount of the service and repeated mounts on the SAME engine, each read taken twice (a
//! read must not change what the next caller sees), the store's own records read directly
//! so what a mount records covers the slots a read does not reach, and the full round trip
//! driven over the model's whole `OrganizationFeatureSet` catalogue plus the create that
//! names none.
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

/// Assert the store behind `engine` records the membership this environment presents — an
/// organization another account manages — and nothing only that organization's own
/// management account could read, and answer the management account it names.
fn assert_store_holds_the_membership(case: &str, engine: &Arc<engine::InMemoryEngine>) -> String {
    let state = engine.state::<ComAmazonawsOrganizationsAwsorganizationsv20161128State>();
    let store = state.lock();
    assert!(
        store.organization.is_none(),
        "case {case}: this account manages no organization until it creates one, got {:?}",
        store.organization
    );
    let membership = store.member_organization.clone().unwrap_or_else(|| {
        panic!("case {case}: expected the membership this environment presents, got None")
    });
    assert!(
        is_account_id(&membership.master_account_id),
        "case {case}: expected a MasterAccountId matching ^\\d{{12}}$, got {membership:?}"
    );
    assert_ne!(
        membership.master_account_id,
        account_id(),
        "case {case}: the account this emulator presents must not manage the organization \
         it belongs to, got {membership:?}"
    );
    assert_eq!(
        store
            .caller_organization()
            .map(|organization| organization.id.clone()),
        Some(membership.id.clone()),
        "case {case}: the one membership answer must report the organization this account \
         belongs to, got {:?}",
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
    membership.master_account_id
}

/// The `Organization` `DescribeOrganization` reports, asserted served and asserted to be
/// an organization this account does NOT manage.
async fn described_membership(router: &MultiServiceRouter, case: &str) -> Value {
    let answer = call(router, "DescribeOrganization", &json!({})).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: a member account reads its organization back, got {} with {:?}",
        answer.status, answer.body
    );
    let organization = answer.body["Organization"].clone();
    let management = organization["MasterAccountId"].as_str().unwrap_or_default();
    assert!(
        is_account_id(management),
        "case {case}: expected a MasterAccountId matching ^\\d{{12}}$, got {organization:?}"
    );
    assert_ne!(
        management,
        account_id(),
        "case {case}: the organization this account belongs to is managed by another \
         account, got {organization:?}"
    );
    organization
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

/// Mounting the control plane — once, or repeatedly on the same engine — presents the
/// membership this environment holds: `DescribeOrganization` reports the organization
/// another account manages, reports it identically twice, and the store holds that
/// membership and nothing under it.
#[tokio::test]
async fn mounting_the_control_plane_presents_the_environment_membership() {
    for boot in 1..=BOOTS {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut routers: Vec<MultiServiceRouter> = Vec::new();
        let mut recorded: Option<String> = None;
        for mount in 1..=MOUNTS {
            routers.push(router_over(Arc::clone(&engine)));
            let management =
                assert_store_holds_the_membership(&format!("boot {boot}, mount {mount}"), &engine);
            match &recorded {
                None => recorded = Some(management),
                Some(first) => assert_eq!(
                    first, &management,
                    "case boot {boot}, mount {mount}: mounting the service again must not \
                     write over the membership, got {first} then {management}"
                ),
            }
        }

        let mut reported: Option<Value> = None;
        for (mount, router) in routers.iter().enumerate() {
            for round in 1..=2 {
                let case = format!("boot {boot}, mount {}, read {round}", mount + 1);
                let organization = described_membership(router, &case).await;
                match &reported {
                    None => reported = Some(organization),
                    Some(first) => assert_eq!(
                        first, &organization,
                        "case {case}: every mount of one engine answers from one store, so \
                         the organization reported must not change, got {first:?} then \
                         {organization:?}"
                    ),
                }
            }
            // ...and no read changed the membership it answered from.
            assert_store_holds_the_membership(
                &format!("boot {boot}, after the reads of mount {}", mount + 1),
                &engine,
            );
        }
        assert_eq!(
            reported
                .as_ref()
                .and_then(|organization| organization["MasterAccountId"].as_str()),
            recorded.as_deref(),
            "case boot {boot}: the read must report the management account the store holds"
        );
    }
}

/// The membership is the client's to change in both directions: the member account leaves
/// the organization it belongs to and is in none, creates an organization it then manages,
/// deletes it and is in none again, and answers the standing invitation to be a member of
/// an organization another account manages once more — for every feature set the model
/// declares, and for the create that names none.
#[tokio::test]
async fn the_account_leaves_the_presented_organization_and_chooses_its_topology() {
    // The model's own `OrganizationFeatureSet` catalogue, plus `None` for a create that
    // omits the optional member.
    let mut cases: Vec<Option<&str>> = vec![None];
    cases.extend(ORGANIZATION_FEATURE_SET_VALUES.iter().copied().map(Some));

    for requested in cases {
        let case = format!("FeatureSet={requested:?}");
        let router = mounted_router();

        // A mounted control plane presents the membership.
        let presented = described_membership(&router, &format!("{case}, as mounted")).await;

        // The member account takes itself out of that organization.
        let left = call(&router, "LeaveOrganization", &json!({})).await;
        assert_served(&format!("{case}, LeaveOrganization"), &left);

        // Past it the account belongs to no organization, and every organization-scoped
        // call of the implemented slice is refused the modelled not-in-use failure.
        for (operation, body) in organization_scoped_calls() {
            assert_not_in_use(
                &format!("{case}, {operation} after the leave"),
                &call(&router, operation, &body).await,
            );
        }

        // It may now create an organization of its own, which it MANAGES.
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
        assert_ne!(
            created.body["Organization"]["Id"], presented["Id"],
            "case {case}: the organization it creates is its own, not the one it left, \
             got {:?}",
            created.body
        );

        // Deleting it leaves the account in no organization again.
        let deleted = call(&router, "DeleteOrganization", &json!({})).await;
        assert_served(&format!("{case}, DeleteOrganization"), &deleted);
        assert_not_in_use(
            &format!("{case}, DescribeOrganization after the delete"),
            &call(&router, "DescribeOrganization", &json!({})).await,
        );

        // And the standing invitation is the way back into a membership of an organization
        // another account manages.
        let handshakes = call(&router, "ListHandshakesForAccount", &json!({})).await;
        assert_eq!(
            handshakes.status, 200,
            "case {case}: an account reads the handshakes it received, got {} with {:?}",
            handshakes.status, handshakes.body
        );
        let invitations = handshakes.body["Handshakes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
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
        let rejoined = described_membership(&router, &format!("{case}, after the accept")).await;
        assert_ne!(
            rejoined["MasterAccountId"].as_str(),
            Some(account_id()),
            "case {case}: the organization it joined is managed by another account, \
             got {rejoined:?}"
        );
    }
}
