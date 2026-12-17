// SPDX-License-Identifier: CC0-1.0

//! What a batch delete reports for an entry that names NO revision this account holds.
//!
//! The rule under test: `DeleteTaskDefinitions` is a partial-success batch API — its output
//! carries `taskDefinitions` ("The list of deleted task definitions") beside `failures` ("Any
//! failures associated with the call") — so an entry that resolves to no stored revision is a
//! failure OF THAT ENTRY rather than a refusal of the request, and the entry names the
//! revision AS THE REQUEST SPELLED IT: a revision that does not exist has no stored ARN to be
//! named by, and the identifier the caller sent is the only value it can match the entry back
//! to. The reason is fixed text naming the three parts of a revision's address
//! (`DeleteTaskDefinitionsRequest$taskDefinitions`: "The family and revision
//! (`family:revision`) or full Amazon Resource Name (ARN) of the task definition to delete").
//!
//! The rows span what the rule generalises over: WHICH way an entry fails to resolve (a
//! revision number the family never minted, a revision of a family nothing registered, a
//! revision past the family's own count) and WHICH form the request spelled it in (the
//! `family:revision` short form and the full ARN), each carried beside an entry the same call
//! DOES delete — so every row proves the delete went through and the failure was reported
//! beside it rather than instead of it. The same call's deletable entry also pins the other
//! half of the member: a revision the call really deleted is reported under the ARN the stored
//! revision carries.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, so nothing reaches into the state struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, service, string, ACCOUNT, SIGNED_REGION};
use crate::task_lifecycle::container;

/// The image every revision here starts from; irrelevant to the rule, so one value.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The family whose revisions this suite deletes.
const FAMILY: &str = "unresolvedrevisions";

/// A family nothing ever registered.
const ABSENT_FAMILY: &str = "unresolvednofamily";

/// The whole sentence an entry that resolves to no revision earns: fixed text naming the parts
/// of a revision's address and nothing of the request.
const DOES_NOT_EXIST: &str = "The specified task definition does not exist. Specify a valid \
                              account, family, revision and try again.";

/// The ARN a revision of `family` carries.
fn definition_arn(family: &str, revision: i64) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:task-definition/{family}:{revision}")
}

/// Register one revision of `FAMILY` and deregister it, so a delete may act on it: "You must
/// deregister a task definition revision before you delete it."
async fn deletable_revision(router: &MultiServiceRouter, slot: i64, case: &str) -> String {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "containerDefinitions": [container(&format!("app{slot}"), IMAGE)],
        }),
        case,
    )
    .await;
    let reference = format!("{FAMILY}:{slot}");
    ok(
        router,
        "DeregisterTaskDefinition",
        json!({ "taskDefinition": reference }),
        case,
    )
    .await;
    reference
}

/// The `(arn, reason)` pairs one delete reported as failures.
fn failures(body: &Value, case: &str) -> Vec<(String, String)> {
    list(body, "failures", case)
        .iter()
        .map(|failure| {
            (
                string(failure, "arn", case),
                string(failure, "reason", case),
            )
        })
        .collect()
}

/// RULE: an entry that resolves to no revision is reported in `failures` under the identifier
/// the request carried, beside the revisions the same call did delete.
#[tokio::test]
async fn an_entry_that_resolves_to_no_revision_is_echoed_as_the_request_spelled_it() {
    let router = service();
    let setup = "setup";

    // (case, the unresolvable entry as the request spells it). The rows differ along the way
    // the entry fails to resolve and the form it is spelled in.
    let rows: Vec<(&str, String)> = vec![
        (
            "a revision number the family never minted, in the short form",
            format!("{FAMILY}:900"),
        ),
        (
            "the same revision as a full ARN",
            definition_arn(FAMILY, 901),
        ),
        (
            "a revision of a family nothing registered, in the short form",
            format!("{ABSENT_FAMILY}:1"),
        ),
        (
            "a revision of a family nothing registered, as a full ARN",
            definition_arn(ABSENT_FAMILY, 7),
        ),
        (
            "the revision one past the family's own count",
            format!("{FAMILY}:99"),
        ),
    ];

    for (index, (case, unresolvable)) in rows.iter().enumerate() {
        // Every row carries a deletable entry of its own, so the failure is reported BESIDE a
        // deletion that went through.
        let deletable = deletable_revision(&router, index as i64 + 1, setup).await;
        let body = ok(
            &router,
            "DeleteTaskDefinitions",
            json!({ "taskDefinitions": [unresolvable, &deletable] }),
            case,
        )
        .await;

        assert_eq!(
            failures(&body, case),
            vec![(unresolvable.clone(), DOES_NOT_EXIST.to_string())],
            "case {case:?}: expected the entry echoed as the request spelled it, got {body}"
        );
        let deleted: Vec<String> = list(&body, "taskDefinitions", case)
            .iter()
            .map(|definition| string(definition, "taskDefinitionArn", case))
            .collect();
        assert_eq!(
            deleted,
            vec![definition_arn(FAMILY, index as i64 + 1)],
            "case {case:?}: expected the deregistered entry to be deleted anyway, got {body}"
        );
    }
}

/// RULE, over a WHOLE batch: every unresolvable entry of one call earns an entry of its own,
/// in the order the request listed them, and an entry named twice is reported once.
#[tokio::test]
async fn every_unresolvable_entry_of_one_call_is_reported_once() {
    let router = service();
    let case = "a batch of unresolvable entries beside one that deletes";
    let deletable = deletable_revision(&router, 1, case).await;

    let unresolvable = [
        format!("{FAMILY}:2"),
        format!("{FAMILY}:3"),
        definition_arn(FAMILY, 4),
        format!("{ABSENT_FAMILY}:5"),
    ];
    let mut references: Vec<String> = unresolvable.to_vec();
    // The SAME entry twice names one revision, so it fails once.
    references.push(unresolvable[0].clone());
    references.push(deletable.clone());

    let body = ok(
        &router,
        "DeleteTaskDefinitions",
        json!({ "taskDefinitions": references }),
        case,
    )
    .await;

    let expected: Vec<(String, String)> = unresolvable
        .iter()
        .map(|reference| (reference.clone(), DOES_NOT_EXIST.to_string()))
        .collect();
    assert_eq!(
        failures(&body, case),
        expected,
        "case {case:?}: expected one entry per unresolvable identifier, in request order, got \
         {body}"
    );
    assert_eq!(
        list(&body, "taskDefinitions", case).len(),
        1,
        "case {case:?}: expected the one deletable entry to be deleted, got {body}"
    );
}
