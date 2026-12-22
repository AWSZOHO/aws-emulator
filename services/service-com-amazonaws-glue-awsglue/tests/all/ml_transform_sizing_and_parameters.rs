// SPDX-License-Identifier: CC0-1.0

//! How a machine learning transform is SIZED, and how an update tunes the parameters it is
//! defined by.
//!
//! RULE 1: `MaxCapacity` and the worker configuration are the two mutually exclusive ways of
//! sizing a transform ("MaxCapacity is a mutually exclusive option with NumberOfWorkers and
//! WorkerType", `CreateMLTransform$MaxCapacity`), and with workers in force the DPU figure "is
//! set automatically and becomes read-only" — the service's own accounting. So a transform sized
//! by workers reports NO `MaxCapacity` member at all, whichever write sized it, and one sized in
//! DPUs reports the figure and no worker member: what a read reports can always be sent back to
//! a write.
//!
//! RULE 2: "Call this operation to tune the algorithm parameters" (`UpdateMLTransform`): the
//! `Parameters` an update carries are a PATCH over the stored ones — each find-matches parameter
//! the request states replaces its stored counterpart and each one it omits keeps the stored
//! value — and the column the algorithm identifies rows by is immutable, so an update naming a
//! different one is refused with the operation's modelled `InvalidInputException` and writes
//! nothing.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler. The create helpers, the role and the
//! transform type are the ones [`crate::ml_transforms`] already defines.
//!
//! The rows differ along what the rules generalise over: for the sizing, which capacity members
//! the write names, which write names them and which worker type it names (including the one the
//! model publishes no per-worker DPU figure for); for the merge, which find-matches parameters
//! the update carries.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ml_transforms::{create_body, given_transform, listed, TRANSFORM_TYPE};
use crate::wire::{call, emulator, error_code, error_message, ok};

/// What Glue answers an update that would move the column the algorithm identifies rows by.
/// Spelled out rather than read from the service's own constant, which would accept any wording.
const PRIMARY_KEY_REFUSAL: &str = "Cannot change primary key column name";

/// Read one transform back by the id its create minted.
async fn get_transform(router: &MultiServiceRouter, transform_id: &str) -> Value {
    ok(
        router,
        "GetMLTransform",
        &json!({ "TransformId": transform_id }),
    )
    .await
}

/// The `Parameters` a create states for a find-matches transform.
fn parameters(find_matches: Value) -> Value {
    json!({
        "Parameters": {
            "TransformType": TRANSFORM_TYPE,
            "FindMatchesParameters": find_matches,
        },
    })
}

/// A transform sized by workers reports its workers and no DPU figure, whichever write sized it;
/// one sized in DPUs reports the figure and no workers.
#[tokio::test]
async fn the_two_sizings_of_a_transform_are_reported_one_at_a_time() {
    let router = emulator();

    // (case, the capacity members the create states, the capacity members the update states,
    //  whether the transform ends up sized by workers)
    let rows: &[(&str, Value, Value, bool)] = &[
        (
            "a worker type and a count on the create",
            json!({ "WorkerType": "G.1X", "NumberOfWorkers": 3 }),
            Value::Null,
            true,
        ),
        (
            "one worker of the largest type the model publishes",
            json!({ "WorkerType": "G.8X", "NumberOfWorkers": 1 }),
            Value::Null,
            true,
        ),
        (
            // `Standard` is the one worker type the model publishes no per-worker DPU figure
            // for, and it is sized the same way: by its workers alone.
            "the worker type with no published DPU figure",
            json!({ "WorkerType": "Standard", "NumberOfWorkers": 2 }),
            Value::Null,
            true,
        ),
        (
            "a worker count with no worker type",
            json!({ "NumberOfWorkers": 7 }),
            Value::Null,
            true,
        ),
        (
            "a DPU figure the create states",
            json!({ "MaxCapacity": 48.0 }),
            Value::Null,
            false,
        ),
        (
            "no capacity member at all, so the documented default",
            Value::Null,
            Value::Null,
            false,
        ),
        (
            "an update that moves a DPU-sized transform onto workers",
            json!({ "MaxCapacity": 48.0 }),
            json!({ "WorkerType": "G.2X", "NumberOfWorkers": 4 }),
            true,
        ),
        (
            // With workers in force the figure "becomes read-only", so a figure sent against
            // them moves nothing.
            "an update sending a DPU figure against a worker-sized transform",
            json!({ "WorkerType": "G.4X", "NumberOfWorkers": 2 }),
            json!({ "MaxCapacity": 99.0 }),
            true,
        ),
        (
            "an update that restates the DPU figure of a DPU-sized transform",
            json!({ "MaxCapacity": 12.0 }),
            json!({ "MaxCapacity": 24.0 }),
            false,
        ),
    ];

    for (index, (case, created, updated, worker_sized)) in rows.iter().enumerate() {
        let id = given_transform(&router, &format!("sized-{index}"), created.clone()).await;
        if let Some(members) = updated.as_object() {
            let mut body = json!({ "TransformId": &id });
            for (member, value) in members {
                body[member] = value.clone();
            }
            ok(&router, "UpdateMLTransform", &body).await;
        }

        let read = get_transform(&router, &id).await;
        if *worker_sized {
            assert!(
                read.get("MaxCapacity").is_none(),
                "case {case:?}: a worker-sized transform reports no MaxCapacity, got {read}"
            );
            assert!(
                read.get("NumberOfWorkers").is_some(),
                "case {case:?}: the worker count the write stated must be reported, got {read}"
            );
        } else {
            assert!(
                read.get("MaxCapacity").and_then(Value::as_f64).is_some(),
                "case {case:?}: a DPU-sized transform reports its figure, got {read}"
            );
            assert!(
                read.get("WorkerType").is_none() && read.get("NumberOfWorkers").is_none(),
                "case {case:?}: a DPU-sized transform reports no worker member, got {read}"
            );
        }

        // One record, one projection: the listing reports the transform the single read does.
        let page = ok(&router, "GetMLTransforms", &json!({})).await;
        let entry = listed(&page)
            .into_iter()
            .find(|transform| transform["TransformId"].as_str() == Some(id.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: {id} must be listed, got {page}"));
        assert_eq!(
            entry, read,
            "case {case:?}: the listing and the single read must report one transform"
        );
    }
}

/// A read of a worker-sized transform can be sent straight back to a write: it carries no
/// `MaxCapacity`, which beside a worker member is what the create refuses.
#[tokio::test]
async fn a_worker_sized_read_round_trips_into_a_create() {
    let router = emulator();
    let id = given_transform(
        &router,
        "round-tripped",
        json!({ "WorkerType": "G.1X", "NumberOfWorkers": 3 }),
    )
    .await;
    let read = get_transform(&router, &id).await;

    let mut sizing = json!({});
    for member in ["MaxCapacity", "WorkerType", "NumberOfWorkers"] {
        if let Some(value) = read.get(member) {
            sizing[member] = value.clone();
        }
    }
    let again = ok(
        &router,
        "CreateMLTransform",
        &create_body("round-tripped-again", sizing.clone()),
    )
    .await;
    assert!(
        again.get("TransformId").and_then(Value::as_str).is_some(),
        "case a worker-sized read: the sizing {sizing} it reports must be acceptable to a \
         create, got {again}"
    );
}

/// An update tunes the find-matches parameters it names and keeps every parameter it omits.
#[tokio::test]
async fn an_update_merges_the_find_matches_parameters_it_states() {
    let router = emulator();

    // The parameters the transform is created with: a key column and one tradeoff.
    let created = json!({
        "PrimaryKeyColumnName": "visit_id",
        "AccuracyCostTradeoff": 0.25,
    });

    // (case, the find-matches parameters the update states, the parameters the read must report)
    let rows: &[(&str, Value, Value)] = &[
        (
            "one tradeoff the create did not state",
            json!({ "PrecisionRecallTradeoff": 0.75 }),
            json!({
                "PrimaryKeyColumnName": "visit_id",
                "AccuracyCostTradeoff": 0.25,
                "PrecisionRecallTradeoff": 0.75,
            }),
        ),
        (
            "one tradeoff added and the stored one replaced",
            json!({ "PrecisionRecallTradeoff": 0.75, "AccuracyCostTradeoff": 0.5 }),
            json!({
                "PrimaryKeyColumnName": "visit_id",
                "AccuracyCostTradeoff": 0.5,
                "PrecisionRecallTradeoff": 0.75,
            }),
        ),
        (
            "the labels flag alone",
            json!({ "EnforceProvidedLabels": true }),
            json!({
                "PrimaryKeyColumnName": "visit_id",
                "AccuracyCostTradeoff": 0.25,
                "EnforceProvidedLabels": true,
            }),
        ),
        (
            "the key column restated beside a tradeoff",
            json!({ "PrimaryKeyColumnName": "visit_id", "PrecisionRecallTradeoff": 0.5 }),
            json!({
                "PrimaryKeyColumnName": "visit_id",
                "AccuracyCostTradeoff": 0.25,
                "PrecisionRecallTradeoff": 0.5,
            }),
        ),
        (
            "find-matches parameters carrying nothing",
            json!({}),
            json!({ "PrimaryKeyColumnName": "visit_id", "AccuracyCostTradeoff": 0.25 }),
        ),
    ];

    for (index, (case, update, expected)) in rows.iter().enumerate() {
        let id = given_transform(
            &router,
            &format!("merged-{index}"),
            parameters(created.clone()),
        )
        .await;
        ok(
            &router,
            "UpdateMLTransform",
            &json!({
                "TransformId": &id,
                "Parameters": {
                    "TransformType": TRANSFORM_TYPE,
                    "FindMatchesParameters": update,
                },
            }),
        )
        .await;

        let read = get_transform(&router, &id).await;
        let reported = read
            .pointer("/Parameters/FindMatchesParameters")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the read must report the parameters, got {read}"));
        assert_eq!(
            &reported, expected,
            "case {case:?}: expected the merged parameters {expected}, got {reported}"
        );
        assert_eq!(
            read.pointer("/Parameters/TransformType").and_then(Value::as_str),
            Some(TRANSFORM_TYPE),
            "case {case:?}: the transform type must still be reported, got {read}"
        );
    }
}

/// An update stating `Parameters` with no find-matches parameters at all tunes nothing: the
/// stored parameters stand.
#[tokio::test]
async fn an_update_stating_no_find_matches_parameters_tunes_nothing() {
    let router = emulator();
    let id = given_transform(
        &router,
        "untuned",
        parameters(json!({ "PrimaryKeyColumnName": "visit_id", "AccuracyCostTradeoff": 0.25 })),
    )
    .await;
    let before = get_transform(&router, &id).await;

    ok(
        &router,
        "UpdateMLTransform",
        &json!({
            "TransformId": &id,
            "Parameters": { "TransformType": TRANSFORM_TYPE },
        }),
    )
    .await;

    let after = get_transform(&router, &id).await;
    assert_eq!(
        after.get("Parameters"),
        before.get("Parameters"),
        "case no find-matches parameters: the stored parameters must stand, got {after}"
    );
}

/// The column the algorithm identifies rows by cannot be moved: an update naming another one is
/// refused and writes none of its members.
#[tokio::test]
async fn an_update_naming_another_primary_key_column_is_refused() {
    let router = emulator();

    // The rows differ along the column the update names: another column of the same table, one
    // differing only in case, and one differing only by a suffix.
    for (index, column) in ["customer_id", "VISIT_ID", "visit_id_v2"]
        .into_iter()
        .enumerate()
    {
        let case = format!("a key column of {column:?}");
        let id = given_transform(
            &router,
            &format!("immutable-{index}"),
            parameters(json!({ "PrimaryKeyColumnName": "visit_id", "AccuracyCostTradeoff": 0.25 })),
        )
        .await;
        let before = get_transform(&router, &id).await;

        let (status, answer) = call(
            &router,
            "UpdateMLTransform",
            &json!({
                "TransformId": &id,
                "Description": "the update that must not land",
                "Parameters": {
                    "TransformType": TRANSFORM_TYPE,
                    "FindMatchesParameters": {
                        "PrimaryKeyColumnName": column,
                        "PrecisionRecallTradeoff": 0.5,
                    },
                },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the update must be refused with 400, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {}",
            error_code(&answer)
        );
        assert_eq!(
            error_message(&answer),
            PRIMARY_KEY_REFUSAL,
            "case {case:?}: expected {PRIMARY_KEY_REFUSAL:?}, got {:?}",
            error_message(&answer)
        );

        let after = get_transform(&router, &id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused update must write none of its members"
        );
    }
}
