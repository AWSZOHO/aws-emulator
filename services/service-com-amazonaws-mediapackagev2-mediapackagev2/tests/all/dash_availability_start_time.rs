// SPDX-License-Identifier: CC0-1.0

//! The DASH `availabilityStartTime` block a MediaPackageV2 origin endpoint reports.
//!
//! The rule under test, asserted over a SET of inputs rather than over one recorded
//! request: a manifest member the model documents a service-applied default for is
//! materialised ONCE, by the write that stores the manifest, from the submitted value or
//! that default — so every projection of the endpoint (the create response, a later read,
//! an update's response and the read after it) reports the same CONCRETE value, and
//! reports one even when the request named none. On the DASH family that member is
//! `AvailabilityStartTimeConfiguration`, whose create-shape doc states "If you don't
//! specify a value, MediaPackage uses the default availability start time of
//! `2024-01-01T00:00:00Z`"
//! (`smithy_query(query="shape", shape="CreateDashManifestConfiguration")`).
//!
//! Every row differs from the others along what the rule generalises over: whether the
//! request names the member, which instant it names, how many DASH manifests the endpoint
//! carries, and which other manifest families stand beside them (none of which model the
//! member, so each of those reports it absent).

use serde_json::{json, Value};

use crate::channel_lifecycle::{at, Emulator};

/// The instant the service applies to a DASH manifest submitted without the member, as
/// restJson1 carries this member's `Timestamp`: the model puts `@timestampFormat
/// date-time` on `DashAvailabilityStartTimeConfiguration$FixedAvailabilityStartTime`, so
/// it is an ISO-8601 string rather than epoch seconds — the shared correction
/// `service_common::date_time_json` makes at this service's protocol seam, over the members
/// `service::date_time_wire::DATE_TIME_MEMBERS` names (`tests/all/date_time_members.rs`
/// re-derives that list from the model).
const APPLIED_DEFAULT: &str = "2024-01-01T00:00:00Z";

/// The JSON pointer at which the DASH manifest at `index` reports the block's single
/// member — the union models only `FixedAvailabilityStartTime`.
fn pointer(index: usize) -> String {
    format!("/DashManifests/{index}/AvailabilityStartTimeConfiguration/FixedAvailabilityStartTime")
}

/// A channel group and a channel to hang an endpoint off, named for the case index. CMAF
/// is a container type that serves the DASH family.
async fn parent_chain(emulator: &Emulator, index: usize) -> (String, String) {
    let group = format!("asst-group-{index}");
    let channel = format!("asst-channel-{index}");
    let (status, body) = emulator.create_group(&group, json!({})).await;
    assert_eq!(
        status, 200,
        "CreateChannelGroup for {group} answered {status} {body}"
    );
    let (status, body) = emulator
        .create_channel(&group, &channel, json!({"InputType": "CMAF"}))
        .await;
    assert_eq!(
        status, 200,
        "CreateChannel for {channel} answered {status} {body}"
    );
    (group, channel)
}

/// One row: an endpoint configuration a write submits, plus the `(pointer, value)` pairs
/// every projection of the created endpoint must report. `Value::Null` means the
/// projection reports no such member.
struct Case {
    label: &'static str,
    body: fn() -> Value,
    expected: Vec<(String, Value)>,
}

/// The rows. The instants a row NAMES are each inside what the reported union's own doc
/// admits — "must have hourly granularity", "on or after `2024-01-01T00:00:00Z`" and "at
/// least 14 days before the current time" — and one of them is the published lower bound
/// itself, so the table spans the boundary as well as its interior.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a bare DASH manifest: no block named, so the service applies its own",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "DashManifests": [{"ManifestName": "dash"}],
                })
            },
            expected: vec![(pointer(0), json!(APPLIED_DEFAULT))],
        },
        Case {
            label: "the default instant named explicitly, which is the published lower bound",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "DashManifests": [{
                        "ManifestName": "dash",
                        "AvailabilityStartTimeConfiguration": {
                            "FixedAvailabilityStartTime": "2024-01-01T00:00:00Z",
                        },
                    }],
                })
            },
            expected: vec![(pointer(0), json!("2024-01-01T00:00:00Z"))],
        },
        Case {
            label: "an instant of the caller's own, on the hour",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "DashManifests": [{
                        "ManifestName": "dash",
                        "AvailabilityStartTimeConfiguration": {
                            "FixedAvailabilityStartTime": "2024-07-01T13:00:00Z",
                        },
                    }],
                })
            },
            expected: vec![(pointer(0), json!("2024-07-01T13:00:00Z"))],
        },
        Case {
            label: "the block beside the DASH family's other server-applied settings",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "DashManifests": [{
                        "ManifestName": "dash",
                        "ManifestWindowSeconds": 120,
                        "UriPathType": "ROOT",
                        "BandwidthReportingMode": "MAX",
                    }],
                })
            },
            expected: vec![
                (pointer(0), json!(APPLIED_DEFAULT)),
                (
                    "/DashManifests/0/ManifestWindowSeconds".to_string(),
                    json!(120),
                ),
                ("/DashManifests/0/UriPathType".to_string(), json!("ROOT")),
                (
                    "/DashManifests/0/BandwidthReportingMode".to_string(),
                    json!("MAX"),
                ),
            ],
        },
        Case {
            label: "three DASH manifests: one bare, one on the bound, one later",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "DashManifests": [
                        {"ManifestName": "bare"},
                        {
                            "ManifestName": "bound",
                            "AvailabilityStartTimeConfiguration": {
                                "FixedAvailabilityStartTime": "2024-01-01T00:00:00Z",
                            },
                        },
                        {
                            "ManifestName": "later",
                            "AvailabilityStartTimeConfiguration": {
                                "FixedAvailabilityStartTime": "2025-03-05T06:00:00Z",
                            },
                        },
                    ],
                })
            },
            expected: vec![
                (pointer(0), json!(APPLIED_DEFAULT)),
                (pointer(1), json!("2024-01-01T00:00:00Z")),
                (pointer(2), json!("2025-03-05T06:00:00Z")),
            ],
        },
        Case {
            label: "DASH beside the families that do not model the member",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "HlsManifests": [{"ManifestName": "hls"}],
                    "LowLatencyHlsManifests": [{"ManifestName": "ll"}],
                    "DashManifests": [{"ManifestName": "dash"}],
                })
            },
            expected: vec![
                (pointer(0), json!(APPLIED_DEFAULT)),
                (
                    "/HlsManifests/0/AvailabilityStartTimeConfiguration".to_string(),
                    Value::Null,
                ),
                (
                    "/LowLatencyHlsManifests/0/AvailabilityStartTimeConfiguration".to_string(),
                    Value::Null,
                ),
            ],
        },
    ]
}

/// RULE — a DASH manifest configuration reports a CONCRETE `availabilityStartTime` block
/// in every projection of the endpoint: the instant the request named, and the service's
/// own documented default when it named none. An update rewrites the whole configuration,
/// so it materialises the member again.
#[tokio::test]
async fn a_dash_manifest_reports_the_availability_start_time_the_service_applied() {
    let emulator = Emulator::new();

    for (index, case) in cases().into_iter().enumerate() {
        let label = case.label;
        let (group, channel) = parent_chain(&emulator, index).await;
        let endpoint = format!("asst-{index}");

        let (status, created) = emulator
            .create_endpoint(&group, &channel, &endpoint, (case.body)())
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: CreateOriginEndpoint expected 200, got {status} {created}"
        );

        let (status, read) = emulator.get_endpoint(&group, &channel, &endpoint).await;
        assert_eq!(
            status, 200,
            "case {label:?}: GetOriginEndpoint expected 200, got {status} {read}"
        );

        // The same body through the update path: it replaces the whole manifest set, so
        // the member is materialised by that write too.
        let (status, updated) = emulator
            .update_endpoint(&group, &channel, &endpoint, (case.body)(), &[])
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: UpdateOriginEndpoint expected 200, got {status} {updated}"
        );
        let (status, read_after_update) = emulator.get_endpoint(&group, &channel, &endpoint).await;
        assert_eq!(
            status, 200,
            "case {label:?}: GetOriginEndpoint after the update expected 200, got {status} \
             {read_after_update}"
        );

        for (projection, body) in [
            ("CreateOriginEndpoint", &created),
            ("GetOriginEndpoint", &read),
            ("UpdateOriginEndpoint", &updated),
            ("GetOriginEndpoint after the update", &read_after_update),
        ] {
            for (member, expected) in &case.expected {
                let actual = at(body, member);
                assert_eq!(
                    &actual, expected,
                    "case {label:?}: {projection} {member} expected {expected}, got {actual}"
                );
            }
        }
    }
}

/// RULE (the write-side half) — an update that drops the member re-applies the service's
/// own instant rather than leaving the previously stored one or an absent member, and the
/// endpoints under one channel keep their own.
#[tokio::test]
async fn an_update_re_materialises_the_dash_availability_start_time() {
    let emulator = Emulator::new();
    let (group, channel) = parent_chain(&emulator, 100).await;

    // Created with an instant that differs from the service's own, so the default the
    // update re-applies cannot be mistaken for a leftover of the create.
    let named = json!({
        "ContainerType": "CMAF",
        "DashManifests": [{
            "ManifestName": "dash",
            "AvailabilityStartTimeConfiguration": {
                "FixedAvailabilityStartTime": "2024-07-01T13:00:00Z",
            },
        }],
    });
    for endpoint in ["kept", "dropped"] {
        let (status, created) = emulator
            .create_endpoint(&group, &channel, endpoint, named.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {endpoint:?}: CreateOriginEndpoint expected 200, got {status} {created}"
        );
    }

    let (status, updated) = emulator
        .update_endpoint(
            &group,
            &channel,
            "dropped",
            json!({
                "ContainerType": "CMAF",
                "DashManifests": [{"ManifestName": "dash"}],
            }),
            &[],
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"an update naming no block\": expected 200, got {status} {updated}"
    );
    let (_, read) = emulator.get_endpoint(&group, &channel, "dropped").await;
    for (projection, body) in [("UpdateOriginEndpoint", &updated), ("GetOriginEndpoint", &read)] {
        let actual = at(body, &pointer(0));
        assert_eq!(
            actual,
            json!(APPLIED_DEFAULT),
            "case \"an update naming no block\": {projection} expected {APPLIED_DEFAULT}, got \
             {actual}"
        );
    }

    // The other endpoint under the same channel is untouched by that write.
    let (_, kept) = emulator.get_endpoint(&group, &channel, "kept").await;
    let actual = at(&kept, &pointer(0));
    assert_eq!(
        actual,
        json!("2024-07-01T13:00:00Z"),
        "case \"the endpoint the update did not name\": expected the instant it was created \
         with, got {actual}"
    );

    // And the list projection of the channel's endpoints, which reports no manifest
    // configuration at all, is unaffected either way.
    let (status, listed) = emulator.list_endpoints(&group, &channel, "").await;
    assert_eq!(
        status, 200,
        "ListOriginEndpoints expected 200, got {status} {listed}"
    );
    let names = at(&listed, "/Items");
    assert_eq!(
        names.as_array().map(Vec::len),
        Some(2),
        "ListOriginEndpoints expected both endpoints, got {names}"
    );
}
