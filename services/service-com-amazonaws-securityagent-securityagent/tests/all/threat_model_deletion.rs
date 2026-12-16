// SPDX-License-Identifier: CC0-1.0

//! What `BatchDeleteThreatModels` REMOVES, end to end over the wire: the threat model
//! records an agent space holds.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against
//! a handler that answers a canned body: a deletion counts only once the batch read of the
//! deleted id stops resolving it and every id beside it still does.
//!
//! The rules this suite owns:
//!
//! * a batch delete answers every DISTINCT requested id in exactly one place — an id the
//!   named agent space holds under `deleted`, every other id (one no create minted, one
//!   naming a threat model of ANOTHER space, the empty id) under `failed` with the
//!   service's own reason — in the order it was asked for, with both lists present on every
//!   answer;
//! * a deleted id is dropped from the one record every threat model operation shares, so
//!   the batch read no longer resolves it, a second delete of it fails as an id nothing
//!   holds, and no other threat model of that space or of a neighbouring one is touched;
//! * a delete addressed to an agent space the account does not hold is refused with the
//!   service's own error and removes nothing.
//!
//! Each case asserts its rule over a TABLE of inputs: the rows differ along how many ids
//! the request carries, how many of them resolve, how often each is repeated, which space
//! they belong to and in which order they are asked for; the records they delete are
//! themselves seeded across the three input paths a stored threat model may name (see
//! [`analysable_inputs`]), so no row rests on one form of configuration.

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::{
    AGENT_SPACE_NOT_FOUND, THREAT_MODEL_NOT_FOUND,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{call, emulator, failures, member, ok, resolved_ids, strings};

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// `CreateAgentSpace` listing [`LISTED_ROLE`], as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({
            "name": name,
            "awsResources": {"iamRoles": [LISTED_ROLE]},
        }),
        name,
    )
    .await;
    member(&created, "agentSpaceId")
        .unwrap_or_else(|| panic!("case {name:?}: CreateAgentSpace returned no agentSpaceId"))
}

/// The request fragment a seeded threat model names something to ANALYSE with: a threat
/// model is analysed over the documents and the code it is pointed at, so a configuration
/// naming none of `scopeDocs`, `assets.sourceCode` or `assets.integratedRepositories` is
/// refused rather than stored (that rule, and the sentence it is refused with, belong to
/// the `threat_model_analysable_inputs` suite). A seed for THIS suite must therefore name
/// one of the three, and `nth` rotates through them so no row of this suite rests on a
/// single form — nor on a configuration carrying only asset lists the analysis does not
/// read, which is what a stored threat model may NOT be.
fn analysable_inputs(nth: usize, title: &str) -> Value {
    match nth % 3 {
        0 => json!({"scopeDocs": [{"s3Location": format!("s3://sec-agent/{title}-scope.md")}]}),
        1 => json!({"assets": {
            "endpoints": [{"uri": format!("https://{title}.example.com")}],
            "sourceCode": [{"s3Location": format!("s3://sec-agent/{title}.zip")}],
        }}),
        _ => json!({"assets": {"integratedRepositories": [{
            "integrationId": "int-1",
            "providerResourceId": format!("repo-{title}"),
        }]}}),
    }
}

/// One stored threat model in `agent_space_id`, as the id the create minted.
///
/// The configuration names material the analysis READS — source code, an integrated
/// repository or the scoped documents, picked by `nth` (see [`analysable_inputs`]) — because
/// a threat model that names none of those three has nothing to analyse and is refused
/// rather than stored (`tests/all/threat_model_analysable_inputs.rs` owns that rule). This
/// suite is about what a delete REMOVES, so its fixtures are configurations the service
/// stores.
async fn create_threat_model(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    title: &str,
    nth: usize,
) -> String {
    let mut request = analysable_inputs(nth, title);
    request["agentSpaceId"] = json!(agent_space_id);
    request["title"] = json!(title);
    request["serviceRole"] = json!(LISTED_ROLE);
    let created = ok(router, "CreateThreatModel", &request, title).await;
    member(&created, "threatModelId")
        .unwrap_or_else(|| panic!("case {title:?}: CreateThreatModel returned no threatModelId"))
}

/// The whole 200 payload of a `BatchDeleteThreatModels` over `ids` in `agent_space_id`.
async fn batch_delete(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    ids: &[String],
    case: &str,
) -> Value {
    ok(
        router,
        "BatchDeleteThreatModels",
        &json!({"agentSpaceId": agent_space_id, "threatModelIds": ids}),
        case,
    )
    .await
}

/// The whole 200 payload of a `BatchGetThreatModels` over `ids` in `agent_space_id`.
async fn batch_get(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    ids: &[String],
    case: &str,
) -> Value {
    ok(
        router,
        "BatchGetThreatModels",
        &json!({"agentSpaceId": agent_space_id, "threatModelIds": ids}),
        case,
    )
    .await
}

/// The ids a `BatchGetThreatModels` payload resolved, read off the records it reported
/// (`crate::support::resolved_ids` over this operation's list and id member).
fn resolved(payload: &Value, case: &str) -> Vec<String> {
    resolved_ids(payload, "threatModels", "threatModelId", case)
}

/// The `(threatModelId, reason)` pairs a `failed` list reports, in order
/// (`crate::support::failures` over this operation's id member).
fn failed_pairs(payload: &Value, case: &str) -> Vec<(String, String)> {
    failures(payload, "threatModelId", case)
}

/// RULE: a batch delete answers every DISTINCT requested id in exactly one place — an id
/// the named agent space holds under `deleted`, every other id under `failed` with the
/// service's own reason for a threat model it cannot resolve — in the order it was asked
/// for, and what it reports as deleted is dropped from the store every threat model
/// operation shares, while every id beside it is left alone.
#[tokio::test]
async fn a_batch_delete_removes_exactly_the_ids_the_named_space_holds() {
    // Each row names how many threat models the space under delete holds, and then, by
    // index into those ids, which of them the request asks to delete and how often, beside
    // the ids that resolve to nothing: an id no create minted, the id of a threat model of
    // ANOTHER agent space, and the empty id.
    //
    // `Held(i)` is the i-th threat model of the space; `Neighbour` the neighbouring space's
    // one; `Unknown(s)` an id nothing minted.
    enum Asked {
        Held(usize),
        Neighbour,
        Unknown(&'static str),
    }
    use Asked::{Held, Neighbour, Unknown};

    let rows: Vec<(&str, usize, Vec<Asked>)> = vec![
        ("one held id", 1, vec![Held(0)]),
        ("no id at all", 2, vec![]),
        ("every id the space holds", 3, vec![Held(0), Held(1), Held(2)]),
        (
            "some held, some not, interleaved",
            3,
            vec![
                Held(1),
                Unknown("tm-00000000-0000-4000-8000-000000000000"),
                Held(0),
            ],
        ),
        (
            "a held id repeated three times",
            2,
            vec![Held(0), Held(0), Held(0)],
        ),
        (
            "an unresolved id repeated beside a held one",
            2,
            vec![Unknown("not-an-identifier"), Unknown("not-an-identifier"), Held(1)],
        ),
        (
            "a threat model of the neighbouring space",
            2,
            vec![Neighbour, Held(0)],
        ),
        ("the empty id alone", 1, vec![Unknown("")]),
        (
            "ids of no resource class at all",
            1,
            vec![
                Unknown("as-00000000-0000-4000-8000-000000000000"),
                Unknown("модель"),
                Unknown("   "),
            ],
        ),
    ];

    for (case, held_count, asked) in rows {
        // A fresh emulator per row, so each row's store holds exactly what the row seeds.
        let router = emulator();
        let here = create_agent_space(&router, "threat-deletes-here").await;
        let elsewhere = create_agent_space(&router, "threat-deletes-elsewhere").await;
        let mut held = Vec::new();
        for index in 0..held_count {
            held.push(create_threat_model(&router, &here, &format!("model-{index}"), index).await);
        }
        let neighbour =
            create_threat_model(&router, &elsewhere, "neighbour-model", held_count).await;

        let requested: Vec<String> = asked
            .iter()
            .map(|entry| match entry {
                Held(index) => held[*index].clone(),
                Neighbour => neighbour.clone(),
                Unknown(id) => (*id).to_string(),
            })
            .collect();

        // What the rule says the answer is: each DISTINCT id once, in the order of its
        // first mention, under `deleted` when this space holds it and under `failed`
        // otherwise.
        let mut expected_deleted: Vec<String> = Vec::new();
        let mut expected_failed: Vec<String> = Vec::new();
        for id in &requested {
            if expected_deleted.contains(id) || expected_failed.contains(id) {
                continue;
            }
            if held.contains(id) {
                expected_deleted.push(id.clone());
            } else {
                expected_failed.push(id.clone());
            }
        }

        let payload = batch_delete(&router, &here, &requested, case).await;
        assert_eq!(
            strings(&payload, "deleted", case),
            expected_deleted,
            "case {case:?}: expected {expected_deleted:?} to be reported deleted, got {payload}"
        );
        assert_eq!(
            failed_pairs(&payload, case),
            expected_failed
                .iter()
                .map(|id| (id.clone(), THREAT_MODEL_NOT_FOUND.to_string()))
                .collect::<Vec<_>>(),
            "case {case:?}: expected {expected_failed:?} to fail as ids nothing holds, \
             got {payload}"
        );

        // The records reported deleted are gone from the store every threat model
        // operation shares, and the ones the request did not name are untouched.
        let survivors: Vec<String> = held
            .iter()
            .filter(|id| !expected_deleted.contains(id))
            .cloned()
            .collect();
        // The read asks for every seeded id in creation order, so it answers in that
        // order: the records that survive under `threatModels`, the deleted ones under
        // `notFound`.
        let gone: Vec<String> = held
            .iter()
            .filter(|id| expected_deleted.contains(id))
            .cloned()
            .collect();
        let after = batch_get(&router, &here, &held, case).await;
        assert_eq!(
            resolved(&after, case),
            survivors,
            "case {case:?}: expected only {survivors:?} to survive the delete, got {after}"
        );
        assert_eq!(
            strings(&after, "notFound", case),
            gone,
            "case {case:?}: expected the deleted ids to resolve to nothing, got {after}"
        );

        // A second delete of the same ids deletes nothing: each one now names no record,
        // so it is reported as a failure rather than deleted twice.
        let again = batch_delete(&router, &here, &requested, case).await;
        assert_eq!(
            strings(&again, "deleted", case),
            Vec::<String>::new(),
            "case {case:?}: expected a repeat delete to delete nothing, got {again}"
        );
        assert_eq!(
            failed_pairs(&again, case).len(),
            expected_deleted.len() + expected_failed.len(),
            "case {case:?}: expected every distinct id to fail on the repeat, got {again}"
        );

        // A threat model is reachable only through the space that holds it, so the
        // neighbouring space's record survives a delete addressed to this one — even the
        // row that named that record's id.
        let neighbours = batch_get(
            &router,
            &elsewhere,
            std::slice::from_ref(&neighbour),
            case,
        )
        .await;
        assert_eq!(
            resolved(&neighbours, case),
            vec![neighbour.clone()],
            "case {case:?}: expected the neighbouring space to keep its own threat model, \
             got {neighbours}"
        );
    }
}

/// RULE: threat models are deleted FROM an agent space, so a request naming a space the
/// account does not hold — and one naming no space at all — is refused with the service's
/// own error rather than answered as a delete, and removes nothing.
#[tokio::test]
async fn a_delete_naming_no_agent_space_is_refused_and_removes_nothing() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-delete-refusals").await;
    let mut held = Vec::new();
    for index in 0..3 {
        held.push(
            create_threat_model(&router, &agent_space_id, &format!("kept-{index}"), index).await,
        );
    }

    // The rows differ along the form of the `agentSpaceId` at fault and how many ids the
    // refused request carries beside it.
    let refusals: Vec<(&str, Value, u16, &str, &str)> = vec![
        (
            "an agentSpaceId no create minted",
            json!({
                "agentSpaceId": "as-00000000-0000-4000-8000-000000000000",
                "threatModelIds": held,
            }),
            404,
            "ResourceNotFoundException",
            AGENT_SPACE_NOT_FOUND,
        ),
        (
            "an agentSpaceId of no resource class",
            json!({"agentSpaceId": "nope", "threatModelIds": [held[0]]}),
            404,
            "ResourceNotFoundException",
            AGENT_SPACE_NOT_FOUND,
        ),
        (
            "a threat model id used as the agentSpaceId",
            json!({"agentSpaceId": held[1], "threatModelIds": held}),
            404,
            "ResourceNotFoundException",
            AGENT_SPACE_NOT_FOUND,
        ),
        (
            "the empty agentSpaceId",
            json!({"agentSpaceId": "", "threatModelIds": held}),
            400,
            "ValidationException",
            "agentSpaceId",
        ),
        (
            "the empty agentSpaceId with no id at all",
            json!({"agentSpaceId": "", "threatModelIds": []}),
            400,
            "ValidationException",
            "agentSpaceId",
        ),
    ];

    for (case, request, status, code, expectation) in refusals {
        let answer = call(&router, "BatchDeleteThreatModels", &request).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected a {status} refusal, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, code,
            "case {case:?}: expected the {code} error code, got {:?} with {}",
            answer.error_code, answer.body
        );
        let message = member(&answer.body, "message").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the refusal carries no message: {}",
                answer.body
            )
        });
        assert!(
            message.contains(expectation),
            "case {case:?}: expected the refusal to state {expectation:?}, got {message:?}"
        );
    }

    // Nothing was removed by any refused request: the space still resolves every record it
    // held, in full.
    let after = batch_get(&router, &agent_space_id, &held, "after the refusals").await;
    assert_eq!(
        resolved(&after, "after the refusals"),
        held,
        "expected the refused deletes to remove nothing, got {after}"
    );
}
