// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for two FILTER VALUES the service interprets rather than validates.
//!
//! * `DescribeLogGroups$logGroupNamePattern` is the match expression the listing selects names
//!   with — "if you specify a string for this parameter, the operation returns only log groups
//!   that have names that match the string based on a case-sensitive substring search" — so it
//!   is matched against the names the account holds. A value no name can match selects nothing,
//!   which the read answers with an EMPTY PAGE rather than a refusal: that holds for a value
//!   carrying a character no log group name can hold, and equally for one LONGER than any log
//!   group name, which no name can contain either. A value the names DO hold still selects them,
//!   so a service that answered every pattern with an empty page could not pass.
//! * `fieldSelectionCriteria` is the criteria a filter selects fields with, and an EMPTY criteria
//!   selects on nothing: it is the same request as one that omits the member, so the filter
//!   carries none and a reader reports none — the way an empty `emitSystemFieldDimensions` list
//!   is the request that names no system field. A criteria that says something is stored and
//!   reported.
//!
//! Each table spans what the rule generalises over rather than one request: the pattern's length
//! on both sides of the member's declared maximum and far past it, the characters it carries,
//! and whether the account's names hold it; and the criteria absent, empty and stated, through
//! both filter writes that carry one.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it.

use serde_json::{json, Value};

use crate::harness::Logs;

/// The `@length` maximum the model declares on `LogGroupNamePattern`
/// (`smithy_query(query="shape",shape="LogGroupNamePattern")`): the bound this rule shows is not
/// a bound on what the search takes.
const PATTERN_MAX_LEN: usize = 512;

/// The log groups the account holds for the pattern table.
const ACCOUNT: [&str; 3] = [
    "/aws/lambda/alpha-handler",
    "alpha-app-logs",
    "gamma-metrics",
];

/// The names one `DescribeLogGroups` page reports, in the order it reported them.
fn names(case: &str, page: &Value) -> Vec<String> {
    page["logGroups"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a page reports a logGroups list, got {page}"))
        .iter()
        .filter_map(|group| group["logGroupName"].as_str())
        .map(str::to_string)
        .collect()
}

/// A match expression is MATCHED against the names the account holds, never validated: one no
/// name can match selects nothing and the read is served with an empty page.
#[tokio::test]
async fn a_name_pattern_is_matched_against_the_names_rather_than_validated() {
    let logs = Logs::new();
    for group in ACCOUNT {
        logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
            .await;
    }

    // (case, the pattern, the names it selects)
    let rows: Vec<(&str, String, Vec<&str>)> = vec![
        (
            "a substring two of the names hold",
            "alpha".to_string(),
            vec!["/aws/lambda/alpha-handler", "alpha-app-logs"],
        ),
        (
            "the empty expression, which every name holds",
            String::new(),
            ACCOUNT.to_vec(),
        ),
        (
            "a substring no name holds",
            "delta".to_string(),
            Vec::new(),
        ),
        (
            "a character no log group name can hold",
            "alpha!".to_string(),
            Vec::new(),
        ),
        (
            "a pattern AT the member's declared maximum",
            "a".repeat(PATTERN_MAX_LEN),
            Vec::new(),
        ),
        (
            "a pattern one character PAST the member's declared maximum",
            "a".repeat(PATTERN_MAX_LEN + 1),
            Vec::new(),
        ),
        (
            "a pattern far past the member's declared maximum",
            "a".repeat(PATTERN_MAX_LEN * 4),
            Vec::new(),
        ),
        (
            "a long pattern that OPENS with a substring a name holds",
            format!("alpha{}", "a".repeat(PATTERN_MAX_LEN)),
            Vec::new(),
        ),
    ];

    for (case, pattern, selected) in rows {
        let page = logs
            .ok(
                "DescribeLogGroups",
                &json!({"logGroupNamePattern": pattern}),
            )
            .await;
        assert_eq!(
            names(case, &page),
            selected
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>(),
            "case {case:?}: expected exactly the names holding the pattern, got {page}"
        );
    }
}

/// The `fieldSelectionCriteria` each reader reports for the filter this suite writes, or `None`
/// when it reports none.
async fn reported_criteria(logs: &Logs, operation: &str, list: &str, group: &str) -> Option<String> {
    let page = logs.ok(operation, &json!({"logGroupName": group})).await;
    page[list]
        .as_array()
        .unwrap_or_else(|| panic!("{operation} reports a {list} list, got {page}"))
        .first()
        .and_then(|filter| filter.get("fieldSelectionCriteria"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// An empty criteria names no selection, so it is stored as absent — through both filter writes
/// that carry one, and whichever criteria the filter held before.
#[tokio::test]
async fn an_empty_field_selection_criteria_is_the_same_as_none() {
    let logs = Logs::new();
    const GROUP: &str = "/criteria/group";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;

    // (case, the criteria the request names, what the reader must report)
    let rows: Vec<(&str, Option<&str>, Option<&str>)> = vec![
        ("a criteria that selects on a field", Some("level = ERROR"), Some("level = ERROR")),
        ("the empty criteria, which selects on nothing", Some(""), None),
        ("no criteria at all", None, None),
        ("a criteria again, over the filter that carried none", Some("level = WARN"), Some("level = WARN")),
        ("the empty criteria again, over the filter that carried one", Some(""), None),
    ];

    for (case, criteria, expected) in rows {
        let mut metric = json!({
            "logGroupName": GROUP,
            "filterName": "criteria-metric",
            "filterPattern": "ERROR",
            "metricTransformations": [{
                "metricName": "Errors",
                "metricNamespace": "Criteria",
                "metricValue": "1",
            }],
        });
        let mut subscription = json!({
            "logGroupName": GROUP,
            "filterName": "criteria-subscription",
            "filterPattern": "ERROR",
            "destinationArn": "arn:aws:lambda:eu-west-2:000000000000:function:criteria",
        });
        if let Some(criteria) = criteria {
            metric["fieldSelectionCriteria"] = json!(criteria);
            subscription["fieldSelectionCriteria"] = json!(criteria);
        }

        logs.ok("PutMetricFilter", &metric).await;
        assert_eq!(
            reported_criteria(&logs, "DescribeMetricFilters", "metricFilters", GROUP)
                .await
                .as_deref(),
            expected,
            "case {case:?}: the metric filter reports the criteria it selects on"
        );

        logs.ok("PutSubscriptionFilter", &subscription).await;
        assert_eq!(
            reported_criteria(
                &logs,
                "DescribeSubscriptionFilters",
                "subscriptionFilters",
                GROUP
            )
            .await
            .as_deref(),
            expected,
            "case {case:?}: the subscription filter reports the criteria it selects on"
        );
    }
}
