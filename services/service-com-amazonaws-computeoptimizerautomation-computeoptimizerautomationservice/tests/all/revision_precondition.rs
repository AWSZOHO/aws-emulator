// SPDX-License-Identifier: CC0-1.0

//! The optimistic-concurrency precondition every mutation of an automation rule
//! applies, driven through each of those operations and compared with the one
//! place the service decides it
//! ([`state::revision_violation`](service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state::revision_violation)).
//!
//! The rule under test: a request whose `ruleRevision` is the stored rule's
//! current revision is applied, and one whose revision is any other value is
//! refused with HTTP 400, `InvalidParameterValueException` and a body stating
//! the rule's CURRENT revision — the same decision and the same report whichever
//! of the four mutations received the request
//! ([`crate::not_found_wording::RULE_MUTATIONS`], the census of the operations
//! that take the token).
//!
//! Each row drives the service through the awsJson1_0 router a real caller
//! reaches, using [`crate::automation_rule_lifecycle`]'s harness, and every row
//! runs against every one of the four operations, so no operation's precondition
//! is pinned less than the others' and none can decide the token differently
//! from the shared home.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;

use crate::automation_rule_lifecycle::{
    call, call_ok, create_rule, emulator, error_code, member, string_member,
};
use crate::error_payloads::error_message;
use crate::not_found_wording::{mutation_request, RULE_MUTATIONS};

/// The refusal's wording, spelled HERE so the cases state independently what a
/// stale revision must be answered with: only the rule's current revision, which
/// the test reads back from the service's own responses, is interpolated.
fn expected_refusal(current_revision: i64) -> String {
    format!("Rule revision does not match the current revision number {current_revision}")
}

/// The tag the rule under test is created with. `TagResource`'s request sets the
/// same key to another value and `UntagResource`'s removes it
/// ([`mutation_request`]), so a served call really changes the stored list and a
/// refused one visibly does not.
fn stored_tags() -> Value {
    json!([{"key": "owner", "value": "platform"}])
}

/// Every mutation of a rule applies the request whose `ruleRevision` is the
/// stored one and refuses every other revision with the same status, the same
/// error class and the same report — and each one's answer is the answer the
/// service's single home for that decision gives.
///
/// The rows differ along what the rule generalises over: whether the revision
/// matches at all, how far the rule has moved on when it is presented (a rule
/// just created, one updated once, one updated three times) and how a mismatched
/// value misses (one behind, several behind, the revision no rule is ever at, a
/// value past the current one).
#[tokio::test]
async fn every_rule_mutation_decides_the_revision_token_the_same_way() {
    // (case, successful updates before the call, the `ruleRevision` sent,
    //  whether the service must refuse it)
    let rows: [(&str, i64, i64, bool); 7] = [
        ("matches-a-fresh-rule", 0, 1, false),
        ("matches-after-one-update", 1, 2, false),
        ("matches-after-three-updates", 3, 4, false),
        ("one-behind", 1, 1, true),
        ("three-behind", 3, 1, true),
        ("revision-zero", 0, 0, true),
        ("past-the-current", 1, 99, true),
    ];

    for operation in RULE_MUTATIONS {
        for (row, bumps, sent, must_refuse) in rows {
            let case = format!("{operation}-{row}");
            let router = emulator();
            let (rule_arn, created_revision) = create_rule(
                &router,
                "revision-precondition",
                "Active",
                &stored_tags(),
                &case,
            )
            .await;

            // Move the rule on by `bumps` served updates, reading the revision
            // each one reports rather than assuming how the service counts.
            let mut current = created_revision;
            for bump in 0..bumps {
                let bumped = call_ok(
                    &router,
                    "UpdateAutomationRule",
                    &json!({
                        "ruleArn": &rule_arn,
                        "ruleRevision": current,
                        "description": format!("bump {bump}"),
                    }),
                    &case,
                )
                .await;
                current = member(&bumped, "ruleRevision").as_i64().unwrap_or_default();
            }

            // The decision this service states once, which every mutation must
            // answer with: a report for a revision that is not the stored one,
            // and nothing for the one that is.
            let shared = state::revision_violation(current, sent);
            assert_eq!(
                shared.is_some(),
                must_refuse,
                "case {case:?}: the service's own precondition must {} revision {sent} against \
                 the stored {current}, it answered {shared:?}",
                if must_refuse { "refuse" } else { "admit" }
            );

            let request = mutation_request(operation, &rule_arn, sent);
            let (status, body) = call(&router, operation, &request).await;
            if !must_refuse {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the matching revision {sent} to be applied, \
                     got {status} and {body}"
                );
                continue;
            }

            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 for revision {sent} against the stored \
                 {current}, got {status} and {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidParameterValueException",
                "case {case:?}: expected error code InvalidParameterValueException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                expected_refusal(current),
                "case {case:?}: expected the refusal to report the current revision as {:?}, \
                 got {:?}",
                expected_refusal(current),
                error_message(&body)
            );
            assert_eq!(
                Some(error_message(&body)),
                shared,
                "case {case:?}: {operation} must word the refusal the service's single home \
                 words it, got {body}"
            );

            // A refused call performed nothing: the rule is still there, at the
            // revision the refusal named, carrying the tags it was created with.
            let read_back = call_ok(
                &router,
                "GetAutomationRule",
                &json!({"ruleArn": &rule_arn}),
                &case,
            )
            .await;
            assert_eq!(
                member(&read_back, "ruleRevision").as_i64(),
                Some(current),
                "case {case:?}: a refused call leaves the revision alone, got {read_back}"
            );
            assert_eq!(
                member(&read_back, "tags"),
                &stored_tags(),
                "case {case:?}: a refused call leaves the tags alone, got {read_back}"
            );
        }
    }
}

/// The matching revision is not merely answered 200: each mutation actually
/// performed what it was asked, which is what makes the precondition a gate on a
/// real write rather than a branch nothing depends on.
#[tokio::test]
async fn a_matching_revision_applies_each_mutation() {
    for operation in RULE_MUTATIONS {
        let case = format!("{operation}-applied");
        let router = emulator();
        let (rule_arn, revision) =
            create_rule(&router, "revision-applied", "Active", &stored_tags(), &case).await;

        call_ok(
            &router,
            operation,
            &mutation_request(operation, &rule_arn, revision),
            &case,
        )
        .await;

        let read_back = call(&router, "GetAutomationRule", &json!({"ruleArn": &rule_arn})).await;
        match operation {
            // The delete removed the rule, so every later reader sees a 404.
            "DeleteAutomationRule" => assert_eq!(
                read_back.0, 404,
                "case {case:?}: expected the deleted rule to be gone, got {} and {}",
                read_back.0, read_back.1
            ),
            // The update applied the description it carried and moved the rule
            // on by one revision.
            "UpdateAutomationRule" => {
                let rule = call_ok(
                    &router,
                    "GetAutomationRule",
                    &json!({"ruleArn": &rule_arn}),
                    &case,
                )
                .await;
                assert_eq!(
                    string_member(&rule, "description"),
                    "must not be applied",
                    "case {case:?}: expected the served update to apply its description, got {rule}"
                );
                assert_eq!(
                    member(&rule, "ruleRevision").as_i64(),
                    Some(revision + 1),
                    "case {case:?}: expected the served update to move the revision on, got {rule}"
                );
            }
            // The addition set the stored key to the value it carried.
            "TagResource" => {
                let rule = call_ok(
                    &router,
                    "GetAutomationRule",
                    &json!({"ruleArn": &rule_arn}),
                    &case,
                )
                .await;
                assert_eq!(
                    member(&rule, "tags"),
                    &json!([{"key": "owner", "value": "team"}]),
                    "case {case:?}: expected the served addition to replace the value, got {rule}"
                );
            }
            // The removal took the only stored key off the rule.
            "UntagResource" => {
                let rule = call_ok(
                    &router,
                    "GetAutomationRule",
                    &json!({"ruleArn": &rule_arn}),
                    &case,
                )
                .await;
                assert_eq!(
                    member(&rule, "tags"),
                    &json!([]),
                    "case {case:?}: expected the served removal to drop the key, got {rule}"
                );
            }
            other => panic!("case {case:?}: {other} is not one of this service's rule mutations"),
        }
    }
}
