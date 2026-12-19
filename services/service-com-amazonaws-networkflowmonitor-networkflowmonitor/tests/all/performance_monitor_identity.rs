// SPDX-License-Identifier: CC0-1.0

//! A performance monitor's IDENTITY on the wire, and how a create that collides
//! with one is refused.
//!
//! Two rules, each asserted over a table rather than over one request:
//!
//! 1. The `monitorArn` a performance monitor carries renders this resource's own ARN
//!    resource type — the service's single, unhyphenated, singular token
//!    (`state::PERFORMANCE_MONITOR_RESOURCE`) — never the plural hyphenated HTTP
//!    collection segment the operations are routed under (`/performance-monitors`).
//!    It is one ARN per monitor: the create mints it, every reader answers it
//!    unchanged, and it is the `resourceArn` the tagging plane addresses the monitor
//!    by.
//! 2. A `CreatePerformanceMonitor` naming a `monitorName` the store already holds is
//!    refused with the modelled `ConflictException` (HTTP 409,
//!    `smithy_query(query="operation",operation="CreatePerformanceMonitor")`) whose
//!    message names the colliding name, and the monitor already stored under that
//!    name is left exactly as it was.
//! 3. A `monitorName` the store holds no performance monitor under is reported
//!    absent by the ARN that name would carry, in this family's own sentence, by
//!    every operation of the family that resolves a monitor by name.

use serde_json::{json, Value};

use crate::harness::{
    client_token, extra_region, recent_window, Answer, Emulator, ACCOUNT_ID, REGION, SIGNING_NAME,
};

/// The ARN resource type of a performance monitor
/// (`state::PERFORMANCE_MONITOR_RESOURCE`): one token, no hyphen, singular. The
/// model constrains `MonitorArn` only to `^arn:.*$`, so the segment itself is
/// recorded behaviour; what is asserted here is that it is NOT derived from the
/// `/performance-monitors` route.
const ARN_RESOURCE_TYPE: &str = "performancemonitor";

/// The HTTP collection segment the performance-monitor operations are routed under,
/// which must never appear in an ARN.
const COLLECTION_SEGMENT: &str = "performance-monitors";

/// `MonitorArn`'s own `@length` bounds
/// (`smithy_query(query="shape",shape="MonitorArn")`: min 20, max 512).
const MONITOR_ARN_MIN: usize = 20;
const MONITOR_ARN_MAX: usize = 512;

/// The one `PerformanceMonitorTargetType` the model declares
/// (`smithy_query(query="shape",shape="PerformanceMonitorTargetType")`).
const PERFORMANCE_TARGET_TYPE: &str = "AWS::EC2::VPC";

/// A `PerformanceMonitorTarget` for the `index`-th VPC of a test.
fn vpc_target(index: usize) -> Value {
    json!({
        "type": PERFORMANCE_TARGET_TYPE,
        "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-{index:017x}"),
    })
}

/// `count` distinct VPC targets.
fn vpc_targets(count: usize) -> Value {
    Value::Array((0..count).map(vpc_target).collect())
}

/// The ARN a performance monitor named `name`, created in `region`, must carry.
fn expected_arn(region: &str, name: &str) -> String {
    format!("arn:aws:{SIGNING_NAME}:{region}:{ACCOUNT_ID}:{ARN_RESOURCE_TYPE}/{name}")
}

/// One row of the identity table: a monitor name, the Region its create is signed
/// for, and how many targets it tracks.
struct IdentityRow {
    case: &'static str,
    name: String,
    region: &'static str,
    targets: usize,
}

/// The names span `ResourceName`'s own pattern and length
/// (`^[a-zA-Z0-9_.-]+$`, len 1..255,
/// `smithy_query(query="operation",operation="CreatePerformanceMonitor")`): every
/// character class it admits, its shortest and its longest name — none of which is
/// the name any recording used. The Region dimension is there because the ARN's
/// Region segment comes from the request while its resource type does not.
fn identity_rows() -> Vec<IdentityRow> {
    vec![
        IdentityRow {
            case: "a plain hyphenated name",
            name: "perf-identity-plain".to_string(),
            region: REGION,
            targets: 1,
        },
        IdentityRow {
            case: "the shortest name the pattern admits",
            name: "a".to_string(),
            region: REGION,
            targets: 1,
        },
        IdentityRow {
            case: "digits only",
            name: "90210".to_string(),
            region: REGION,
            targets: 2,
        },
        IdentityRow {
            case: "every character class the pattern admits",
            name: "Perf.Monitor_2-identity".to_string(),
            region: REGION,
            targets: 3,
        },
        IdentityRow {
            case: "a name that reads like the route's own segment",
            name: COLLECTION_SEGMENT.to_string(),
            region: REGION,
            targets: 1,
        },
        IdentityRow {
            case: "the 255th character of ResourceName",
            name: "z".repeat(255),
            region: REGION,
            targets: 1,
        },
        IdentityRow {
            case: "a create signed for another Region",
            name: "perf-identity-elsewhere".to_string(),
            region: extra_region(3),
            targets: 1,
        },
    ]
}

#[tokio::test]
async fn a_performance_monitor_arn_names_this_resource_type_not_the_route_segment() {
    let emulator = Emulator::new();

    for (index, row) in identity_rows().into_iter().enumerate() {
        let body = json!({
            "monitorName": row.name,
            "targets": vpc_targets(row.targets),
            "clientToken": client_token(9_100 + index as u32),
        });
        let created = emulator
            .create_performance_monitor_in(row.region, body)
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201, got {} with body {}",
            row.case, created.status, created.body
        );

        let arn = created.text("monitorArn");
        let expected = expected_arn(row.region, &row.name);
        assert_eq!(
            arn, expected,
            "case {:?}: expected the ARN {expected:?}, got {arn:?}",
            row.case
        );
        // The route's plural hyphenated segment is not an ARN resource type, so it
        // appears nowhere in the ARN — not even for the monitor named after it,
        // whose name is the one place that string may legally occur.
        let after_account = arn
            .split_once(&format!(":{ACCOUNT_ID}:"))
            .map(|(_, tail)| tail.to_string())
            .unwrap_or_default();
        assert_eq!(
            after_account,
            format!("{ARN_RESOURCE_TYPE}/{}", row.name),
            "case {:?}: expected the resource segment {ARN_RESOURCE_TYPE}/{}, got {after_account:?}",
            row.case,
            row.name
        );
        // `MonitorArn`'s own constraints, which the minted value has to satisfy.
        assert!(
            arn.starts_with("arn:") && (MONITOR_ARN_MIN..=MONITOR_ARN_MAX).contains(&arn.len()),
            "case {:?}: expected an ARN of {MONITOR_ARN_MIN}..={MONITOR_ARN_MAX} characters \
             matching ^arn:.*$, got {arn:?} of {} characters",
            row.case,
            arn.len()
        );

        // One ARN per monitor: the reader answers what the create minted...
        let read = emulator.get_performance_monitor(&row.name).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the monitor must read back, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_eq!(
            read.text("monitorArn"),
            arn,
            "case {:?}: expected the reader to answer the minted ARN, got {:?}",
            row.case,
            read.text("monitorArn")
        );

        // ...and so does the listing.
        let listed = emulator.list_performance_monitors("").await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: the listing must answer, got {} with body {}",
            row.case, listed.status, listed.body
        );
        let listed_arn = listed
            .member("monitors")
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .find(|summary| summary.get("monitorName").and_then(Value::as_str) == Some(&row.name))
            .and_then(|summary| summary.get("monitorArn"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            listed_arn, arn,
            "case {:?}: expected the listing to carry the minted ARN, got {listed_arn:?} in {}",
            row.case, listed.body
        );

        // The ARN IS the handle the tagging plane addresses the monitor by.
        let tagged = emulator
            .tag_resource(&arn, &json!({ "identity": row.case }))
            .await;
        assert_eq!(
            tagged.status, 204,
            "case {:?}: the minted ARN must address the monitor, got {} with body {}",
            row.case, tagged.status, tagged.body
        );
        let tags = emulator.list_tags(&arn).await;
        assert_eq!(
            tags.member("tags").get("identity").and_then(Value::as_str),
            Some(row.case),
            "case {:?}: expected the tag written through the minted ARN, got {}",
            row.case,
            tags.body
        );
    }
}

/// One row of the name-conflict table: what the second create of a held name
/// carries.
struct ConflictRow {
    case: &'static str,
    name: &'static str,
    /// The targets the FIRST create stores.
    first_targets: usize,
    /// The targets the colliding create names: the same list, or a different one.
    second_targets: usize,
    /// Whether the colliding create carries a `clientToken` at all (it is an
    /// `@idempotencyToken`, and a FRESH one names no replay).
    with_token: bool,
}

fn conflict_rows() -> Vec<ConflictRow> {
    vec![
        ConflictRow {
            case: "a fresh clientToken and different targets",
            name: "perf-taken-plain",
            first_targets: 1,
            second_targets: 3,
            with_token: true,
        },
        ConflictRow {
            case: "a fresh clientToken and the same targets",
            name: "Perf.Taken_2-again",
            first_targets: 2,
            second_targets: 2,
            with_token: true,
        },
        ConflictRow {
            case: "no clientToken at all",
            name: "7",
            first_targets: 1,
            second_targets: 2,
            with_token: false,
        },
    ]
}

/// The sentence a create of a taken performance-monitor name is refused with: fixed
/// text around the `monitorName` the request carried.
fn name_taken(name: &str) -> String {
    format!("A monitor with name [{name}] already exists for this account")
}

#[tokio::test]
async fn a_create_of_a_taken_performance_monitor_name_names_that_name_in_its_refusal() {
    let emulator = Emulator::new();

    for (index, row) in conflict_rows().into_iter().enumerate() {
        let seed = 9_200 + index as u32 * 2;
        let first = emulator
            .create_performance_monitor(json!({
                "monitorName": row.name,
                "targets": vpc_targets(row.first_targets),
                "clientToken": client_token(seed),
            }))
            .await;
        assert_eq!(
            first.status, 201,
            "case {:?}: the first create must be accepted, got {} with body {}",
            row.case, first.status, first.body
        );
        let stored_targets = first.member("targets").clone();

        let mut body = json!({
            "monitorName": row.name,
            "targets": vpc_targets(row.second_targets),
        });
        if row.with_token {
            body["clientToken"] = json!(client_token(seed + 1));
        }
        let refused = emulator.create_performance_monitor(body).await;

        assert_eq!(
            refused.status, 409,
            "case {:?}: expected 409, got {} with body {}",
            row.case, refused.status, refused.body
        );
        assert_eq!(
            refused.class(),
            "ConflictException",
            "case {:?}: expected ConflictException, got {:?}",
            row.case,
            refused.class()
        );
        assert_eq!(
            refused.text("message"),
            name_taken(row.name),
            "case {:?}: expected the refusal to name the taken name, got {:?}",
            row.case,
            refused.text("message")
        );

        // Nothing of the stored monitor was overwritten by the refused create.
        let read = emulator.get_performance_monitor(row.name).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the first monitor must still be there, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_eq!(
            read.member("targets"),
            &stored_targets,
            "case {:?}: expected the stored targets {stored_targets}, got {}",
            row.case,
            read.member("targets")
        );
    }

    // The refusal is keyed on the name being HELD: a create of a name nothing holds,
    // carrying the same shape of request, is accepted.
    let free: Answer = emulator
        .create_performance_monitor(json!({
            "monitorName": "perf-taken-plain-2",
            "targets": vpc_targets(1),
            "clientToken": client_token(9_299),
        }))
        .await;
    assert_eq!(
        free.status, 201,
        "case {:?}: expected 201, got {} with body {}",
        "a name nothing holds", free.status, free.body
    );
}

/// THE OTHER SIDE OF THE IDENTITY: a `monitorName` this store holds no performance
/// monitor under is reported absent by the ARN that name WOULD carry — this
/// resource's own type again, and this family's own sentence, closing at it.
///
/// The rows span every name-addressed operation of the family (its reader, its
/// update, its delete and all four of its query operations) and the Region the
/// request is signed for, which the reported ARN's Region segment comes from.
#[tokio::test]
async fn an_absent_performance_monitor_is_reported_by_the_arn_its_name_would_carry() {
    // The one `PerformanceMonitorQueryType` the model declares
    // (`smithy_query(query="shape",shape="PerformanceMonitorQueryType")`).
    const QUERY_TYPE: &str = "TOP_PATHS";
    // A `queryId` of the shape this service mints that no start minted.
    const UNMINTED_QUERY: &str = "00000000-0000-4000-9000-0000000000fd";

    let absent = "perf-identity-absent";
    let (start, end) = recent_window();

    for region in [REGION, extra_region(4)] {
        let emulator = Emulator::new_in(region);
        let expected = format!("Monitor [{}] does not exist", expected_arn(region, absent));

        // (case, the answer that had to resolve the monitor by name)
        let rows: Vec<(&str, Answer)> = vec![
            (
                "GetPerformanceMonitor",
                emulator.get_performance_monitor(absent).await,
            ),
            (
                "UpdatePerformanceMonitor",
                emulator
                    .update_performance_monitor(absent, json!({ "targetsToAdd": [vpc_target(1)] }))
                    .await,
            ),
            (
                "DeletePerformanceMonitor",
                emulator.delete_performance_monitor(absent).await,
            ),
            (
                "StartQueryPerformanceMonitor",
                emulator
                    .start_performance_query(
                        absent,
                        json!({
                            "startTime": start,
                            "endTime": end,
                            "queryType": QUERY_TYPE,
                        }),
                    )
                    .await,
            ),
            (
                "GetQueryStatusPerformanceMonitor",
                emulator
                    .performance_query_status(absent, UNMINTED_QUERY)
                    .await,
            ),
            (
                "GetQueryResultsPerformanceMonitor",
                emulator
                    .performance_query_results(absent, UNMINTED_QUERY, "")
                    .await,
            ),
            (
                "StopQueryPerformanceMonitor",
                emulator.stop_performance_query(absent, UNMINTED_QUERY).await,
            ),
        ];

        for (case, answer) in &rows {
            assert_eq!(
                answer.status, 404,
                "case {case:?} in {region}: expected 404, got {} with body {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.class(),
                "ResourceNotFoundException",
                "case {case:?} in {region}: expected ResourceNotFoundException, got {:?}",
                answer.class()
            );
            assert_eq!(
                answer.text("message"),
                expected,
                "case {case:?} in {region}: expected {expected:?}, got {:?}",
                answer.text("message")
            );
        }
    }
}
