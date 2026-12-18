// SPDX-License-Identifier: CC0-1.0

//! The tags an IDLE Amazon Aurora or RDS database recommendation reports.
//!
//! The rule: an idle resource recommendation reports the tags this service's analysis holds for
//! the resource — the same list the resource's own rightsizing recommendation reports — so a
//! resource type whose recommendation carries a tag list is reported with that list on every
//! surface reading the same analysis, and reports none only where the analysis holds none.
//! `IdleRecommendation$tags` is "a list of tags assigned to your idle resource recommendations"
//! and `RDSDBRecommendation$tags` is the same list for the database.
//!
//! Each case below puts a DB instance into the Amazon RDS emulator over that service's OWN wire,
//! carrying the tags the create names, publishes utilization low enough to leave it idle, and
//! then reads BOTH Compute Optimizer surfaces — `GetIdleRecommendations` and
//! `GetRDSDatabaseRecommendations` — plus the file `ExportIdleRecommendations` writes. The rows
//! differ along what the rule generalises over: how many tags the database carries, the order the
//! create gave them in and the form of a tag's value.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::IDLE_UTILIZATION_CEILING;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, call_rds, cell, create_bucket, element, emulator_with_analysed_databases,
    exported_recommendation_rows, make_analysis_due, opt_in, seed_cloudwatch_series, ACCOUNT,
    REGION,
};

/// The CloudWatch namespace Amazon RDS publishes a DB instance's utilization in, and the
/// dimension that identifies one instance's series in it (the Amazon RDS metrics reference).
const RDS_NAMESPACE: &str = "AWS/RDS";
/// See [`RDS_NAMESPACE`].
const DB_INSTANCE_DIMENSION: &str = "DBInstanceIdentifier";

/// The destination bucket the export below writes to. Compute Optimizer does not create it, so
/// the fixture creates it through Amazon S3 first.
const BUCKET: &str = "idle-database-tag-exports";

/// How a cell holding several values separates them in the export file, so one exportable field
/// is still one column — the layout this crate's export suites read a list cell with.
const LIST_SEPARATOR: &str = "|";

/// How long a poll below may wait for a resource to reach the status its owning service owes it:
/// far past that service's own span, because what the loop waits for is the STATUS rather than a
/// span of the clock.
const STATUS_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll sleeps between two looks at a resource's status.
const POLL_STEP: Duration = Duration::from_millis(50);

/// One DB instance ARN as Amazon RDS mints it:
/// `arn:aws:rds:{region}:{accountId}:db:{resourceName}`.
fn db_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:{identifier}")
}

/// One row of the tag table: a DB instance of the account's Amazon RDS inventory and the tags
/// its create assigns to it, in the order the request names them.
struct Case {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// The DB instance's identifier.
    identifier: &'static str,
    /// The tags `CreateDBInstance` puts on it, in request order.
    tags: &'static [(&'static str, &'static str)],
}

/// The DB instances this suite analyses: the same database in every respect but its tags, so the
/// only thing a difference between two reported tag lists can come from is the tags themselves.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a database nobody tagged",
            identifier: "idle-untagged",
            tags: &[],
        },
        Case {
            case: "a database carrying one tag",
            identifier: "idle-one-tag",
            tags: &[("Owner", "TeamA")],
        },
        Case {
            // Three keys whose alphabetical order is NOT the order the create named them in, so
            // the reported list has to be the stored one rather than a sorted one.
            case: "a database carrying several tags, out of alphabetical order",
            identifier: "idle-many-tags",
            tags: &[
                ("Owner", "TeamB"),
                ("Environment", "production"),
                ("Cost-Centre", "4711"),
            ],
        },
        Case {
            case: "a database whose tag value is a phrase",
            identifier: "idle-phrase-tag",
            tags: &[("Name", "reporting database")],
        },
    ]
}

/// The tags a case expects a reader to report: the modelled `Tags` list, or `null` for a
/// database carrying none, since a reader omits a list it holds nothing for.
fn expected_tags(case: &Case) -> Value {
    if case.tags.is_empty() {
        Value::Null
    } else {
        Value::from(
            case.tags
                .iter()
                .map(|(key, value)| json!({"key": key, "value": value}))
                .collect::<Vec<Value>>(),
        )
    }
}

/// Create one DB instance over Amazon RDS's own wire, carrying `tags`.
async fn create_db_instance(router: &MultiServiceRouter, case: &Case) {
    let mut params = vec![
        ("DBInstanceIdentifier".to_string(), case.identifier.to_string()),
        ("Engine".to_string(), "postgres".to_string()),
        ("DBInstanceClass".to_string(), "db.m5.large".to_string()),
        ("AllocatedStorage".to_string(), "100".to_string()),
    ];
    for (index, (key, value)) in case.tags.iter().enumerate() {
        let at = index + 1;
        params.push((format!("Tags.Tag.{at}.Key"), (*key).to_string()));
        params.push((format!("Tags.Tag.{at}.Value"), (*value).to_string()));
    }
    let borrowed: Vec<(&str, String)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect();
    let (status, body) = call_rds(router, "CreateDBInstance", &borrowed).await;
    assert_eq!(
        status, 200,
        "case {:?}: creating {} must be accepted, got {status}: {body}",
        case.case, case.identifier
    );
}

/// Wait for Amazon RDS to report the DB instance `available` — the status its own clock owes the
/// create — by POLLING what that service reports, never by sleeping a span.
async fn await_available(router: &MultiServiceRouter, case: &Case) {
    let deadline = std::time::Instant::now() + STATUS_DEADLINE;
    loop {
        let (status, body) = call_rds(
            router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", case.identifier.to_string())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: Amazon RDS must hold {}, got {status}: {body}",
            case.case, case.identifier
        );
        if element(&body, "DBInstanceStatus") == "available" {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {:?}: {} must become available, last read {body}",
            case.case,
            case.identifier
        );
        tokio::time::sleep(POLL_STEP).await;
    }
}

/// Put the table's databases into the Amazon RDS inventory, publish utilization that leaves each
/// of them idle, and make the account's analysis readable. Answers the emulator and its engine.
async fn analysed_idle_databases(
    cases: &[Case],
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_analysed_databases();
    for case in cases {
        create_db_instance(&router, case).await;
        // A peak at half the idle ceiling: a database doing nothing with the processor it is
        // sized by, which is what the idle analysis reads.
        let at = ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::now_secs()
            - 3_600.0;
        seed_cloudwatch_series(
            &engine,
            RDS_NAMESPACE,
            "CPUUtilization",
            &[(DB_INSTANCE_DIMENSION, case.identifier)],
            Some("Percent"),
            at,
            &[IDLE_UTILIZATION_CEILING / 2.0],
        );
    }
    opt_in(&router).await;
    make_analysis_due(&engine);
    for case in cases {
        await_available(&router, case).await;
    }
    (router, engine)
}

/// Every reported recommendation of `member`, by the `resourceArn` it names.
async fn reported_by_arn(
    router: &MultiServiceRouter,
    operation: &str,
    member: &str,
    arns: &[String],
) -> BTreeMap<String, Value> {
    let request = json!({"resourceArns": arns});
    let (status, body) = call(router, operation, request.clone()).await;
    assert_eq!(
        status, 200,
        "{operation}: expected 200 from {request}, got {status}: {body}"
    );
    assert_eq!(
        body["errors"],
        json!([]),
        "{operation}: every named database must have a recommendation, got {body}"
    );
    body[member]
        .as_array()
        .unwrap_or_else(|| panic!("{operation}: expected a list of {member}, got {body}"))
        .iter()
        .map(|recommendation| {
            (
                recommendation["resourceArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                recommendation.clone(),
            )
        })
        .collect()
}

/// An idle recommendation reports the tags the analysis holds for the database — the same list
/// the database's own recommendation reports — whatever that list holds.
#[tokio::test]
async fn an_idle_database_reports_the_tags_its_own_recommendation_reports() {
    let cases = cases();
    let (router, _engine) = analysed_idle_databases(&cases).await;
    let arns: Vec<String> = cases
        .iter()
        .map(|case| db_arn(case.identifier))
        .collect();

    let idle = reported_by_arn(
        &router,
        "GetIdleRecommendations",
        "idleRecommendations",
        &arns,
    )
    .await;
    let databases = reported_by_arn(
        &router,
        "GetRDSDatabaseRecommendations",
        "rdsDBRecommendations",
        &arns,
    )
    .await;

    for case in &cases {
        let arn = db_arn(case.identifier);
        let idle_recommendation = idle
            .get(&arn)
            .unwrap_or_else(|| panic!("case {:?}: an idle recommendation for {arn}", case.case));
        let database = databases
            .get(&arn)
            .unwrap_or_else(|| panic!("case {:?}: a database recommendation for {arn}", case.case));
        let wanted = expected_tags(case);
        assert_eq!(
            idle_recommendation["tags"], wanted,
            "case {:?}: expected tags {wanted}, got {idle_recommendation}",
            case.case
        );
        assert_eq!(
            idle_recommendation["tags"], database["tags"],
            "case {:?}: both surfaces read one analysis, got {idle_recommendation} and \
             {database}",
            case.case
        );
        // The database really is the idle resource the analysis found, so the tags above are a
        // database's and not another resource type's.
        assert_eq!(
            idle_recommendation["resourceType"],
            json!("RDSDBInstance"),
            "case {:?}: expected an Amazon Aurora or RDS database, got {idle_recommendation}",
            case.case
        );
    }
}

/// The `Tags` column of an exported idle recommendation carries the tags the reader reports for
/// the same database: one file and one reader over one analysis.
#[tokio::test]
async fn the_exported_tags_column_carries_the_reported_tags() {
    let cases = cases();
    let (router, _engine) = analysed_idle_databases(&cases).await;
    let arns: Vec<String> = cases
        .iter()
        .map(|case| db_arn(case.identifier))
        .collect();
    create_bucket(&router, BUCKET).await;

    let rows = exported_recommendation_rows(
        &router,
        "the idle databases",
        "ExportIdleRecommendations",
        BUCKET,
        &["ResourceArn", "Tags"],
    )
    .await;
    let (header, rows) = rows
        .split_first()
        .unwrap_or_else(|| panic!("the export file carries a header row, got {rows:?}"));

    let reported = reported_by_arn(
        &router,
        "GetIdleRecommendations",
        "idleRecommendations",
        &arns,
    )
    .await;
    for case in &cases {
        let arn = db_arn(case.identifier);
        let recommendation = reported
            .get(&arn)
            .unwrap_or_else(|| panic!("case {:?}: an idle recommendation for {arn}", case.case));
        // The reader is the oracle for every cell: the tags it reports, as `key=value` pairs in
        // one cell.
        let wanted: String = recommendation["tags"]
            .as_array()
            .map(|tags| {
                tags.iter()
                    .map(|tag| {
                        format!(
                            "{}={}",
                            tag["key"].as_str().unwrap_or_default(),
                            tag["value"].as_str().unwrap_or_default()
                        )
                    })
                    .collect::<Vec<String>>()
                    .join(LIST_SEPARATOR)
            })
            .unwrap_or_default();
        let row = rows
            .iter()
            .find(|row| cell(header, row.as_slice(), "ResourceArn") == arn)
            .unwrap_or_else(|| panic!("case {:?}: a row for {arn}, got {rows:?}", case.case));
        assert_eq!(
            cell(header, row, "Tags"),
            wanted,
            "case {:?}: the Tags cell of {arn} must state the tags the reader reports, got \
             {row:?}",
            case.case
        );
    }
}
