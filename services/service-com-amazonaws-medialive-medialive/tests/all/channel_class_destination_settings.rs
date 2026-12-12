// SPDX-License-Identifier: CC0-1.0

//! The DESTINATIONS a class change leaves on a channel, end to end over the restJson1 wire.
//!
//! Every test drives the service the way a client does — through
//! `MultiServiceRouter::dispatch` with real HTTP requests — so what is asserted is the
//! emulator's wire behaviour, not an internal function's return value.
//!
//! The rule: a destination's per-encoder `Settings` is "one destination for each redundant
//! encoder", so the destinations a `UpdateChannelClass` would LEAVE on the channel — the ones
//! its request names, or the stored ones when it names none — carry exactly one settings
//! entry per pipeline of the class it names ("A standard channel has two encoding pipelines
//! and a single pipeline channel only has one"). A change whose destinations do not is
//! refused with the operation's modelled `BadRequestException` (400) BEFORE anything is
//! written, so the channel keeps its class, its state and its destinations; one whose
//! destinations do is applied, and every settings entry it named is stored and read back.
//!
//! `crate::channel_class_update` is the suite about what else the class change writes; this
//! one is about the destinations it is checked against, which is the same rule
//! `CreateChannel` and `UpdateChannel` write that list under
//! (`crate::channel_configuration_validation`, `crate::cross_field_refusals`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::{describe, described_once_in};
use crate::wire::{call, error_code, error_message, medialive};

/// `UpdateChannelClass` as a client sends it: the class, and the destinations the request
/// names (or none at all).
async fn update_class(
    router: &MultiServiceRouter,
    id: &str,
    class: &str,
    destinations: Option<Value>,
) -> (u16, Value) {
    let mut body = json!({ "channelClass": class });
    if let Some(destinations) = destinations {
        body["destinations"] = destinations;
    }
    call(
        router,
        "PUT",
        &format!("/prod/channels/{id}/channelClass"),
        Some(body),
    )
    .await
}

/// One channel created with `destinations` under `class` and settled into the `IDLE` a class
/// change is accepted from, answering its id.
async fn idle_channel(
    router: &MultiServiceRouter,
    case: &str,
    class: &str,
    destinations: Value,
) -> String {
    let request = crate::support::resolved_channel_body(
        router,
        json!({
            "name": format!("class-{case}"),
            "channelClass": class,
            "destinations": destinations,
        }),
    )
    .await;
    let (status, created) = call(router, "POST", "/prod/channels", Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateChannel: expected 201, got {status}: {created}"
    );
    let id = created["channel"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // The create's transient state is the clock's: poll for the settled one rather than
    // waiting a fixed span.
    described_once_in(router, case, &id, "IDLE").await;
    id
}

/// The one destination a single-pipeline channel starts from: one per-encoder settings entry,
/// which is what its one pipeline sends through.
fn one_settings_entry(id: &str) -> Value {
    json!([{ "id": id, "settings": [{ "url": "s3://bucket/primary/out" }] }])
}

/// One row of the refusal table: the case, the class the channel is created with and its
/// destinations, the class the change names and the destinations it names, and the
/// destination its refusal names beside the count that class requires.
type RefusedChange = (
    &'static str,
    &'static str,
    Value,
    &'static str,
    Option<Value>,
    &'static str,
    usize,
);

/// Rule: a class change whose resulting destinations do not carry one per-encoder settings
/// entry per pipeline of the class it names is refused with 400 `BadRequestException`, whose
/// message is the fixed sentence of that refusal class with the count the class requires and
/// the offending destination's own `Id` in it — and the channel keeps everything it had: its
/// class, its state, its destinations and the one egress endpoint per pipeline of the class
/// it still has.
///
/// The rows differ along how the destinations fall short of the class: the recorded upgrade
/// whose destination names one URL, the upgrade that names no destinations at all (so the
/// stored one is what the channel would be left with), an upgrade whose SECOND destination is
/// the short one, an upgrade naming three entries where two pipelines need two, and the
/// downgrade whose destination carries one entry too many for the single pipeline it would
/// leave.
#[tokio::test]
async fn a_class_change_whose_destinations_cannot_feed_its_pipelines_is_refused() {
    // (case, the class the channel is created with, its destinations, the class the change
    //  names, the destinations the change names, the destination its refusal names, the
    //  count that class requires)
    let table: [RefusedChange; 5] = [
        (
            "the recorded upgrade, one url for two pipelines",
            "SINGLE_PIPELINE",
            one_settings_entry("vault"),
            "STANDARD",
            Some(one_settings_entry("vault")),
            "vault",
            2,
        ),
        (
            "an upgrade naming no destinations at all",
            "SINGLE_PIPELINE",
            one_settings_entry("stored"),
            "STANDARD",
            None,
            "stored",
            2,
        ),
        (
            "an upgrade whose second destination is short",
            "SINGLE_PIPELINE",
            one_settings_entry("first"),
            "STANDARD",
            Some(json!([
                {
                    "id": "first",
                    "settings": [{ "url": "s3://bucket/a" }, { "url": "s3://bucket/b" }],
                },
                { "id": "second", "settings": [{ "url": "s3://bucket/c" }] },
            ])),
            "second",
            2,
        ),
        (
            "an upgrade naming one entry more than the pipelines",
            "SINGLE_PIPELINE",
            one_settings_entry("crowded"),
            "STANDARD",
            Some(json!([{
                "id": "crowded",
                "settings": [
                    { "url": "s3://bucket/a" },
                    { "url": "s3://bucket/b" },
                    { "url": "s3://bucket/c" },
                ],
            }])),
            "crowded",
            2,
        ),
        (
            "a downgrade keeping both urls",
            "STANDARD",
            json!([{
                "id": "redundant",
                "settings": [{ "url": "s3://bucket/a" }, { "url": "s3://bucket/b" }],
            }]),
            "SINGLE_PIPELINE",
            None,
            "redundant",
            1,
        ),
    ];

    for (case, created_class, created_destinations, class, named, offending, required) in table {
        let router = medialive();
        let id = idle_channel(&router, case, created_class, created_destinations).await;
        let (status, before) = describe(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeChannel before the refusal: got {status}: {before}"
        );

        let (status, refusal) = update_class(&router, &id, class, named).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the change to be refused, got {status}: {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            "BadRequestException",
            "case {case:?}: expected the modelled client error, got {refusal}"
        );
        let expected =
            format!("Exactly {required} destinations settings required for destination {offending}");
        assert_eq!(
            error_message(&refusal),
            expected,
            "case {case:?}: expected the refusal {expected:?}, got {:?}",
            error_message(&refusal)
        );

        // NOTHING was written: the channel is the one the describe above reported, through
        // every read of it.
        let (status, after) = describe(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeChannel after the refusal: got {status}: {after}"
        );
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused change to write nothing, got {after}"
        );
        assert_eq!(
            after["state"],
            json!("IDLE"),
            "case {case:?}: expected the channel to stay stopped, got {:?}",
            after["state"]
        );
        assert_eq!(
            after["channelClass"],
            json!(created_class),
            "case {case:?}: expected the channel to keep its class, got {:?}",
            after["channelClass"]
        );
        // One egress endpoint per pipeline of the class it STILL has: the refused change
        // provisioned nothing.
        let pipelines = if created_class == "SINGLE_PIPELINE" { 1 } else { 2 };
        assert_eq!(
            after["egressEndpoints"].as_array().map(Vec::len),
            Some(pipelines),
            "case {case:?}: expected {pipelines} egress endpoint(s), got {:?}",
            after["egressEndpoints"]
        );
    }
}

/// Rule: a class change whose destinations DO carry one per-encoder settings entry per
/// pipeline of the class it names is applied: it answers 200 with the updated channel, and
/// every settings entry it named is stored — read back through the describe and through the
/// delete, which answer the same channel object.
///
/// The rows differ along the direction of the change and along the destinations it carries:
/// the upgrade to the two-pipeline class with both urls (the recorded case), the downgrade
/// that names the one url its single pipeline sends through, an upgrade carrying two
/// destinations, and a destination that declares NO per-encoder settings at all — which
/// declares no standard output, so the per-pipeline count says nothing about it.
#[tokio::test]
async fn a_class_change_whose_destinations_feed_its_pipelines_is_applied() {
    // (case, the class the channel is created with, its destinations, the class the change
    //  names, the destinations it names, the pipelines the channel then has)
    let table: [(&str, &str, Value, &str, Value, usize); 4] = [
        (
            "the recorded upgrade, one url per pipeline",
            "SINGLE_PIPELINE",
            one_settings_entry("vault"),
            "STANDARD",
            json!([{
                "id": "vault",
                "settings": [
                    { "url": "s3://bucket/primary/out" },
                    { "url": "s3://bucket/secondary/out" },
                ],
            }]),
            2,
        ),
        (
            "the downgrade to one url",
            "STANDARD",
            json!([{
                "id": "redundant",
                "settings": [{ "url": "s3://bucket/a" }, { "url": "s3://bucket/b" }],
            }]),
            "SINGLE_PIPELINE",
            json!([{ "id": "redundant", "settings": [{ "url": "s3://bucket/a" }] }]),
            1,
        ),
        (
            "an upgrade carrying two destinations",
            "SINGLE_PIPELINE",
            one_settings_entry("first"),
            "STANDARD",
            json!([
                {
                    "id": "first",
                    "settings": [{ "url": "s3://bucket/a" }, { "url": "s3://bucket/b" }],
                },
                {
                    "id": "second",
                    "settings": [{ "url": "s3://bucket/c" }, { "url": "s3://bucket/d" }],
                },
            ]),
            2,
        ),
        (
            "an upgrade whose destination declares no per-encoder settings",
            "SINGLE_PIPELINE",
            one_settings_entry("primary"),
            "STANDARD",
            json!([{ "id": "media-package" }]),
            2,
        ),
    ];

    for (case, created_class, created_destinations, class, named, pipelines) in table {
        let router = medialive();
        let id = idle_channel(&router, case, created_class, created_destinations).await;

        let (status, answered) = update_class(&router, &id, class, Some(named.clone())).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the change to be applied, got {status}: {answered}"
        );
        // The destinations the service STORES are the named ones completed, through the one
        // helper that says what the service completes.
        let expected = crate::support::stored_channel_member("destinations", &named);
        assert_eq!(
            answered["channel"]["destinations"], expected,
            "case {case:?}: expected the answered destinations {expected}, got {:?}",
            answered["channel"]
        );
        assert_eq!(
            answered["channel"]["channelClass"],
            json!(class),
            "case {case:?}: expected the new class on the answer, got {:?}",
            answered["channel"]
        );

        // Round trip: the entries are STORED, not just answered — and the change's
        // transient state settles back into the `IDLE` it started from.
        let settled = described_once_in(&router, case, &id, "IDLE").await;
        assert_eq!(
            settled["destinations"], expected,
            "case {case:?}: expected the stored destinations {expected}, got {settled}"
        );
        assert_eq!(
            settled["channelClass"],
            json!(class),
            "case {case:?}: expected the stored class, got {:?}",
            settled["channelClass"]
        );
        assert_eq!(
            settled["egressEndpoints"].as_array().map(Vec::len),
            Some(pipelines),
            "case {case:?}: expected one egress endpoint per pipeline ({pipelines}), got {:?}",
            settled["egressEndpoints"]
        );

        // The delete answers the same channel object, so it reports the same destinations.
        let (status, deleted) = call(&router, "DELETE", &format!("/prod/channels/{id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteChannel: expected 200, got {status}: {deleted}"
        );
        assert_eq!(
            deleted["destinations"], expected,
            "case {case:?}: expected the deleted channel's destinations {expected}, got \
             {deleted}"
        );
    }
}
