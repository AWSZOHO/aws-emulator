// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `Version` a crawler reports: what moves it, and what does not.
//!
//! The rule under test: a crawler's `Version` counts the WRITES to its definition. The create
//! leaves version 1 for the crawler it wrote, and 2 when it also STATES a schedule — putting a
//! cron expression in force is the same write `UpdateCrawlerSchedule` makes, which advances it
//! there too. Taking that schedule out of force (`StopCrawlerSchedule`) and putting it back
//! (`StartCrawlerSchedule`) writes no member of the definition, so neither advances it; nor
//! does a call that asks for no change, or one the service refuses.
//!
//! Every version below is pinned as the NUMBER the service reports, so a counter that stopped
//! following the writes cannot pass. The rows differ along what the rule generalises over:
//! whether the create stated a schedule, and then each kind of call that could move the
//! counter — the schedule-state round trip, a schedule write that replaces the expression, one
//! that takes it off, an update that changes a member, an update that changes nothing, and a
//! call the service refuses.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, ok};

/// The role every crawler here carries: no write below changes it except the one that says so.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/AWSGlueServiceRole-versioned";

/// The cron expression the crawlers here are scheduled by, and the one a schedule write
/// replaces it with: the documented form, `cron(<six fields>)`
/// (`Schedule$ScheduleExpression`).
const CRON: &str = "cron(15 12 * * ? *)";
/// See [`CRON`].
const ANOTHER_CRON: &str = "cron(0 3 * * ? *)";

/// One call of a version table: what it is, the call made, the status the service answers it
/// with, and the `Version` the crawler reports once it has been made.
struct Step {
    /// What this step is, named in the assertion it makes.
    case: &'static str,
    /// The operation called.
    operation: &'static str,
    /// The request body, which addresses the one crawler of the sequence.
    body: Value,
    /// The status the service answers: a call it refuses writes nothing, so the version stands.
    status: u16,
    /// The `Version` the crawler must report after the call.
    version: i64,
}

/// The `Version` `GetCrawler` reports for `name`.
async fn version_of(router: &MultiServiceRouter, case: &str, name: &str) -> i64 {
    let body = ok(router, "GetCrawler", &json!({ "Name": name })).await;
    body.pointer("/Crawler/Version")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case:?}: GetCrawler must report a Version, got {body}"))
}

/// Create `name`, with `schedule` when one is given, and answer the version the create left.
async fn given_crawler(router: &MultiServiceRouter, name: &str, schedule: Option<&str>) -> i64 {
    let mut body = json!({
        "Name": name,
        "Role": ROLE,
        "DatabaseName": "analytics",
        "Targets": { "S3Targets": [{ "Path": "s3://crawler-bucket/data/" }] },
    });
    if let Some(schedule) = schedule {
        body["Schedule"] = json!(schedule);
    }
    ok(router, "CreateCrawler", &body).await;
    version_of(router, "the create", name).await
}

/// Walk `steps` against the one crawler `name`, asserting the status each call is answered
/// with and the version the crawler reports after it.
async fn walk(router: &MultiServiceRouter, name: &str, steps: &[Step]) {
    for step in steps {
        let (status, body) = call(router, step.operation, &step.body).await;
        assert_eq!(
            status, step.status,
            "case {:?}: expected {} from {}, got {status} with {body}",
            step.case, step.status, step.operation
        );
        let version = version_of(router, step.case, name).await;
        assert_eq!(
            version, step.version,
            "case {:?}: expected Version {} after {}, got {version}",
            step.case, step.version, step.operation
        );
    }
}

/// A crawler created WITH a schedule reports version 2 — the create's own write and the write
/// of the schedule it stated — and from there the counter follows the writes to its
/// definition and nothing else.
#[tokio::test]
async fn a_create_that_states_a_schedule_counts_as_two_writes() {
    let router = emulator();
    let name = "scheduled";
    let created = given_crawler(&router, name, Some(CRON)).await;
    assert_eq!(
        created, 2,
        "case \"the create\": a create that states a schedule leaves Version 2, got {created}"
    );

    walk(
        &router,
        name,
        &[
            Step {
                case: "the schedule is taken out of force",
                operation: "StopCrawlerSchedule",
                body: json!({ "CrawlerName": name }),
                status: 200,
                version: 2,
            },
            Step {
                case: "the schedule is put back in force",
                operation: "StartCrawlerSchedule",
                body: json!({ "CrawlerName": name }),
                status: 200,
                version: 2,
            },
            Step {
                case: "the schedule is taken out of force again",
                operation: "StopCrawlerSchedule",
                body: json!({ "CrawlerName": name }),
                status: 200,
                version: 2,
            },
            Step {
                case: "a schedule write replaces the expression",
                operation: "UpdateCrawlerSchedule",
                body: json!({ "CrawlerName": name, "Schedule": ANOTHER_CRON }),
                status: 200,
                version: 3,
            },
            Step {
                case: "a schedule write takes the schedule off",
                operation: "UpdateCrawlerSchedule",
                body: json!({ "CrawlerName": name }),
                status: 200,
                version: 4,
            },
            Step {
                case: "an update changes a member",
                operation: "UpdateCrawler",
                body: json!({ "Name": name, "TablePrefix": "versioned_" }),
                status: 200,
                version: 5,
            },
            Step {
                case: "an update that names only the crawler asks for no change",
                operation: "UpdateCrawler",
                body: json!({ "Name": name }),
                status: 200,
                version: 5,
            },
        ],
    )
    .await;
}

/// A crawler created with NO schedule reports version 1, and the calls that address a schedule
/// it does not carry are refused and write nothing — until a schedule write puts one on it,
/// which is the write the counter follows.
#[tokio::test]
async fn a_create_that_states_no_schedule_counts_as_one_write() {
    let router = emulator();
    let name = "unscheduled";
    let created = given_crawler(&router, name, None).await;
    assert_eq!(
        created, 1,
        "case \"the create\": a create that states no schedule leaves Version 1, got {created}"
    );

    walk(
        &router,
        name,
        &[
            Step {
                case: "there is no schedule to take out of force",
                operation: "StopCrawlerSchedule",
                body: json!({ "CrawlerName": name }),
                status: 400,
                version: 1,
            },
            Step {
                case: "there is no schedule to put in force",
                operation: "StartCrawlerSchedule",
                body: json!({ "CrawlerName": name }),
                status: 400,
                version: 1,
            },
            Step {
                case: "a schedule write puts a schedule on the crawler",
                operation: "UpdateCrawlerSchedule",
                body: json!({ "CrawlerName": name, "Schedule": CRON }),
                status: 200,
                version: 2,
            },
            Step {
                case: "that schedule is taken out of force",
                operation: "StopCrawlerSchedule",
                body: json!({ "CrawlerName": name }),
                status: 200,
                version: 2,
            },
            Step {
                case: "and put back in force",
                operation: "StartCrawlerSchedule",
                body: json!({ "CrawlerName": name }),
                status: 200,
                version: 2,
            },
            Step {
                case: "an update changes a member",
                operation: "UpdateCrawler",
                body: json!({ "Name": name, "Description": "versioned by the update" }),
                status: 200,
                version: 3,
            },
        ],
    )
    .await;
}
