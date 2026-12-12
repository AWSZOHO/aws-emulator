// SPDX-License-Identifier: CC0-1.0

//! `StopChannel` on a channel that has ALREADY stopped, end to end over the restJson1 wire.
//!
//! Every test drives the service the way a client does — through
//! `MultiServiceRouter::dispatch` with real HTTP requests — so what is asserted is the
//! emulator's wire behaviour, not an internal function's return value.
//!
//! The rule: a stop asks for the stopped state, so a channel that is already in it is
//! ACCEPTED and reported exactly as it stands — stopping a stopped channel is not a
//! conflict, which is what makes "ensure stopped" pre-steps and retried teardowns work. The
//! conflict a stop reports belongs to a channel it can neither act on nor have reached
//! (`crate::channel_lifecycle` is the suite about those states), and `crate::batch_stop`
//! covers the batch form's per-entry outcomes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::{describe, described_once_in};
use crate::wire::{call, error_code, medialive};

/// Every member a recorded channel projection carries, so an accepted no-op is asserted to
/// answer the channel OBJECT and not an empty 200
/// (`smithy_query(query="operation", operation="StopChannel")` is the member list; the
/// maintenance window beside it is the flat member the recorded wire carries, which
/// `crate::channel_body_wire_members` pins).
const PROJECTED_MEMBERS: [&str; 17] = [
    "arn",
    "channelClass",
    "channelSecurityGroups",
    "destinations",
    "egressEndpoints",
    "encoderSettings",
    "id",
    "inputAttachments",
    "inputSpecification",
    "logLevel",
    "maintenance",
    "maintenanceWindow",
    "name",
    "pipelineDetails",
    "pipelinesRunningCount",
    "state",
    "tags",
];

/// One created channel of `class`, answering its id.
async fn channel(router: &MultiServiceRouter, name: &str, class: Option<&str>) -> String {
    let mut request = json!({
        "name": name,
        "inputSpecification": { "codec": "AVC", "resolution": "HD", "maximumBitrate": "MAX_10_MBPS" },
        "roleArn": "arn:aws:iam::000000000000:role/MediaLiveAccessRole",
        "tags": { "team": "video" },
    });
    if let Some(class) = class {
        request["channelClass"] = json!(class);
        // A destination carries one per-encoder settings entry per pipeline of the
        // channel's class ("one destination for each redundant encoder").
        let settings = if class == "SINGLE_PIPELINE" {
            json!([{ "url": "rtmp://a" }])
        } else {
            json!([{ "url": "rtmp://a" }, { "url": "rtmp://b" }])
        };
        request["destinations"] = json!([{ "id": "primary", "settings": settings }]);
    }
    let request = crate::support::resolved_channel_body(router, request).await;
    let (status, created) = call(router, "POST", "/prod/channels", Some(request)).await;
    assert_eq!(
        status, 201,
        "setup: CreateChannel: expected 201, got {status}: {created}"
    );
    created["channel"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// `StopChannel` as a client calls it.
async fn stop(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "POST", &format!("/prod/channels/{id}/stop"), None).await
}

/// The answer of one accepted stop of an already-stopped channel: 200, the whole channel
/// projection, `State` IDLE, no pipeline running — and the same channel a describe reports,
/// because the accepted no-op wrote nothing.
async fn assert_accepted_no_op(router: &MultiServiceRouter, case: &str, id: &str) {
    let (status, stopped) = stop(router, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a stop of a stopped channel to be accepted, got {status}: \
         {stopped}"
    );
    assert_eq!(
        stopped["state"],
        json!("IDLE"),
        "case {case:?}: expected the channel to stay IDLE, got {stopped}"
    );
    assert_eq!(
        stopped["pipelinesRunningCount"],
        json!(0),
        "case {case:?}: expected no pipeline running on a stopped channel, got {stopped}"
    );
    for member in PROJECTED_MEMBERS {
        assert!(
            stopped.get(member).is_some(),
            "case {case:?}: expected the accepted stop to answer the channel's {member}, got \
             {stopped}"
        );
    }
    let (status, described) = describe(router, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeChannel: expected 200, got {status}: {described}"
    );
    assert_eq!(
        stopped, described,
        "case {case:?}: expected the accepted stop to answer the channel the store holds, got \
         {stopped}"
    );
}

/// Rule: a stop of a channel that has already stopped is accepted and answers the channel's
/// own projection with `State` IDLE and `PipelinesRunningCount` 0, whatever put the channel
/// in that state and however many times it is asked for.
///
/// The rows differ along how the channel reached the stopped state and along its class: a
/// channel that has only ever been created (both classes and the defaulted one), and one that
/// was started and stopped — the teardown path, where the second stop is the retry a client
/// sends.
#[tokio::test]
async fn a_stop_of_a_stopped_channel_is_accepted_and_changes_nothing() {
    // (case, the ChannelClass the create names, whether to run the channel first)
    let table: [(&str, Option<&str>, bool); 4] = [
        ("a created single-pipeline channel", Some("SINGLE_PIPELINE"), false),
        ("a created standard channel", Some("STANDARD"), false),
        ("a created channel of the defaulted class", None, false),
        ("a channel that was started and stopped", Some("SINGLE_PIPELINE"), true),
    ];

    for (case, class, run) in table {
        let router = medialive();
        let id = channel(&router, &format!("stopped-{case}"), class).await;
        // The create's transient state is the clock's: poll for the stopped state rather
        // than waiting a fixed span.
        described_once_in(&router, case, &id, "IDLE").await;

        if run {
            let (status, started) =
                call(&router, "POST", &format!("/prod/channels/{id}/start"), None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: StartChannel: expected 200, got {status}: {started}"
            );
            described_once_in(&router, case, &id, "RUNNING").await;
            let (status, stopping) = stop(&router, &id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: StopChannel: expected 200, got {status}: {stopping}"
            );
            assert_eq!(
                stopping["state"],
                json!("STOPPING"),
                "case {case:?}: expected the stop of a running channel to report the transient \
                 STOPPING, got {stopping}"
            );
            described_once_in(&router, case, &id, "IDLE").await;
        }

        // The stop of the stopped channel, and the retry of it: both accepted, both
        // answering the same channel.
        assert_accepted_no_op(&router, case, &id).await;
        assert_accepted_no_op(&router, case, &id).await;

        // The accepted no-op started no transition: the channel is still stopped, and a
        // delete — which only a stopped channel takes — is accepted straight after it.
        let (status, deleted) = call(&router, "DELETE", &format!("/prod/channels/{id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the teardown's delete to be accepted, got {status}: \
             {deleted}"
        );
    }
}

/// Rule: the accepted no-op is the STOPPED state alone — a channel a stop can neither act on
/// nor have reached is still the modelled `ConflictException` (409), and nothing about it
/// moves.
///
/// The rows are the non-stopped states this slice can put a channel in other than the
/// `RUNNING` a stop acts from: one still being created, and one already stopping.
#[tokio::test]
async fn a_stop_of_a_channel_that_is_neither_running_nor_stopped_is_still_a_conflict() {
    // (case, the state the channel is in when the second stop arrives)
    let table: [(&str, &str); 2] = [
        ("while still creating", "CREATING"),
        ("while already stopping", "STOPPING"),
    ];

    for (case, state) in table {
        let router = medialive();
        let id = channel(&router, &format!("conflicting-{case}"), None).await;
        if state == "STOPPING" {
            described_once_in(&router, case, &id, "IDLE").await;
            let (status, started) =
                call(&router, "POST", &format!("/prod/channels/{id}/start"), None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: StartChannel: expected 200, got {status}: {started}"
            );
            described_once_in(&router, case, &id, "RUNNING").await;
            let (status, stopping) = stop(&router, &id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the first stop must be accepted, got {status}: {stopping}"
            );
        }

        let (status, observed) = describe(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeChannel: expected 200, got {status}: {observed}"
        );
        assert_eq!(
            observed["state"],
            json!(state),
            "case {case:?}: the test did not reach {state}, it reached {:?}",
            observed["state"]
        );

        let (status, refusal) = stop(&router, &id).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected a stop of a {state} channel to be refused, got {status}: \
             {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            "ConflictException",
            "case {case:?}: expected ConflictException, got {refusal}"
        );
        assert_eq!(
            refusal["message"],
            json!(format!(
                "Channel {id} is in state {state} and can only be stopped from RUNNING"
            )),
            "case {case:?}: expected the refusal to name the channel and its state, got \
             {refusal}"
        );
    }
}

/// Rule: the batch form follows the single-resource stop, so a channel that has already
/// stopped is reported in `Successful` — as it stands — beside the running channel the same
/// call stops.
#[tokio::test]
async fn the_batch_form_accepts_a_stopped_channel_too() {
    let router = medialive();
    let case = "a stopped channel beside a running one";
    let stopped_id = channel(&router, "batch-stopped", Some("SINGLE_PIPELINE")).await;
    let running_id = channel(&router, "batch-running", Some("SINGLE_PIPELINE")).await;
    described_once_in(&router, case, &stopped_id, "IDLE").await;
    described_once_in(&router, case, &running_id, "IDLE").await;
    let (status, started) = call(
        &router,
        "POST",
        &format!("/prod/channels/{running_id}/start"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartChannel: expected 200, got {status}: {started}"
    );
    described_once_in(&router, case, &running_id, "RUNNING").await;

    let (status, answered) = call(
        &router,
        "POST",
        "/prod/batch/stop",
        Some(json!({ "channelIds": [stopped_id.clone(), running_id.clone()] })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: BatchStop: expected 200, got {status}: {answered}"
    );
    assert_eq!(
        answered["failed"],
        json!([]),
        "case {case:?}: expected no refused entry, got {answered}"
    );
    let successful = answered["successful"].as_array().cloned().unwrap_or_default();
    let reported: Vec<(&str, &str)> = successful
        .iter()
        .map(|entry| {
            (
                entry["id"].as_str().unwrap_or_default(),
                entry["state"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        reported,
        vec![
            (stopped_id.as_str(), "IDLE"),
            (running_id.as_str(), "STOPPING"),
        ],
        "case {case:?}: expected the stopped channel reported as it stands and the running \
         one moved into STOPPING, got {answered}"
    );
}
