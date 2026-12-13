// SPDX-License-Identifier: CC0-1.0

//! THE IDENTITY of the CloudWatch Logs scheduled query a log alarm owns, as the alarm reports it
//! (`ScheduledQueryConfiguration$QueryARN`).
//!
//! RULE under test: **the ARN a resource of one service reports for a resource it provisioned in
//! ANOTHER service names that resource by an identifier the owning service minted for it, in the
//! caller's own partition, Region and account — so the managed scheduled query of a log alarm is
//! reported as `arn:<partition>:logs:<region>:<account>:scheduled-query:<minted id>`, whose
//! resource segment is a value this service minted for the QUERY and never the alarm's own
//! user-chosen name: two alarms configured identically own two different queries, the identifier
//! is stable for as long as the query is (a write that "replaces the previous configuration of
//! that alarm" reconfigures the query already there, `PutLogAlarm`), and an alarm deleted and
//! written again owns a new query with a new identifier.**
//!
//! An `AlarmName` is 1..255 characters with no pattern at all
//! (`smithy_query(query="shape",shape="AlarmName")`), so it is free to carry characters an ARN
//! segment cannot, is the caller's to choose and to reuse, and is already the resource segment of
//! the alarm's OWN ARN — which is why the query's identity cannot be a function of it.
//!
//! The rows differ along what the rule generalises over: the form and length of the alarm's name
//! (including names that are prefixes of one another and names carrying characters outside an
//! ARN segment), the Region the write is signed for, and whether the alarm's configuration is
//! replaced before the query is read again.

use crate::harness::{
    build_router, call_in_region, is_uuid, log_alarm_request, AlarmKind, DEFAULT_REGION, QUERY_ROLE,
};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The marker the resource segment of a scheduled-query ARN follows, and the service that owns
/// the resource: the query is CloudWatch LOGS', not CloudWatch's.
const QUERY_ARN_MARKER: &str = ":scheduled-query:";
const QUERY_SERVICE: &str = "logs";

/// One alarm to write: its name, and the Region the write is signed for.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    alarm_name: String,
    region: &'static str,
}

/// The alarms this suite writes, each differing along what the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a plain name",
            alarm_name: "errors-high".to_string(),
            region: DEFAULT_REGION,
        },
        Row {
            case: "a name that is a prefix of another alarm's",
            alarm_name: "errors-high-and-rising".to_string(),
            region: DEFAULT_REGION,
        },
        Row {
            case: "a name carrying characters an ARN segment does not take",
            alarm_name: "orders / errors (p99) #1".to_string(),
            region: DEFAULT_REGION,
        },
        Row {
            case: "a name that already looks like an ARN segment of its own",
            alarm_name: "arn:aws:logs:eu-west-2:000000000000:scheduled-query:spoofed".to_string(),
            region: DEFAULT_REGION,
        },
        Row {
            // The published maximum of `AlarmName` (length 1..255).
            case: "a name at the published maximum length",
            alarm_name: "l".repeat(255),
            region: DEFAULT_REGION,
        },
        Row {
            // The published minimum of `AlarmName` (length 1..255).
            case: "a name at the published minimum length",
            alarm_name: "a".to_string(),
            region: DEFAULT_REGION,
        },
        Row {
            case: "a write signed for another Region",
            alarm_name: "errors-high-elsewhere".to_string(),
            region: "ap-southeast-2",
        },
        Row {
            case: "a write signed for a Region far from the default",
            alarm_name: "errors-high-in-the-far-east".to_string(),
            region: "cn-north-1",
        },
    ]
}

/// Write one log alarm, with `configuration` merged over the members of
/// [`crate::harness::log_alarm_request`]'s scheduled query configuration.
async fn put_log_alarm(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    name: &str,
    configuration: &Value,
) {
    let mut request = log_alarm_request(name);
    let (Value::Object(members), Value::Object(extra)) = (
        &mut request["ScheduledQueryConfiguration"],
        configuration.clone(),
    ) else {
        panic!("case {case:?}: both the configuration and the overrides are JSON objects");
    };
    for (member, value) in extra {
        members.insert(member, value);
    }
    let (status, body) = call_in_region(router, region, "PutLogAlarm", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from PutLogAlarm for {name:?}, got {status} with {body}"
    );
}

/// The `QueryARN` the alarm `name` reports for the query this service manages for it.
async fn reported_query_arn(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    name: &str,
) -> String {
    let (status, body) = call_in_region(
        router,
        region,
        "DescribeAlarms",
        &json!({"AlarmNames": [name], "AlarmTypes": [AlarmKind::Log.alarm_type()]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAlarms for {name:?}, got {status} with \
         {body}"
    );
    let alarms = body
        .get(AlarmKind::Log.member())
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        alarms.len(),
        1,
        "case {case:?}: expected exactly the log alarm {name:?}, got {body}"
    );
    alarms[0]["ScheduledQueryConfiguration"]["QueryARN"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the alarm names the managed query's ARN, got {body}")
        })
        .to_string()
}

/// The minted identifier of the query `arn` names, failing `case` unless the ARN is a
/// scheduled-query ARN of CloudWatch Logs in `region` and this account whose resource segment is
/// a minted identifier.
fn minted_query_id(case: &str, arn: &str, region: &str) -> String {
    let prefix = format!(
        "arn:aws:{QUERY_SERVICE}:{region}:{}{QUERY_ARN_MARKER}",
        ::engine::emulator_account_id()
    );
    let Some(id) = arn.strip_prefix(&prefix) else {
        panic!("case {case:?}: expected a scheduled-query ARN under {prefix:?}, got {arn:?}")
    };
    assert!(
        is_uuid(id),
        "case {case:?}: expected the ARN's resource segment to be an identifier the service \
         minted for the query, got {id:?} in {arn:?}"
    );
    id.to_string()
}

/// Every log alarm names its managed query by an ARN of CloudWatch Logs in the Region and account
/// the write was made under, whose resource segment is a minted query identifier rather than the
/// alarm's name.
#[tokio::test]
async fn a_log_alarm_names_its_managed_query_by_a_minted_query_identifier() {
    let router = build_router();
    let mut minted: Vec<(String, String)> = Vec::new();

    for row in rows() {
        let case = row.case;
        put_log_alarm(&router, case, row.region, &row.alarm_name, &json!({})).await;
        let arn = reported_query_arn(&router, case, row.region, &row.alarm_name).await;
        let id = minted_query_id(case, &arn, row.region);

        // The query is not named by the alarm: the identifier is the query's own, and the
        // alarm's own ARN is where the alarm's name is the resource segment. A name carrying
        // characters the uuid alphabet does not hold could not have reached the segment at all,
        // which the layout assertion above already settles.
        assert_ne!(
            id, row.alarm_name,
            "case {case:?}: expected the query's own identifier, got the alarm's name in {arn:?}"
        );
        let alarm_arn = format!(
            "arn:aws:cloudwatch:{}:{}:alarm:{}",
            row.region,
            ::engine::emulator_account_id(),
            row.alarm_name
        );
        assert_ne!(
            arn, alarm_arn,
            "case {case:?}: the query's ARN names the query, the alarm's names the alarm"
        );
        minted.push((row.alarm_name.clone(), id));
    }

    // Each alarm owns a query of its own: no two of the ARNs above name the same query, even
    // where one alarm's name is a prefix of another's.
    for (name, id) in &minted {
        let same: Vec<&String> = minted
            .iter()
            .filter(|(_, other)| other == id)
            .map(|(owner, _)| owner)
            .collect();
        assert_eq!(
            same.len(),
            1,
            "case {name:?}: expected one alarm per minted query identifier {id:?}, got {same:?}"
        );
    }
}

/// Two alarms configured with the SAME query over the SAME log groups own two different queries:
/// the identifier is minted, so nothing of the configuration determines it.
#[tokio::test]
async fn two_identically_configured_log_alarms_own_two_different_queries() {
    let router = build_router();
    let case = "two alarms over one log group";
    let configuration = json!({
        "QueryString": "fields @message | filter @message like /ERROR/",
        "LogGroupIdentifiers": ["/app/api"],
        "ScheduledQueryRoleARN": QUERY_ROLE,
    });

    let mut ids: Vec<String> = Vec::new();
    for name in ["same-config-one", "same-config-two"] {
        put_log_alarm(&router, case, DEFAULT_REGION, name, &configuration).await;
        let arn = reported_query_arn(&router, case, DEFAULT_REGION, name).await;
        ids.push(minted_query_id(case, &arn, DEFAULT_REGION));
    }

    assert_ne!(
        ids[0], ids[1],
        "case {case:?}: expected a query of its own per alarm, got {ids:?} twice"
    );
}

/// A write that replaces an alarm reconfigures the query already there, so the identifier it is
/// named by does not move — and an alarm deleted and written again owns a new query, which is
/// what tells a client that diffs the ARN a re-create from an update.
#[tokio::test]
async fn the_query_identifier_survives_a_replacement_and_changes_on_a_re_create() {
    let router = build_router();
    let case = "a replaced log alarm";
    const ALARM: &str = "replaced-managed-query-owner";

    put_log_alarm(&router, case, DEFAULT_REGION, ALARM, &json!({})).await;
    let first = minted_query_id(
        case,
        &reported_query_arn(&router, case, DEFAULT_REGION, ALARM).await,
        DEFAULT_REGION,
    );

    // Every member of the configuration the request is free to restate, restated differently: the
    // query is reconfigured, not replaced.
    put_log_alarm(
        &router,
        case,
        DEFAULT_REGION,
        ALARM,
        &json!({
            "QueryString": "fields @message | stats count(*) by host",
            "LogGroupIdentifiers": ["/app/api", "/app/worker"],
            "AggregationExpression": "max(duration)",
            "ScheduleConfiguration": {
                "ScheduleExpression": "cron(0 * * * ? *)",
                "StartTimeOffset": 1_200,
                "EndTimeOffset": 30,
            },
            // The member the SERVICE owns: a request stating an ARN of its own does not get to
            // name the query.
            "QueryARN": "arn:aws:logs:us-east-1:000000000000:scheduled-query:chosen-by-the-caller",
        }),
    )
    .await;
    let replaced = minted_query_id(
        case,
        &reported_query_arn(&router, case, DEFAULT_REGION, ALARM).await,
        DEFAULT_REGION,
    );
    assert_eq!(
        replaced, first,
        "case {case:?}: expected the replacing write to reconfigure the query already there, got \
         {replaced:?} where {first:?} was"
    );

    let (status, body) = call_in_region(
        &router,
        DEFAULT_REGION,
        "DeleteAlarms",
        &json!({"AlarmNames": [ALARM]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteAlarms, got {status} with {body}"
    );

    put_log_alarm(&router, case, DEFAULT_REGION, ALARM, &json!({})).await;
    let recreated = minted_query_id(
        case,
        &reported_query_arn(&router, case, DEFAULT_REGION, ALARM).await,
        DEFAULT_REGION,
    );
    assert_ne!(
        recreated, first,
        "case {case:?}: expected a new query for an alarm written again after it was deleted, got \
         the identifier the deleted alarm's query had"
    );
}
