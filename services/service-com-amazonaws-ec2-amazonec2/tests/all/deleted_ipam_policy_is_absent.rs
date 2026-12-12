// SPDX-License-Identifier: CC0-1.0

//! A DELETED IPAM policy, driven over the wire the service speaks (`ec2Query`: an
//! `application/x-www-form-urlencoded` POST answered with XML, README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! The rule under test: a policy whose deletion the clock has FINISHED has been deleted, so
//! its id names no policy of the account any more — every operation that resolves an
//! `IpamPolicyId` refuses it with `InvalidIpamPolicyId.NotFound`, exactly as it refuses an id
//! no policy was ever minted for, and the report of the account's policies no longer carries
//! it. The TRANSIENT `delete-in-progress` state is the only one in which a deletion is still
//! under way, and so the only one such a call is refused as a state conflict for.
//!
//! The rows span what that generalises over: WHICH call names the policy — the report of the
//! policies themselves, the delete, the enablement and the disablement, and the read and the
//! write of its allocation rules — and whether the id names a policy that was deleted or one
//! that never existed at all. The sentence each refusal carries is read off the operation that
//! words it: the report of the policies answers the parenthesised `The IPAM policy ID (<id>)
//! does not exist.`, while an operation that takes the id as a parameter of some other action
//! answers the quoted `The ipam-policy ID '<id>' does not exist`.
//!
//! Nothing here waits for a span of time: a move the clock owes falls due whether or not
//! anybody calls, so the suite looks for the policy's absence in a loop until it holds.

use std::time::Duration;

use ec2::ops::types::IPAM_POLICY_RESOURCE_TYPE_VALUES;
use ec2::state::{
    INCORRECT_STATE, INVALID_IPAM_POLICY_ID_NOT_FOUND, IPAM_POLICY_STATE_DELETE_IN_PROGRESS,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for, and so the Region the IPAM is created in.
const REGION: &str = "us-east-1";

/// A well-formed `IpamPolicyId` the account never minted a policy for, spelled from the top of
/// the hexadecimal range so it cannot collide with an id this run handed out.
const UNKNOWN_POLICY_ID: &str = "ipam-policy-0ffffffffffffffff";

/// How long a poll waits for the removal the clock owes a deleted policy: far above the span
/// the service gives that move, so a loaded host still reaches it, and nothing is asserted
/// about how long it actually took.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks at the account's policies.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One call of `action` signed for the Region above.
async fn invoke(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call of `action` that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One IPAM and one policy of it, created through the API the way a client creates them.
struct Fixture {
    router: MultiServiceRouter,
    /// The IPAM every policy of this suite belongs to.
    ipam_id: String,
}

async fn fixture(case: &str) -> Fixture {
    let (router, _engine) = super::ec2_query::emulator();
    let body = ok(case, &router, "CreateIpam", &[]).await;
    let ipam_id = element(&body, "ipamId")
        .unwrap_or_else(|| panic!("case {case:?}: the created IPAM reports an id: {body}"));
    Fixture { router, ipam_id }
}

/// One policy of the fixture's IPAM, as the id the service minted for it.
async fn create_policy(case: &str, fixture: &Fixture, name: &str) -> String {
    let body = ok(
        case,
        &fixture.router,
        "CreateIpamPolicy",
        &[
            param("IpamId", &fixture.ipam_id),
            param("TagSpecification.1.ResourceType", "ipam-policy"),
            param("TagSpecification.1.Tag.1.Key", "Name"),
            param("TagSpecification.1.Tag.1.Value", name),
        ],
    )
    .await;
    element(&body, "ipamPolicyId")
        .unwrap_or_else(|| panic!("case {case:?}: the created policy reports an id: {body}"))
}

/// Every `IpamPolicyId` the report of the account's policies carries right now.
async fn reported_policy_ids(case: &str, fixture: &Fixture) -> Vec<String> {
    let body = ok(case, &fixture.router, "DescribeIpamPolicies", &[]).await;
    elements(&body, "ipamPolicyId")
}

/// Delete the policy `policy_id` and look until the clock has taken it out of the account, or
/// a generous deadline passes.
///
/// The condition is what this waits for rather than a span of time: a host that takes longer
/// than another still reaches it, and the deadline is only there so a policy that NEVER leaves
/// fails the test instead of hanging. The report of the policies is what MATERIALISES a move
/// the clock already owed, so looking through it is what carries the deletion to its end.
async fn delete_and_await_absence(case: &str, fixture: &Fixture, policy_id: &str) {
    ok(
        case,
        &fixture.router,
        "DeleteIpamPolicy",
        &[param("IpamPolicyId", policy_id)],
    )
    .await;
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let reported = reported_policy_ids(case, fixture).await;
        if !reported.iter().any(|held| held == policy_id) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the deleted policy {policy_id} to leave the account, the \
             report still carries {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One call that RESOLVES an `IpamPolicyId`: what it is called in a failure message, the
/// operation it drives, the form fields it carries for a given policy id, and the sentence
/// that operation words for an id it cannot resolve.
type ResolvingCall = (
    &'static str,
    &'static str,
    fn(&str) -> Vec<Param>,
    fn(&str) -> String,
);

/// The sentence the operations that take an `IpamPolicyId` as a PARAMETER of some other action
/// word for an id they cannot resolve, built from the id the request sent.
fn quoted_absence(policy_id: &str) -> String {
    format!("The ipam-policy ID '{policy_id}' does not exist")
}

/// The sentence the REPORT of the account's policies words for an id it cannot resolve, built
/// from the id the request sent — the parenthesised form the IPAM family's own describes take.
fn parenthesised_absence(policy_id: &str) -> String {
    format!("The IPAM policy ID ({policy_id}) does not exist.")
}

/// The calls that resolve an `IpamPolicyId`, each as the form fields it carries for `policy`.
fn resolving_calls() -> Vec<ResolvingCall> {
    vec![
        (
            "reporting the policies the request names",
            "DescribeIpamPolicies",
            |policy: &str| vec![param("IpamPolicyId.1", policy)],
            parenthesised_absence,
        ),
        (
            "deleting the policy again",
            "DeleteIpamPolicy",
            |policy: &str| vec![param("IpamPolicyId", policy)],
            quoted_absence,
        ),
        (
            "enabling the policy",
            "EnableIpamPolicy",
            |policy: &str| vec![param("IpamPolicyId", policy)],
            quoted_absence,
        ),
        (
            "disabling the policy",
            "DisableIpamPolicy",
            |policy: &str| vec![param("IpamPolicyId", policy)],
            quoted_absence,
        ),
        (
            "reading the policy's allocation rules",
            "GetIpamPolicyAllocationRules",
            |policy: &str| vec![param("IpamPolicyId", policy)],
            quoted_absence,
        ),
        (
            "writing the policy's allocation rules",
            "ModifyIpamPolicyAllocationRules",
            |policy: &str| {
                vec![
                    param("IpamPolicyId", policy),
                    param("Locale", REGION),
                    // One member of the modelled `IpamPolicyResourceType` catalog
                    // (`crate::ops::types::IPAM_POLICY_RESOURCE_TYPE_VALUES`), so the call is
                    // refused for the policy rather than for this parameter.
                    param("ResourceType", IPAM_POLICY_RESOURCE_TYPE_VALUES[0]),
                ]
            },
            quoted_absence,
        ),
    ]
}

/// THE RULE: a policy whose deletion has finished names no policy, so every operation that
/// resolves an `IpamPolicyId` refuses it — with the same code, and the same sentence, an id no
/// policy was ever minted for earns.
#[tokio::test]
async fn every_call_that_resolves_a_deleted_policy_is_refused_as_absent() {
    let case = "a policy whose deletion has finished";
    let fixture = fixture(case).await;
    // The policy the rows name, and one kept beside it: the removal must take exactly the
    // policy that was deleted.
    let policy_id = create_policy(case, &fixture, "deleted").await;
    let control_id = create_policy(case, &fixture, "control").await;
    delete_and_await_absence(case, &fixture, &policy_id).await;

    for (row, action, params, sentence) in resolving_calls() {
        // (which id the call names, the id itself)
        for (named, policy) in [
            ("the deleted policy", policy_id.as_str()),
            ("an id no policy was ever minted for", UNKNOWN_POLICY_ID),
        ] {
            let case = format!("{row}, naming {named}");
            let (status, body) = invoke(&fixture.router, action, &params(policy)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                INVALID_IPAM_POLICY_ID_NOT_FOUND,
                "case {case:?}: expected {INVALID_IPAM_POLICY_ID_NOT_FOUND} from {action}, got \
                 body {body}"
            );
            assert_eq!(
                error_message(&body),
                sentence(policy),
                "case {case:?}: expected the sentence {action} words for an id it cannot \
                 resolve, got body {body}"
            );
        }
    }

    // And the policy kept beside it is still there, still reported and still deletable.
    let reported = reported_policy_ids(case, &fixture).await;
    assert_eq!(
        reported,
        vec![control_id.clone()],
        "case {case:?}: the report carries every policy the account still holds and no other, \
         got {reported:?}"
    );
    ok(
        case,
        &fixture.router,
        "DeleteIpamPolicy",
        &[param("IpamPolicyId", &control_id)],
    )
    .await;
}

/// The other half of the rule: while the deletion is still UNDER WAY there IS a policy, in a
/// state that has nothing left to act on — so a call that acts on it is refused for that state
/// rather than as an id that names nothing, and the report still carries it.
#[tokio::test]
async fn a_policy_whose_deletion_is_under_way_is_reported_and_refused_for_its_state() {
    // The calls that resolve the policy and then ask what state it is in; the report of the
    // policies is asserted on its own below, because it ANSWERS rather than refuses.
    let state_aware = [
        "DeleteIpamPolicy",
        "EnableIpamPolicy",
        "ModifyIpamPolicyAllocationRules",
    ];
    for (row, action, params, _) in resolving_calls() {
        if !state_aware.contains(&action) {
            continue;
        }
        // A FRESH policy per row, so what the row asserts is about this policy alone.
        let fixture = fixture(row).await;
        let policy_id = create_policy(row, &fixture, "being-deleted").await;
        ok(
            row,
            &fixture.router,
            "DeleteIpamPolicy",
            &[param("IpamPolicyId", &policy_id)],
        )
        .await;

        // Read straight after the delete, which is inside the span the service gives the
        // removal: the policy is still reported, in the transient state the delete answered
        // with.
        let body = ok(
            row,
            &fixture.router,
            "DescribeIpamPolicies",
            &[param("IpamPolicyId.1", &policy_id)],
        )
        .await;
        assert_eq!(
            element(&body, "state").as_deref(),
            Some(IPAM_POLICY_STATE_DELETE_IN_PROGRESS),
            "case {row:?}: expected the policy still on its way out, got {body}"
        );

        let (status, body) = invoke(&fixture.router, action, &params(&policy_id)).await;
        assert_eq!(
            status, 400,
            "case {row:?}: expected HTTP 400 from {action}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INCORRECT_STATE,
            "case {row:?}: expected {INCORRECT_STATE} from {action} while the deletion is \
             under way, got body {body}"
        );
    }
}
