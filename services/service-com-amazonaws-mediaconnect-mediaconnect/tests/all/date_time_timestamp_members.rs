// SPDX-License-Identifier: CC0-1.0

//! Every instant this service reports, on the wire.
//!
//! THE RULE: a timestamp member whose model declares `@timestampFormat("date-time")` is
//! serialized as an RFC 3339 date-time STRING — never as the epoch-seconds NUMBER the
//! `restJson1` protocol defaults to — and the instant that string names is the one the
//! store holds for the record reporting it.
//!
//! The JSON codec resolves a timestamp's wire form from the MEMBER schema alone and falls
//! back to the protocol's default when that schema reports no format, which is what a
//! schema built from a Smithy model reports; `src/service.rs` supplies the declared form
//! once, at the protocol seam, so every member of every shape is written in it.
//!
//! The rows span what the rule generalises over rather than the one member a client
//! noticed:
//!
//! * every resource of this service that carries a `CreatedAt` / `UpdatedAt` pair — a
//!   source endpoint, a destination endpoint, a router input, a router output and a router
//!   network interface;
//! * each of them through the operation that MINTS it, the operation that READS one back
//!   and the operation that LISTS them, so the full resource and its list projection are
//!   both covered;
//! * the NESTED instants a router input reports, which no `createdAt`/`updatedAt` fix
//!   would reach: the three members of a scheduled maintenance window, and the timestamp of
//!   a source metadata report.
//!
//! WHICH members carry the format is re-derived from this service's own Smithy model rather
//! than written out here, so a member the model adds is covered the day it arrives — and a
//! member the model declares another form on fails this suite instead of being silently
//! rewritten by the protocol seam.
//!
//! Every call travels the whole request path (routing, restJson1 deserialization,
//! constraint validation, handler, serialization) through the harness
//! [`crate::flow_lifecycle::Emulator`], so what these cases assert is what a MediaConnect
//! client reads off the wire. Nothing waits on the wall clock: a change the store OWES is
//! settled in the store, the way the router suites reach a settled state.

use std::time::SystemTime;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};

use service_com_amazonaws_mediaconnect_mediaconnect::ops::types::MaintenanceSchedule;
use service_com_amazonaws_mediaconnect_mediaconnect::state as mc;

use crate::flow_lifecycle::Emulator;
use crate::router_input_restart::{create_body, settle_router_input_in, union, union_member};
use crate::router_network_interfaces::public_configuration;
use crate::router_outputs::minted_network_interface;

/// This service's Smithy model, so the census below is the model's own rather than a copy of
/// it that can drift.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json"
));

/// The wire form a `date-time` member is written in, as the model spells the trait's value.
const DATE_TIME: &str = "date-time";

/// Timestamp members this model is KNOWN to declare `date-time` on, by absolute member id —
/// the `CreatedAt` / `UpdatedAt` of the three resources a client reads them off and of each
/// one's list projection, and the three members of a maintenance window
/// (`smithy_query(query="shape",shape="SourceEndpoint,DestinationEndpoint,RouterInput,\
/// ListedSourceEndpoint,ListedDestinationEndpoint,ListedRouterInput,\
/// WindowMaintenanceSchedule")`).
///
/// Asserted to be a SUBSET of what the walk below finds, so a walk that silently stopped
/// finding members cannot pass for a census.
const KNOWN_DATE_TIME_MEMBERS: &[&str] = &[
    "com.amazonaws.mediaconnect#SourceEndpoint$CreatedAt",
    "com.amazonaws.mediaconnect#SourceEndpoint$UpdatedAt",
    "com.amazonaws.mediaconnect#DestinationEndpoint$CreatedAt",
    "com.amazonaws.mediaconnect#DestinationEndpoint$UpdatedAt",
    "com.amazonaws.mediaconnect#RouterInput$CreatedAt",
    "com.amazonaws.mediaconnect#RouterInput$UpdatedAt",
    "com.amazonaws.mediaconnect#ListedSourceEndpoint$CreatedAt",
    "com.amazonaws.mediaconnect#ListedSourceEndpoint$UpdatedAt",
    "com.amazonaws.mediaconnect#ListedDestinationEndpoint$CreatedAt",
    "com.amazonaws.mediaconnect#ListedDestinationEndpoint$UpdatedAt",
    "com.amazonaws.mediaconnect#ListedRouterInput$CreatedAt",
    "com.amazonaws.mediaconnect#ListedRouterInput$UpdatedAt",
    "com.amazonaws.mediaconnect#WindowMaintenanceSchedule$Start",
    "com.amazonaws.mediaconnect#WindowMaintenanceSchedule$End",
    "com.amazonaws.mediaconnect#WindowMaintenanceSchedule$ScheduledTime",
];

/// The `@timestampFormat` declared on one model node, if it declares one.
fn declared_format(node: &Value) -> Option<String> {
    node["traits"]["smithy.api#timestampFormat"]
        .as_str()
        .map(ToString::to_string)
}

/// Every member of this model that targets a TIMESTAMP shape, as `(absolute member id, the
/// `@timestampFormat` it declares)`.
///
/// Read off the model: a member whose target is the prelude `Timestamp` or a model shape of
/// type `timestamp`, with the format taken from the member itself and, failing that, from
/// the shape it targets — the two places Smithy admits the trait. A list element and a map
/// value count as members too, so a collection OF timestamps is not missed.
fn modelled_timestamp_members() -> Vec<(String, Option<String>)> {
    let model: Value = serde_json::from_str(MODEL).expect("this service's Smithy model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model declares shapes");

    let mut found: Vec<(String, Option<String>)> = Vec::new();
    for (shape_id, shape) in shapes {
        let mut candidates: Vec<(String, &Value)> = shape["members"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, member)| (name.clone(), member))
            .collect();
        for collection in ["member", "value"] {
            if let Some(member) = shape.get(collection).filter(|node| node.is_object()) {
                candidates.push((collection.to_string(), member));
            }
        }

        for (member_name, member) in candidates {
            let Some(target) = member["target"].as_str() else {
                continue;
            };
            let target_shape = shapes.get(target);
            let targets_timestamp = target == "smithy.api#Timestamp"
                || target_shape.is_some_and(|shape| shape["type"] == "timestamp");
            if !targets_timestamp {
                continue;
            }
            let format = declared_format(member).or_else(|| target_shape.and_then(declared_format));
            found.push((format!("{shape_id}${member_name}"), format));
        }
    }
    found
}

/// Whether `text` is an RFC 3339 instant in UTC: `YYYY-MM-DDThh:mm:ss`, an optional
/// fractional-second group, and the `Z` designator.
///
/// Spelled out here, digit group by digit group, rather than run through the library reader
/// the assertion below also uses: the FORM is half of what the rule fixes, and a reader that
/// accepts a shorter or offset-bearing spelling must not hide it.
fn is_rfc3339_utc(text: &str) -> bool {
    let Some(body) = text.strip_suffix('Z') else {
        return false;
    };
    let Some((date, time)) = body.split_once('T') else {
        return false;
    };
    let date: Vec<&str> = date.split('-').collect();
    let [year, month, day] = date.as_slice() else {
        return false;
    };
    if !(digits(year, 4) && digits(month, 2) && digits(day, 2)) {
        return false;
    }
    let (clock, fraction) = match time.split_once('.') {
        Some((clock, fraction)) => (clock, Some(fraction)),
        None => (time, None),
    };
    let clock: Vec<&str> = clock.split(':').collect();
    let [hour, minute, second] = clock.as_slice() else {
        return false;
    };
    if !(digits(hour, 2) && digits(minute, 2) && digits(second, 2)) {
        return false;
    }
    match fraction {
        // The component is optional, but an empty one is not a fraction.
        Some(fraction) => {
            !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
        None => true,
    }
}

/// Whether `text` is exactly `width` ASCII digits.
fn digits(text: &str, width: usize) -> bool {
    text.len() == width && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Assert the member `member` reports `held`, as an RFC 3339 date-time string.
///
/// The instants are compared to the MICROSECOND, the resolution the `date-time` rendering
/// states (RFC 3339 leaves the width of the fractional-second component to the writer, and
/// the library renderer states six digits), while a stored instant carries the host clock's
/// nanoseconds.
///
/// `pub(crate)` because every other suite that reads an instant this service reports reads
/// it through this one reader, so no two suites can disagree about the form.
pub(crate) fn assert_date_time(case: &str, member: &str, value: &Value, held: DateTime) {
    let reported = reported_date_time(case, member, value);
    assert_eq!(
        (reported.secs(), reported.subsec_nanos() / 1_000),
        (held.secs(), held.subsec_nanos() / 1_000),
        "case {case:?}: {member} is the instant the store holds \
         ({}.{:09}), got {value}",
        held.secs(),
        held.subsec_nanos()
    );
}

/// [`assert_date_time`] for an instant the store holds as a [`SystemTime`].
fn assert_date_time_of(case: &str, member: &str, value: &Value, held: SystemTime) {
    assert_date_time(case, member, value, DateTime::from(held));
}

/// The instant `value` reports, refusing anything that is not an RFC 3339 date-time string.
///
/// `pub(crate)` for the same reason as [`assert_date_time`]: the suites that compare two
/// instants this service reported, or bound one against the clock, read both through this.
pub(crate) fn reported_date_time(case: &str, member: &str, value: &Value) -> DateTime {
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {member} is a date-time string, not an epoch number, got {value}"
        )
    });
    assert!(
        is_rfc3339_utc(text),
        "case {case:?}: {member} is an RFC 3339 instant in UTC, got {text:?}"
    );
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} {text:?} is not an instant: {error}")
    })
}

/// The epoch seconds `value` reports, through the one reader [`reported_date_time`] is.
///
/// `pub(crate)` because the suites that only bound an instant (against the clock, or against
/// another instant the same response carried) compare seconds.
pub(crate) fn reported_date_time_seconds(case: &str, member: &str, value: &Value) -> f64 {
    let reported = reported_date_time(case, member, value);
    reported.secs() as f64 + f64::from(reported.subsec_nanos()) / 1e9
}

/// The resources of this service that carry a `CreatedAt` / `UpdatedAt` pair.
#[derive(Clone, Copy, Debug)]
enum Family {
    SourceEndpoint,
    DestinationEndpoint,
    RouterInput,
    RouterOutput,
    RouterNetworkInterface,
}

/// The instants the store holds for the record `arn` addresses, as `(CreatedAt, UpdatedAt)`.
fn stored_instants(emulator: &Emulator, family: Family, arn: &str) -> (SystemTime, SystemTime) {
    let state = emulator
        .engine
        .state::<mc::ComAmazonawsMediaconnectMediaconnectState>();
    let store = state.lock();
    let instants = match family {
        Family::SourceEndpoint => store
            .source_endpoints
            .get(arn)
            .map(|record| (record.created_at, record.updated_at)),
        Family::DestinationEndpoint => store
            .destination_endpoints
            .get(arn)
            .map(|record| (record.created_at, record.updated_at)),
        Family::RouterInput => store
            .router_inputs
            .get(arn)
            .map(|record| (record.created_at, record.updated_at)),
        Family::RouterOutput => store
            .router_outputs
            .get(arn)
            .map(|record| (record.created_at, record.updated_at)),
        Family::RouterNetworkInterface => store
            .router_network_interfaces
            .get(arn)
            .map(|record| (record.created_at, record.updated_at)),
    };
    instants.unwrap_or_else(|| panic!("the store holds the {family:?} {arn} the create minted"))
}

/// One row of [`resource_rows`]: a resource of this service, the request that mints one, and
/// the three answers its instants must be read back from.
struct Row {
    case: &'static str,
    family: Family,
    /// The `@http` URI the create is addressed to.
    create_uri: &'static str,
    create_body: Value,
    /// The member the create and the single read report the resource under.
    resource_key: &'static str,
    /// The single read's URI up to the ARN label.
    read_prefix: &'static str,
    /// The listing's URI and the member it reports its page under.
    list_uri: &'static str,
    list_key: &'static str,
}

/// One row per resource of this service that carries a `CreatedAt` / `UpdatedAt` pair.
///
/// `interface_arn` is a router network interface this account HOLDS, which a router input and
/// a router output ingest on and egress from: the create resolves the one it names against
/// the store, so it is minted over the wire first.
fn resource_rows(interface_arn: &str) -> Vec<Row> {
    vec![
        Row {
            case: "source endpoint",
            family: Family::SourceEndpoint,
            create_uri: "/v1/sourceEndpoint",
            create_body: json!({
                "configuration": union(
                    "Standard",
                    "standard",
                    json!({
                        "name": "instants-source",
                        "sourceNetworkingConfiguration": union(
                            "Public",
                            "public",
                            json!({ "sourceAllowRules": [{ "cidr": "203.0.113.0/24" }] }),
                        ),
                        "protocolConfiguration": union(
                            "Rtp",
                            "rtp",
                            json!({
                                "destinationIngestPort": 5004,
                                "forwardErrorCorrectionState": "DISABLED",
                            }),
                        ),
                    }),
                ),
            }),
            resource_key: "sourceEndpoint",
            read_prefix: "/v1/sourceEndpoint/",
            list_uri: "/v1/sourceEndpoints",
            list_key: "sourceEndpoints",
        },
        Row {
            case: "destination endpoint",
            family: Family::DestinationEndpoint,
            create_uri: "/v1/destinationEndpoint",
            create_body: json!({
                "configuration": union(
                    "Standard",
                    "standard",
                    json!({
                        "name": "instants-destination",
                        "destinationNetworkingConfiguration": union(
                            "Public",
                            "public",
                            json!({ "destinationAllowRules": [{ "cidr": "203.0.113.0/24" }] }),
                        ),
                        "protocolConfiguration": union(
                            "Rtp",
                            "rtp",
                            json!({
                                "destinationAddress": "198.51.100.33",
                                "destinationIngestPort": 5006,
                                "forwardErrorCorrectionState": "DISABLED",
                            }),
                        ),
                    }),
                ),
            }),
            resource_key: "destinationEndpoint",
            read_prefix: "/v1/destinationEndpoint/",
            list_uri: "/v1/destinationEndpoints",
            list_key: "destinationEndpoints",
        },
        Row {
            case: "router input",
            family: Family::RouterInput,
            create_uri: "/v1/routerInput",
            create_body: create_body(
                "instants-input",
                union(
                    "Standard",
                    "standard",
                    json!({
                        "networkInterfaceArn": interface_arn,
                        "protocol": "RTP",
                        "protocolConfiguration": union(
                            "Rtp",
                            "rtp",
                            json!({ "port": 5000, "forwardErrorCorrection": "ENABLED" }),
                        ),
                    }),
                ),
            ),
            resource_key: "routerInput",
            read_prefix: "/v1/routerInput/",
            list_uri: "/v1/routerInputs",
            list_key: "routerInputs",
        },
        Row {
            case: "router output",
            family: Family::RouterOutput,
            create_uri: "/v1/routerOutput",
            create_body: json!({
                "name": "instants-output",
                "configuration": union(
                    "Standard",
                    "standard",
                    json!({
                        "networkInterfaceArn": interface_arn,
                        "protocolConfiguration": union(
                            "Rtp",
                            "rtp",
                            json!({
                                "destinationAddress": "198.51.100.10",
                                "destinationPort": 5008,
                            }),
                        ),
                    }),
                ),
                "maximumBitrate": 20_000_000i64,
                "routingScope": "REGIONAL",
                "tier": "OUTPUT_20",
            }),
            resource_key: "routerOutput",
            read_prefix: "/v1/routerOutput/",
            list_uri: "/v1/routerOutputs",
            list_key: "routerOutputs",
        },
        Row {
            case: "router network interface",
            family: Family::RouterNetworkInterface,
            create_uri: "/v1/routerNetworkInterface",
            create_body: json!({
                "name": "instants-interface",
                "configuration": public_configuration(1),
            }),
            resource_key: "routerNetworkInterface",
            read_prefix: "/v1/routerNetworkInterface/",
            list_uri: "/v1/routerNetworkInterfaces",
            list_key: "routerNetworkInterfaces",
        },
    ]
}

/// The entry of a listing page whose `arn` is `arn`.
fn listed(case: &str, page: &Value, key: &str, arn: &str) -> Value {
    page[key]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing reports its page under {key}: {page}"))
        .iter()
        .find(|entry| entry["arn"].as_str() == Some(arn))
        .unwrap_or_else(|| panic!("case {case:?}: the listing carries the minted {arn}: {page}"))
        .clone()
}

/// Every timestamp member this model declares carries the `date-time` format, which is what
/// makes the STRING form the contract for all of them.
///
/// The census is the model's own, so this fails the day a member declares another form —
/// which is exactly when the protocol seam `src/service.rs` takes, correcting every
/// format-less timestamp member alike, would stop being the right correction.
#[test]
fn every_modelled_timestamp_member_declares_the_date_time_format() {
    let members = modelled_timestamp_members();
    assert!(
        members.len() >= KNOWN_DATE_TIME_MEMBERS.len(),
        "the walk finds at least the known timestamp members, found {}",
        members.len()
    );
    for (id, format) in &members {
        assert_eq!(
            format.as_deref(),
            Some(DATE_TIME),
            "member {id:?}: every timestamp member of this model declares {DATE_TIME:?}, \
             got {format:?}"
        );
    }
    for known in KNOWN_DATE_TIME_MEMBERS {
        assert!(
            members.iter().any(|(id, _)| id == known),
            "the walk finds the known timestamp member {known:?}, found {members:?}"
        );
    }
}

/// Every resource of this service reports its `CreatedAt` and `UpdatedAt` as RFC 3339
/// date-time strings naming the instants the store holds — on the create, on the single read
/// and in the list projection alike.
#[tokio::test]
async fn every_resource_reports_its_instants_as_date_time_strings() {
    let emulator = Emulator::new();
    let interface_arn = minted_network_interface(&emulator, "rni-instants").await;

    for row in resource_rows(&interface_arn) {
        let case = row.case;
        let (status, code, created) = emulator
            .send("POST", row.create_uri, Some(row.create_body.clone()))
            .await;
        assert_eq!(
            (status, code.as_deref()),
            (201, None),
            "case {case:?}: the create expected 201, got {status} {code:?}: {created}"
        );
        let arn = created[row.resource_key]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the minted resource carries its ARN: {created}"))
            .to_string();

        // The create's own answer.
        let (held_created, held_updated) = stored_instants(&emulator, row.family, &arn);
        let minted = &created[row.resource_key];
        assert_date_time_of(case, "create createdAt", &minted["createdAt"], held_created);
        assert_date_time_of(case, "create updatedAt", &minted["updatedAt"], held_updated);

        // The single read.
        let (status, code, read) = emulator
            .send("GET", &format!("{}{arn}", row.read_prefix), None)
            .await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "case {case:?}: the read expected 200, got {status} {code:?}: {read}"
        );
        let (held_created, held_updated) = stored_instants(&emulator, row.family, &arn);
        let reported = &read[row.resource_key];
        assert_date_time_of(case, "read createdAt", &reported["createdAt"], held_created);
        assert_date_time_of(case, "read updatedAt", &reported["updatedAt"], held_updated);

        // The list projection, which serializes through a shape of its own.
        let (status, code, page) = emulator
            .send("POST", row.list_uri, Some(json!({})))
            .await;
        assert_eq!(
            (status, code.as_deref()),
            (200, None),
            "case {case:?}: the listing expected 200, got {status} {code:?}: {page}"
        );
        let (held_created, held_updated) = stored_instants(&emulator, row.family, &arn);
        let summary = listed(case, &page, row.list_key, &arn);
        assert_date_time_of(case, "listed createdAt", &summary["createdAt"], held_created);
        assert_date_time_of(case, "listed updatedAt", &summary["updatedAt"], held_updated);
    }
}

/// The instants a router input reports that are NOT its own identity pair: the three members
/// of the maintenance window a start schedules, nested inside a union inside the resource,
/// and the timestamp of a source metadata report.
///
/// These are the members a fix aimed at `createdAt`/`updatedAt` alone would leave as epoch
/// numbers, so they are what shows the correction is the serializer's rather than one
/// resource's.
#[tokio::test]
async fn nested_instants_of_a_router_input_are_date_time_strings() {
    let emulator = Emulator::new();
    let interface_arn = minted_network_interface(&emulator, "rni-nested").await;

    let body = create_body(
        "nested-instants",
        union(
            "Standard",
            "standard",
            json!({
                "networkInterfaceArn": interface_arn,
                "protocol": "RTP",
                "protocolConfiguration": union(
                    "Rtp",
                    "rtp",
                    json!({ "port": 5002, "forwardErrorCorrection": "ENABLED" }),
                ),
            }),
        ),
    );
    let (status, code, created) = emulator.send("POST", "/v1/routerInput", Some(body)).await;
    assert_eq!(
        (status, code.as_deref()),
        (201, None),
        "CreateRouterInput expected 201, got {status} {code:?}: {created}"
    );
    let arn = created["routerInput"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the minted router input carries its ARN: {created}"))
        .to_string();

    // A start schedules the window, and an input is startable once the state the clock owed
    // it has settled — settled in the store, so nothing here waits for it.
    settle_router_input_in(&emulator, &arn, mc::ROUTER_INPUT_STATE_STANDBY);
    let (status, code, started) = emulator
        .send("POST", &format!("/v1/routerInput/start/{arn}"), None)
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (202, None),
        "StartRouterInput expected 202, got {status} {code:?}: {started}"
    );

    // What the store now holds for that window: the three instants every reader of it must
    // report.
    let stored = {
        let state = emulator
            .engine
            .state::<mc::ComAmazonawsMediaconnectMediaconnectState>();
        let store = state.lock();
        let input = store
            .router_inputs
            .get(&arn)
            .expect("the store holds the started router input");
        match input
            .maintenance_schedule
            .clone()
            .expect("a started router input holds the window its start scheduled")
        {
            MaintenanceSchedule::Window(window) => window,
        }
    };

    // The start's own answer, and the read-back, report the same window.
    let (status, code, read) = emulator
        .send("GET", &format!("/v1/routerInput/{arn}"), None)
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (200, None),
        "GetRouterInput expected 200, got {status} {code:?}: {read}"
    );
    for (case, schedule) in [
        ("start", &started["maintenanceSchedule"]),
        ("read", &read["routerInput"]["maintenanceSchedule"]),
    ] {
        let window = union_member(schedule, "Window", "window");
        assert!(
            window.is_object(),
            "case {case:?}: the schedule reports its Window member, got {schedule}"
        );
        assert_date_time(case, "window start", &window["start"], stored.start);
        assert_date_time(case, "window end", &window["end"], stored.end);
        assert_date_time(
            case,
            "window scheduledTime",
            &window["scheduledTime"],
            stored.scheduled_time,
        );
    }

    // The source metadata report's own instant: the one the record was last changed at.
    let (status, code, metadata) = emulator
        .send("GET", &format!("/v1/routerInput/{arn}/source-metadata"), None)
        .await;
    assert_eq!(
        (status, code.as_deref()),
        (200, None),
        "GetRouterInputSourceMetadata expected 200, got {status} {code:?}: {metadata}"
    );
    let (_, held_updated) = stored_instants(&emulator, Family::RouterInput, &arn);
    assert_date_time_of(
        "source metadata",
        "sourceMetadataDetails timestamp",
        &metadata["sourceMetadataDetails"]["timestamp"],
        held_updated,
    );
}
