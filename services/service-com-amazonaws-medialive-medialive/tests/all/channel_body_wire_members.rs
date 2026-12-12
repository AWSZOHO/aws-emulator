// SPDX-License-Identifier: CC0-1.0

//! What a MediaLive CHANNEL BODY carries beside the members a request supplied, end to end
//! over the restJson1 wire.
//!
//! Every test drives the service the way a client does — through
//! `MultiServiceRouter::dispatch` with real HTTP requests — so what is asserted is the
//! emulator's wire behaviour, not an internal function's return value.
//!
//! Three rules, each read through EVERY operation whose body is the channel object — the
//! create's `$.channel`, the describe and the delete:
//!
//! 1. the COLLECTION members of an attachment's `InputSettings` are present lists, empty
//!    where the request named no entry, like every other collection of a stored channel
//!    configuration (`crate::channel_projection_completeness` is the suite about that rule
//!    over the configuration's other shapes);
//! 2. the channel's `inputSpecification` carries the `sliceMode` member the recorded wire
//!    carries beside the three the model declares on `InputSpecification`;
//! 3. the flat `maintenanceWindow` member is ONE token of the channel's own selected window,
//!    `<DAY>_<HHMM>` (`crate::channel_maintenance_and_egress` pins which members a channel
//!    body carries at all, and `crate::channel_maintenance_window_per_channel` that the
//!    window reported belongs to the channel it was read from).
//!
//! The rows of each table differ along what the rule generalises over — which settings the
//! request names, which members the specification carries, and which day and hour the window
//! falls on — and the recorded case is ONE row of each.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::{describe, described_once_in};
use crate::wire::{call, medialive};

/// The slice mode a channel's input specification reports, as the crate states it, so this
/// suite and the rewrite cannot drift apart over the value.
use service_com_amazonaws_medialive_medialive::service::served_channel_members::MULTI_SLICE;

/// One created channel, answered as the create reported it.
async fn create(router: &MultiServiceRouter, body: Value) -> Value {
    let body = crate::support::resolved_channel_body(router, body).await;
    let (status, response) = call(router, "POST", "/prod/channels", Some(body)).await;
    assert_eq!(
        status, 201,
        "CreateChannel: expected 201, got {status}: {response}"
    );
    response["channel"].clone()
}

/// The three bodies that ARE the channel object, in the order a client reads them: the
/// create's `$.channel`, a describe of the settled channel, and the delete's own body.
///
/// Each is labelled with the operation that answered it, so every assertion names the read
/// it failed on.
async fn every_channel_body(
    router: &MultiServiceRouter,
    case: &str,
    created: &Value,
) -> Vec<(&'static str, Value)> {
    let id = created["id"].as_str().unwrap_or_default().to_string();
    // A delete is taken only once the create has settled, so reach IDLE by polling for it
    // rather than by waiting a fixed span.
    let idle = described_once_in(router, case, &id, "IDLE").await;
    let (status, deleted) = call(router, "DELETE", &format!("/prod/channels/{id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteChannel: expected 200, got {status}: {deleted}"
    );
    vec![
        ("CreateChannel", created.clone()),
        ("DescribeChannel", idle),
        ("DeleteChannel", deleted),
    ]
}

/// The first input attachment one channel body reports.
fn attachment(body: &Value) -> &Value {
    &body["inputAttachments"][0]
}

/// Rule: a channel is stored as the service COMPLETES it, so the collection members of an
/// attachment's `InputSettings` — `AudioSelectors` ("Used to select the audio stream to
/// decode for inputs that have multiple available") and `CaptionSelectors` ("Used to select
/// the caption input to use for inputs that have multiple available") — are present lists on
/// every channel body: the entries the request named, or the EMPTY list where it named none.
/// A client iterating either walks a collection instead of a null one.
///
/// The rows differ along which of the two the request named, and along what else the settings
/// carry: neither selector, each one alone (the recorded case names only the audio side), both,
/// several entries, and settings that name only a non-collection member, which is reported as
/// it was submitted beside the two completed lists.
#[tokio::test]
async fn an_attachments_input_settings_report_their_selectors_as_lists() {
    // (case, the `inputSettings` the request names, the audioSelectors it must report, the
    //  captionSelectors it must report)
    let table: [(&str, Value, Value, Value); 6] = [
        ("settings naming neither selector", json!({}), json!([]), json!([])),
        (
            "the audio selectors alone",
            json!({ "audioSelectors": [{ "name": "english" }] }),
            json!([{ "name": "english" }]),
            json!([]),
        ),
        (
            "the caption selectors alone",
            json!({ "captionSelectors": [{ "name": "eng-608" }] }),
            json!([]),
            json!([{ "name": "eng-608" }]),
        ),
        (
            "both selectors",
            json!({
                "audioSelectors": [{ "name": "english" }],
                "captionSelectors": [{ "name": "eng-608", "languageCode": "eng" }],
            }),
            json!([{ "name": "english" }]),
            json!([{ "name": "eng-608", "languageCode": "eng" }]),
        ),
        (
            "several entries on each side",
            json!({
                "audioSelectors": [{ "name": "english" }, { "name": "spanish" }],
                "captionSelectors": [
                    { "name": "eng-608" },
                    { "name": "spa-608" },
                    { "name": "fra-608" },
                ],
            }),
            json!([{ "name": "english" }, { "name": "spanish" }]),
            json!([
                { "name": "eng-608" },
                { "name": "spa-608" },
                { "name": "fra-608" },
            ]),
        ),
        (
            "settings naming only a member that is no collection",
            json!({ "deblockFilter": "ENABLED", "filterStrength": 3 }),
            json!([]),
            json!([]),
        ),
    ];

    for (case, settings, audio, captions) in table {
        let router = medialive();
        let created = create(
            &router,
            json!({
                "name": format!("settings-{case}"),
                "inputAttachments": [{
                    "inputAttachmentName": "ingest",
                    "inputSettings": settings.clone(),
                }],
            }),
        )
        .await;

        for (read, body) in every_channel_body(&router, case, &created).await {
            let reported = attachment(&body)["inputSettings"].clone();
            assert_eq!(
                reported["audioSelectors"], audio,
                "case {case:?}: {read}: expected audioSelectors {audio}, got {reported}"
            );
            assert_eq!(
                reported["captionSelectors"], captions,
                "case {case:?}: {read}: expected captionSelectors {captions}, got {reported}"
            );
            // Every other member of the settings is the one the request submitted: the
            // completion fills collections in, it rewrites nothing.
            for (member, value) in settings.as_object().into_iter().flatten() {
                if member == "audioSelectors" || member == "captionSelectors" {
                    continue;
                }
                assert_eq!(
                    &reported[member], value,
                    "case {case:?}: {read}: expected {member} as submitted ({value}), got \
                     {reported}"
                );
            }
        }
    }
}

/// Rule: an attachment that names NO `InputSettings` reports none — the completion fills the
/// collections of the settings a channel reports, and invents no settings object for an
/// attachment that declares one nowhere.
#[tokio::test]
async fn an_attachment_with_no_input_settings_reports_none() {
    let router = medialive();
    let case = "no input settings at all";
    let created = create(
        &router,
        json!({
            "name": "settings-absent",
            "inputAttachments": [{ "inputAttachmentName": "ingest" }],
        }),
    )
    .await;

    for (read, body) in every_channel_body(&router, case, &created).await {
        assert!(
            attachment(&body).get("inputSettings").is_none(),
            "case {case:?}: {read}: expected no inputSettings member, got {}",
            attachment(&body)
        );
        // The attachment's own collection is still completed, which is what makes the
        // assertion above about the SETTINGS and not about the attachment.
        assert_eq!(
            attachment(&body)["logicalInterfaceNames"],
            json!([]),
            "case {case:?}: {read}: expected the attachment's own list completed, got {}",
            attachment(&body)
        );
    }
}

/// Rule: a channel body's `inputSpecification` carries the `sliceMode` member the recorded
/// wire carries beside the three the model declares on `InputSpecification` (Codec,
/// MaximumBitrate, Resolution), and those three report exactly what the request named. A
/// channel whose request named no input specification reports none at all, so nothing is
/// invented to carry the member.
///
/// The rows differ along which of the modelled members the request names and along their
/// values — entries of `InputCodec` (MPEG2 | AVC | HEVC | JPEGXS), `InputResolution` (SD | HD
/// | UHD) and `InputMaximumBitrate` (MAX_10_MBPS | MAX_20_MBPS | MAX_50_MBPS) the issue did
/// not cite included — plus the row that names no specification.
#[tokio::test]
async fn the_input_specification_reports_its_slice_mode() {
    // (case, the `inputSpecification` the request names)
    let table: [(&str, Option<Value>); 5] = [
        (
            "every modelled member",
            Some(json!({
                "codec": "AVC",
                "resolution": "HD",
                "maximumBitrate": "MAX_10_MBPS",
            })),
        ),
        (
            "another value of each member",
            Some(json!({
                "codec": "HEVC",
                "resolution": "UHD",
                "maximumBitrate": "MAX_50_MBPS",
            })),
        ),
        ("the codec alone", Some(json!({ "codec": "MPEG2" }))),
        ("an empty specification", Some(json!({}))),
        ("no specification at all", None),
    ];

    for (case, specification) in table {
        let router = medialive();
        let mut request = json!({ "name": format!("specification-{case}") });
        if let Some(specification) = specification.clone() {
            request["inputSpecification"] = specification;
        }
        let created = create(&router, request).await;

        for (read, body) in every_channel_body(&router, case, &created).await {
            match specification.as_ref() {
                Some(named) => {
                    assert_eq!(
                        body["inputSpecification"]["sliceMode"],
                        json!(MULTI_SLICE),
                        "case {case:?}: {read}: expected the slice mode on the wire, got {:?}",
                        body["inputSpecification"]
                    );
                    for (member, value) in named.as_object().into_iter().flatten() {
                        assert_eq!(
                            &body["inputSpecification"][member], value,
                            "case {case:?}: {read}: expected {member} as submitted ({value}), \
                             got {:?}",
                            body["inputSpecification"]
                        );
                    }
                }
                None => assert!(
                    body.get("inputSpecification").is_none(),
                    "case {case:?}: {read}: expected no inputSpecification member, got {:?}",
                    body["inputSpecification"]
                ),
            }
        }
    }
}

/// Rule: the flat `maintenanceWindow` member a channel body carries is ONE TOKEN of the
/// window that channel's own maintenance settings select — the day name, an underscore, and
/// the 24-hour clock reading of the start time with no separator in it — so a scheduler
/// parsing the member reads the day and the hour the `maintenance` sub-structure reports.
///
/// The rows differ along which members the create chooses and along the day and the hour:
/// every `MaintenanceDay` value (`smithy_query(query="shape", shape="MaintenanceDay")`:
/// MONDAY | TUESDAY | WEDNESDAY | THURSDAY | FRIDAY | SATURDAY | SUNDAY), both published
/// bounds of the hour (`00:00` and `23:00`), the recorded Tuesday 07:00 window, and the
/// channel whose window the request leaves the service to select.
#[tokio::test]
async fn the_maintenance_window_is_one_token_of_the_selected_window() {
    // (case, the maintenance the request names, the token the body must carry — `None`
    //  where the request pins no window, which is read off the channel's own settings)
    let table: [(&str, Option<Value>, Option<&str>); 7] = [
        (
            "the recorded Tuesday window",
            Some(json!({ "maintenanceDay": "TUESDAY", "maintenanceStartTime": "07:00" })),
            Some("TUESDAY_0700"),
        ),
        (
            "the first hour of the day",
            Some(json!({ "maintenanceDay": "MONDAY", "maintenanceStartTime": "00:00" })),
            Some("MONDAY_0000"),
        ),
        (
            "the last hour of the day",
            Some(json!({ "maintenanceDay": "SUNDAY", "maintenanceStartTime": "23:00" })),
            Some("SUNDAY_2300"),
        ),
        (
            "an afternoon hour",
            Some(json!({ "maintenanceDay": "WEDNESDAY", "maintenanceStartTime": "16:00" })),
            Some("WEDNESDAY_1600"),
        ),
        (
            "a Saturday morning",
            Some(json!({ "maintenanceDay": "SATURDAY", "maintenanceStartTime": "09:00" })),
            Some("SATURDAY_0900"),
        ),
        (
            "the day alone, the hour left to the service",
            Some(json!({ "maintenanceDay": "FRIDAY" })),
            None,
        ),
        ("no maintenance member at all", None, None),
    ];

    for (case, requested, expected) in table {
        let router = medialive();
        let mut request = json!({ "name": format!("window-{case}") });
        if let Some(requested) = requested {
            request["maintenance"] = requested;
        }
        let created = create(&router, request).await;

        for (read, body) in every_channel_body(&router, case, &created).await {
            let window = body["maintenanceWindow"].as_str().unwrap_or_default();
            // Whatever the request pinned, the token is the channel's OWN settings: the day
            // it reports, an underscore, and its start time with the separator dropped.
            let settings = &body["maintenance"];
            let day = settings["maintenanceDay"].as_str().unwrap_or_default();
            let start = settings["maintenanceStartTime"].as_str().unwrap_or_default();
            let token = format!("{day}_{}", start.replace(':', ""));
            assert_eq!(
                window, token,
                "case {case:?}: {read}: expected the token of the channel's own settings \
                 {settings} ({token:?}), got {:?}",
                body["maintenanceWindow"]
            );
            if let Some(expected) = expected {
                assert_eq!(
                    window, expected,
                    "case {case:?}: {read}: expected the window the request chose \
                     ({expected:?}), got {:?}",
                    body["maintenanceWindow"]
                );
            }
            // The token's own shape, stated without the day and hour above: one day name,
            // one underscore, four digits of clock reading and nothing else.
            let (named_day, reading) = window
                .split_once('_')
                .unwrap_or_else(|| panic!("case {case:?}: {read}: expected a token with a \
                                           separator, got {window:?}"));
            assert!(
                !named_day.is_empty()
                    && named_day.chars().all(|letter| letter.is_ascii_uppercase()),
                "case {case:?}: {read}: expected the day half to be a day name, got {window:?}"
            );
            assert!(
                reading.len() == 4 && reading.chars().all(|digit| digit.is_ascii_digit()),
                "case {case:?}: {read}: expected the time half to be four digits of a \
                 24-hour clock reading, got {window:?}"
            );
        }
    }
}

/// Rule: the three members above belong to the CHANNEL, so every channel-shaped body of one
/// channel reports them alike — a channel read through a describe cannot differ from the
/// create that made it, from the update paths that answer the same object, or from the delete.
#[tokio::test]
async fn every_channel_shaped_body_of_one_channel_reports_the_same_members() {
    let router = medialive();
    let case = "one channel through every body";
    let created = create(
        &router,
        json!({
            "name": "every-body",
            "maintenance": { "maintenanceDay": "THURSDAY", "maintenanceStartTime": "02:00" },
            "inputSpecification": {
                "codec": "AVC",
                "resolution": "SD",
                "maximumBitrate": "MAX_20_MBPS",
            },
            "inputAttachments": [{
                "inputAttachmentName": "ingest",
                "inputSettings": { "audioSelectors": [{ "name": "english" }] },
            }],
        }),
    )
    .await;
    let id = created["id"].as_str().unwrap_or_default().to_string();

    // The members under test, read off one body.
    let members = |body: &Value| {
        json!({
            "maintenanceWindow": body["maintenanceWindow"],
            "sliceMode": body["inputSpecification"]["sliceMode"],
            "captionSelectors": body["inputAttachments"][0]["inputSettings"]["captionSelectors"],
        })
    };
    let expected = json!({
        "maintenanceWindow": "THURSDAY_0200",
        "sliceMode": MULTI_SLICE,
        "captionSelectors": [],
    });
    assert_eq!(
        members(&created), expected,
        "case {case:?}: CreateChannel: expected {expected}, got {created}"
    );

    let idle = described_once_in(&router, case, &id, "IDLE").await;
    assert_eq!(
        members(&idle), expected,
        "case {case:?}: DescribeChannel: expected {expected}, got {idle}"
    );

    // An update answers the same channel object, so it reports the same members.
    let (status, updated) = call(
        &router,
        "PUT",
        &format!("/prod/channels/{id}"),
        Some(json!({ "name": "every-body-renamed" })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateChannel: expected 200, got {status}: {updated}"
    );
    assert_eq!(
        members(&updated["channel"]),
        expected,
        "case {case:?}: UpdateChannel: expected {expected}, got {updated}"
    );

    // And so does a start and the stop of the same channel.
    described_once_in(&router, case, &id, "IDLE").await;
    let (status, started) = call(&router, "POST", &format!("/prod/channels/{id}/start"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartChannel: expected 200, got {status}: {started}"
    );
    assert_eq!(
        members(&started), expected,
        "case {case:?}: StartChannel: expected {expected}, got {started}"
    );
    described_once_in(&router, case, &id, "RUNNING").await;
    let (status, stopped) = call(&router, "POST", &format!("/prod/channels/{id}/stop"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StopChannel: expected 200, got {status}: {stopped}"
    );
    assert_eq!(
        members(&stopped), expected,
        "case {case:?}: StopChannel: expected {expected}, got {stopped}"
    );

    // The delete answers the channel object as well.
    described_once_in(&router, case, &id, "IDLE").await;
    let (status, deleted) = call(&router, "DELETE", &format!("/prod/channels/{id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteChannel: expected 200, got {status}: {deleted}"
    );
    assert_eq!(
        members(&deleted), expected,
        "case {case:?}: DeleteChannel: expected {expected}, got {deleted}"
    );
    let (status, described) = describe(&router, &id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeChannel after the delete: expected 200, got {status}: \
         {described}"
    );
    assert_eq!(
        members(&described),
        expected,
        "case {case:?}: DescribeChannel after the delete: expected {expected}, got {described}"
    );
}
