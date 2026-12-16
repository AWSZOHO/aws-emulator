// SPDX-License-Identifier: CC0-1.0

//! Cover for how the Contributor Insights operations judge the VALUES a request carries, rather
//! than only the shape the model declares for them.
//!
//! The rule under test: **each of these operations judges a member by the service's own rule for
//! it — the parameter the call actually reads, the set or grammar a value has to come from, the
//! bounds a page size has, and whether a value is one the operation RESOLVES rather than
//! addresses — and answers a value outside that rule with the parameter fault it belongs to, in
//! this service's coded sentence for it, whatever the modelled constraint the value also broke;
//! and a defect in one ENTRY of a batch is reported as one `Failures` entry on the HTTP 200
//! rather than refusing the request.** "If the operation could not process one of the rules, the
//! following data is returned for each of those rules." (`PartialFailure`) is the batch half;
//! the refusal half is the parameter-value and missing-parameter faults these operations declare
//! (`smithy_query(query="operation",operation="EnableInsightRules,PutManagedInsightRules,\
//! ListManagedInsightRules,GetInsightRuleReport")`).
//!
//! Rows differ along what the rule generalises over: which operation is called, WHICH member the
//! request goes short of, whether a value is absent or present-but-empty, how far outside a
//! published bound a page size is (each bound and one past it), how a ranking misses the two
//! statistics it may name (unknown, mis-cased, past the member's own length, outside its
//! pattern), and how long a resource ARN is (inside and well past the member's own maximum).

use crate::harness::{
    build_router, build_router_with_engine, call, call_in_query_mode, error_code, error_message,
    ok, publish_managed_rule_template,
};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The instant the report rows ask their window from.
const ANCHOR_SECS: i64 = 1_767_225_600;

/// A rule definition in the Contributor Insights rule syntax, as `PutInsightRule` takes it.
fn definition() -> String {
    json!({
        "Schema": {"Name": "CloudWatchLogRule", "Version": 1},
        "LogGroupNames": ["/app/access-logs"],
        "LogFormat": "JSON",
        "Contribution": {"Keys": ["$.ip"]},
    })
    .to_string()
}

/// Create the rule `name`, as `PutInsightRule` stores it.
async fn given_rule(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "PutInsightRule",
        &json!({"RuleName": name, "RuleDefinition": definition()}),
    )
    .await;
}

/// The `Failures` entries an answer carries, in the order it carried them.
fn failures(body: &Value) -> Vec<Value> {
    body.get("Failures")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// One `ManagedRule` entry, carrying only the members the row names: a member the row leaves out
/// is a member the entry does not carry at all.
fn managed_rule(template_name: Option<&str>, resource_arn: Option<&str>) -> Value {
    let mut entry = json!({});
    if let Some(template_name) = template_name {
        entry["TemplateName"] = json!(template_name);
    }
    if let Some(resource_arn) = resource_arn {
        entry["ResourceARN"] = json!(resource_arn);
    }
    entry
}

#[tokio::test]
async fn a_request_naming_no_rule_state_to_write_names_that_parameter() {
    // "An array of the rule names to enable." (`EnableInsightRulesInput$RuleNames`, required) —
    // the two operations that MOVE a rule's state read those names as the set of rule STATES
    // they write, so a request supplying none of them is short of that parameter however it is
    // short of it: the member left out entirely, and the member carried with no entry. The
    // DELETE reads the same member as the rules it removes, so its own refusal names it.
    //
    // (operation, request, class, legacy query code, sentence)
    let rows: [(&str, Value, &str, &str, &str); 6] = [
        (
            "EnableInsightRules",
            json!({}),
            "MissingRequiredParameterException",
            "MissingParameter;Sender",
            "MISSING_RULE_STATES: The RuleStates parameter must be present.",
        ),
        (
            "DisableInsightRules",
            json!({}),
            "MissingRequiredParameterException",
            "MissingParameter;Sender",
            "MISSING_RULE_STATES: The RuleStates parameter must be present.",
        ),
        (
            "EnableInsightRules",
            json!({"RuleNames": []}),
            "InvalidParameterValueException",
            "InvalidParameterValue;Sender",
            "EMPTY_RULE_STATES: RuleStates cannot be an empty array.",
        ),
        (
            "DisableInsightRules",
            json!({"RuleNames": []}),
            "InvalidParameterValueException",
            "InvalidParameterValue;Sender",
            "EMPTY_RULE_STATES: RuleStates cannot be an empty array.",
        ),
        (
            "DeleteInsightRules",
            json!({}),
            "MissingRequiredParameterException",
            "MissingParameter;Sender",
            "MISSING_RULE_NAMES: The RuleNames parameter must be present.",
        ),
        (
            "DeleteInsightRules",
            json!({"RuleNames": []}),
            "InvalidParameterValueException",
            "InvalidParameterValue;Sender",
            "EMPTY_RULE_NAMES: RuleNames cannot be an empty array.",
        ),
    ];

    for (operation, request, class, query_code, message) in &rows {
        let case = format!("{operation} / {request}");
        let router = build_router();
        given_rule(&router, "untouched").await;

        let (status, headers, body) = call_in_query_mode(&router, operation, request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, *class),
            "case {case:?}: expected HTTP 400 {class}, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            *message,
            "case {case:?}: expected the sentence for the parameter the call reads, got {body}"
        );
        let reported = headers
            .get("x-amzn-query-error")
            .and_then(|value| value.to_str().ok());
        assert_eq!(
            reported,
            Some(*query_code),
            "case {case:?}: expected the query-error report of the class, got {reported:?}"
        );
        // A refused request changes no rule.
        let described = ok(&router, "DescribeInsightRules", &json!({})).await;
        let held: Vec<&str> = described
            .get("InsightRules")
            .and_then(Value::as_array)
            .map(|rules| {
                rules
                    .iter()
                    .filter_map(|rule| rule.get("Name").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            held,
            vec!["untouched"],
            "case {case:?}: a refused request must leave every rule where it was, got {described}"
        );
    }
}

#[tokio::test]
async fn a_managed_rule_batch_carrying_no_entry_is_refused_as_the_empty_batch() {
    // "A list of ManagedRules to enable." (`PutManagedInsightRulesInput$ManagedRules`, required)
    // — the member is required as the LIST it is, so a request carrying no entry of it has
    // supplied the empty batch: the same value whether the member was left out or sent empty,
    // and the same refusal.
    for request in [json!({}), json!({"ManagedRules": []})] {
        let case = format!("PutManagedInsightRules / {request}");
        let router = build_router();
        let (status, headers, body) =
            call_in_query_mode(&router, "PutManagedInsightRules", &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidParameterValueException"),
            "case {case:?}: expected HTTP 400 InvalidParameterValueException, got {status} with \
             {body}"
        );
        assert_eq!(
            error_message(&body),
            "EMPTY_MANAGED_RULES: ManagedRules cannot be an empty array.",
            "case {case:?}: expected the empty-batch sentence, got {body}"
        );
        let reported = headers
            .get("x-amzn-query-error")
            .and_then(|value| value.to_str().ok());
        assert_eq!(
            reported,
            Some("InvalidParameterValue;Sender"),
            "case {case:?}: expected the query-error report of the class, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_member_one_managed_rule_entry_went_short_of_is_reported_per_entry() {
    // Rows differ along WHICH member of the entry is missing and HOW it is missing: left out
    // entirely, and carried with no characters — both of them a parameter the entry supplied no
    // value for. The entry is identified by the TEMPLATE it asked to have enabled where it named
    // one, and by nothing where the member it went short of IS that template name.
    //
    // (case, the entry, the member the report names, the resource it names)
    let rows: [(&str, Value, &str, Option<&str>); 4] = [
        (
            "no TemplateName at all",
            managed_rule(None, Some(RESOURCE_ARN)),
            "TEMPLATE_NAME",
            None,
        ),
        (
            "a TemplateName with no characters",
            managed_rule(Some(""), Some(RESOURCE_ARN)),
            "TEMPLATE_NAME",
            None,
        ),
        (
            "no ResourceARN at all",
            managed_rule(Some(TEMPLATE), None),
            "RESOURCE_ARN",
            Some(TEMPLATE),
        ),
        (
            "a ResourceARN with no characters",
            managed_rule(Some(TEMPLATE), Some("")),
            "RESOURCE_ARN",
            Some(TEMPLATE),
        ),
    ];

    for (case, entry, member, resource) in &rows {
        let (router, engine) = build_router_with_engine();
        publish_managed_rule_template(&engine, TEMPLATE, RESOURCE_ARN);

        let put = ok(
            &router,
            "PutManagedInsightRules",
            &json!({"ManagedRules": [entry]}),
        )
        .await;
        assert_eq!(
            failures(&put),
            vec![missing_member_failure(member, *resource)],
            "case {case:?}: expected the entry reported back on a 200, got {put}"
        );
        // A reported entry enables nothing.
        let described = ok(&router, "DescribeInsightRules", &json!({})).await;
        assert_eq!(
            described
                .get("InsightRules")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(0),
            "case {case:?}: a reported entry must enable no rule, got {described}"
        );
    }
}

#[tokio::test]
async fn one_entry_short_of_a_member_leaves_the_rest_of_the_batch_enabled() {
    // The whole point of the per-entry report: a batch carrying a resolvable entry, an entry
    // with no template name, and a second resolvable entry enables the two it can and reports
    // the one it cannot, in request order.
    let (router, engine) = build_router_with_engine();
    publish_managed_rule_template(&engine, TEMPLATE, RESOURCE_ARN);
    publish_managed_rule_template(&engine, OTHER_TEMPLATE, RESOURCE_ARN);

    let put = ok(
        &router,
        "PutManagedInsightRules",
        &json!({"ManagedRules": [
            managed_rule(Some(TEMPLATE), Some(RESOURCE_ARN)),
            managed_rule(None, Some(RESOURCE_ARN)),
            managed_rule(Some(OTHER_TEMPLATE), Some(RESOURCE_ARN)),
        ]}),
    )
    .await;
    assert_eq!(
        failures(&put),
        vec![missing_member_failure("TEMPLATE_NAME", None)],
        "expected exactly the entry that went short reported back, got {put}"
    );

    // Read back through the listing that reports what a resource has enabled.
    let listed = ok(
        &router,
        "ListManagedInsightRules",
        &json!({"ResourceARN": RESOURCE_ARN}),
    )
    .await;
    let enabled: Vec<&str> = listed
        .get("ManagedRules")
        .and_then(Value::as_array)
        .map(|descriptions| {
            descriptions
                .iter()
                .filter(|description| description.pointer("/RuleState/RuleName").is_some())
                .filter_map(|description| description.get("TemplateName").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        enabled,
        vec![TEMPLATE, OTHER_TEMPLATE],
        "expected both resolvable entries enabled, got {listed}"
    );
}

/// The one `Failures` entry a batch reports for the member `code` names, identified by
/// `resource` where the entry named one.
fn missing_member_failure(code: &str, resource: Option<&str>) -> Value {
    let member = match code {
        "TEMPLATE_NAME" => "TemplateName",
        _ => "ResourceARN",
    };
    let mut entry = json!({
        "ExceptionType": "InvalidRequestException",
        "FailureCode": format!("MISSING_{code}"),
        "FailureDescription": format!("The {member} parameter must be present."),
    });
    if let Some(resource) = resource {
        entry["FailureResource"] = json!(resource);
    }
    entry
}

/// The template the managed-rule rows publish and enable.
const TEMPLATE: &str = "ServiceLogRule-DynamoDB";

/// A second one, for the row that mixes resolvable entries with one that went short.
const OTHER_TEMPLATE: &str = "ServiceLogRule-DynamoDB-Keys";

/// The resource those rows enable it for.
const RESOURCE_ARN: &str = "arn:aws:dynamodb:us-east-1:123456789012:table/Orders";

#[tokio::test]
async fn a_ranking_no_report_can_be_ordered_by_is_refused_as_that_value() {
    // "Determines what statistic to use to rank the contributors. Valid values are Sum and
    // Maximum." (`GetInsightRuleReportInput$OrderBy`) — rows differ along HOW the value misses
    // that set: a statistic the set does not name, one differing from a named one in case, a
    // value past the member's own 1..32 maximum, and one outside its printable-ASCII pattern.
    // Each is answered for the SET, not for the constraint it also broke.
    let past_the_maximum = "M".repeat(33);
    let rows: [&str; 4] = [
        "Average",
        "sum",
        past_the_maximum.as_str(),
        "Sum\trank",
    ];
    let router = build_router();
    given_rule(&router, "ranked-rule").await;

    for order_by in rows {
        let case = format!("OrderBy {order_by:?}");
        let mut request = report_request("ranked-rule");
        request["OrderBy"] = json!(order_by);
        let (status, headers, body) =
            call_in_query_mode(&router, "GetInsightRuleReport", &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidParameterValueException"),
            "case {case:?}: expected HTTP 400 InvalidParameterValueException, got {status} with \
             {body}"
        );
        assert_eq!(
            error_message(&body),
            format!(
                "INVALID_ORDER_BY: OrderBy parameter {order_by} is invalid. OrderBy can be Sum \
                 or Maximum."
            ),
            "case {case:?}: expected the coded sentence naming the two statistics, got {body}"
        );
        let reported = headers
            .get("x-amzn-query-error")
            .and_then(|value| value.to_str().ok());
        assert_eq!(
            reported,
            Some("InvalidParameterValue;Sender"),
            "case {case:?}: expected the query-error report of the class, got {reported:?}"
        );
    }

    // Both statistics the member names are served.
    for order_by in ["Sum", "Maximum"] {
        let mut request = report_request("ranked-rule");
        request["OrderBy"] = json!(order_by);
        let (status, body) = call(&router, "GetInsightRuleReport", &request).await;
        assert_eq!(
            status, 200,
            "case {order_by:?}: expected a named statistic to be served, got {status} {body}"
        );
    }
}

/// A `GetInsightRuleReport` request over one period, carrying every member the read requires.
fn report_request(name: &str) -> Value {
    json!({
        "RuleName": name,
        "StartTime": ANCHOR_SECS,
        "EndTime": ANCHOR_SECS + 60,
        "Period": 60,
    })
}

#[tokio::test]
async fn a_resource_the_managed_listing_cannot_match_is_answered_with_an_empty_listing() {
    // "The ARN of an Amazon Web Services resource that has managed Contributor Insights rules."
    // (`ListManagedInsightRulesInput$ResourceARN`) — the listing RESOLVES that value against the
    // catalog, so an ARN no published template answers to matches none and the answer is the
    // empty set. Rows differ along the LENGTH of the ARN: inside the member's modelled 1..1024
    // maximum, at it, one past it, and far past it — the bound is not what the listing judges.
    let bucket = |length: usize| -> String {
        let prefix = "arn:aws:s3:::";
        format!("{prefix}{}", "b".repeat(length - prefix.len()))
    };
    let rows: [(&str, String); 4] = [
        ("well inside the modelled maximum", bucket(64)),
        ("at the modelled maximum", bucket(1_024)),
        ("one past the modelled maximum", bucket(1_025)),
        ("far past the modelled maximum", bucket(4_096)),
    ];
    let (router, engine) = build_router_with_engine();
    publish_managed_rule_template(&engine, TEMPLATE, RESOURCE_ARN);

    for (case, resource_arn) in &rows {
        let (status, body) = call(
            &router,
            "ListManagedInsightRules",
            &json!({"ResourceARN": resource_arn}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to be served, got {status} with {body}"
        );
        assert_eq!(
            body.get("ManagedRules").and_then(Value::as_array),
            Some(&Vec::new()),
            "case {case:?}: expected the empty set of managed rules, got {body}"
        );
    }

    // The resource the catalog DOES publish for still reports its template, so the rows above
    // are an empty match and not an empty listing.
    let listed = ok(
        &router,
        "ListManagedInsightRules",
        &json!({"ResourceARN": RESOURCE_ARN}),
    )
    .await;
    let templates: Vec<&str> = listed
        .get("ManagedRules")
        .and_then(Value::as_array)
        .map(|descriptions| {
            descriptions
                .iter()
                .filter_map(|description| description.get("TemplateName").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        templates,
        vec![TEMPLATE],
        "expected the published template for the resource the catalog publishes for, got {listed}"
    );
}
