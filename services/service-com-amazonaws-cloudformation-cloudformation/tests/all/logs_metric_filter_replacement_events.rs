// SPDX-License-Identifier: CC0-1.0

//! The event stream a REPLACEMENT of an `AWS::Logs::MetricFilter` leaves on the resource it
//! replaces, over the awsQuery wire with Amazon CloudWatch Logs mounted beside CloudFormation
//! on one engine.
//!
//! RULE under test: **a replacement CloudFormation carries out by DELETING the resource it
//! replaces before creating the one that replaces it reports every step of that on the logical
//! resource's own event stream — the update opening on the instance it still has, the delete
//! pair of that instance, the create of the instance replacing it, and the update's own close —
//! and reports it on the attempt AND on the rollback of a failed attempt: a create that fails
//! is reported as the failed CREATE it was before the resource's update closes failed, and the
//! rollback that puts the resource back is the same replacement in the other direction.**
//!
//! A metric filter is in that position because it PUBLISHES a metric from the events of its
//! group that match it: two filters of one logical resource on one group would both match the
//! same events for as long as they both existed, and publish the same transformation twice.
//!
//! Why it matters: the event stream is the only record of what CloudFormation did to a
//! resource. A client reading only `UPDATE_IN_PROGRESS` and `UPDATE_FAILED` cannot see that the
//! filter it had was removed and never replaced, and a rollback that re-created it is
//! indistinguishable from one that never touched the resource at all.
//!
//! The rows differ along what the rule generalises over: whether the resource was named by
//! CloudFormation or by the template, and what the replacement is asked by — a name the template
//! states for the first time, a different name, and the group the filter lives in, which is the
//! type's other create-only property. The POSITIVE CONTROL is inside each row: the same filter
//! is first changed in a property the owning service's own put carries, which is applied in
//! place and reports the in-place pair alone.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::quoted_and_class;
use crate::logs_group_children_resources::logs;
use crate::stack_lifecycle::{
    call, create_stack, member, resource_event_reason, resource_event_statuses, router,
    settled_stack, xml_text,
};

/// The logical id of the filter every row declares, and of the two groups it may live in.
const FILTER: &str = "Filter";
const GROUP: &str = "Group";
const OTHER_GROUP: &str = "OtherGroup";

const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const UPDATE_IN_PROGRESS: &str = "UPDATE_IN_PROGRESS";

/// The transitions a replacement that deletes first reports, in the order CloudFormation makes
/// them: the logical resource's update opens on the instance it has, that instance is deleted,
/// the one replacing it is created, and the update closes.
const REPLACED: &[&str] = &[
    "UPDATE_IN_PROGRESS",
    "DELETE_IN_PROGRESS",
    "DELETE_COMPLETE",
    "CREATE_IN_PROGRESS",
    "CREATE_COMPLETE",
    "UPDATE_COMPLETE",
];

/// The same replacement where the create of the instance replacing the deleted one FAILED: the
/// create's own failure, and then the logical resource's update closing on its own.
const REPLACEMENT_FAILED: &[&str] = &[
    "UPDATE_IN_PROGRESS",
    "DELETE_IN_PROGRESS",
    "DELETE_COMPLETE",
    "CREATE_IN_PROGRESS",
    "CREATE_FAILED",
    "UPDATE_FAILED",
];

/// A filter name no name of that service may carry: `PutMetricFilter$filterName` admits neither
/// a colon nor an asterisk (`smithy_query(query="shape",shape="FilterName")`), so a declaration
/// stating one describes a filter that cannot be put at all — the create of the replacement
/// FAILS, which is the half of the rule a failed replacement is about.
const INVALID_FILTER_NAME: &str = "renamed:filter*";

/// The `HandlerErrorCode` class a refused REQUEST is reported under, one of the model's own
/// `HandlerErrorCode` values.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The three patterns the rows declare in turn: the one the create states, the one the in-place
/// update states, and the one the REPLACING update states — each a pattern the owning service
/// reads, so what a row's failure is about is never the pattern.
const CREATED_PATTERN: &str = "{ $.latency > 0 }";
const IN_PLACE_PATTERN: &str = "{ $.latency > 1 }";
const REPLACING_PATTERN: &str = "{ $.latency > 2 }";

/// The properties one row declares for its filter: the group it lives in, the pattern it
/// matches, the transformation it publishes and, where the row states one, its own name.
fn properties(group: &str, pattern: &str, name: Option<&str>) -> Value {
    let mut properties = json!({
        "LogGroupName": {"Ref": group},
        "FilterPattern": pattern,
        "MetricTransformations": [{
            "MetricName": "Errors",
            "MetricNamespace": "Platform/Logs",
            "MetricValue": "1"
        }]
    });
    if let Some(name) = name {
        properties["FilterName"] = json!(name);
    }
    properties
}

/// The template one row deploys: two log groups the filter may live in, and the filter.
fn template(group: &str, filter: Value) -> String {
    json!({"Resources": {
        GROUP: {
            "Type": "AWS::Logs::LogGroup",
            "Properties": {"LogGroupName": group}
        },
        OTHER_GROUP: {
            "Type": "AWS::Logs::LogGroup",
            "Properties": {"LogGroupName": format!("{group}-other")}
        },
        FILTER: {"Type": "AWS::Logs::MetricFilter", "Properties": filter}
    }})
    .to_string()
}

/// The metric filters Amazon CloudWatch Logs itself holds on `group`, each as its name beside
/// the pattern in force on it, read over that service's own wire.
async fn held_filters(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Vec<(String, String)> {
    let (status, answered) = logs(
        router,
        "DescribeMetricFilters",
        &json!({"logGroupName": group}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeMetricFilters must answer 200, got {status} {answered}"
    );
    answered
        .get("metricFilters")
        .and_then(Value::as_array)
        .map(|filters| {
            filters
                .iter()
                .map(|filter| {
                    let text = |member| {
                        filter
                            .get(member)
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    };
                    (text("filterName"), text("filterPattern"))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `UpdateStack` with a template body, asserted to be ACCEPTED: the verdict on the new
/// declaration is reached on the stack's own timeline.
async fn update_stack(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) {
    let (status, answered) = call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", body)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {status} {answered}"
    );
}

/// The statuses the filter's stream carries for the transitions AFTER the first `count` of
/// them, oldest first — `DescribeStackEvents` reports newest first, and what each row asserts
/// is the stretch its replacing update added.
async fn transitions_after(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    count: usize,
) -> Vec<String> {
    let mut statuses = resource_event_statuses(router, case, stack, FILTER).await;
    statuses.reverse();
    statuses.split_off(count.min(statuses.len()))
}

/// One row: what the create declares for the filter, and the declaration whose replacement is
/// asked for.
struct Row {
    case: &'static str,
    stack: &'static str,
    group: &'static str,
    /// The filter's own name on the create, or `None` to leave it to CloudFormation.
    created_name: Option<&'static str>,
    /// The name the replacing update declares.
    replacing_name: Option<&'static str>,
    /// The group the replacing update declares the filter in.
    replacing_group: &'static str,
    /// Whether the owning service can put the filter the replacing update declares.
    creatable: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape of the defect: an unnamed filter renamed to a name that
            // service will not take, so the create of the replacement fails.
            case: "an unnamed filter given a name no filter may carry",
            stack: "logs-filter-invalid-rename",
            group: "logs-filter-invalid-rename-group",
            created_name: None,
            replacing_name: Some(INVALID_FILTER_NAME),
            replacing_group: GROUP,
            creatable: false,
        },
        Row {
            case: "an unnamed filter given a name of its own",
            stack: "logs-filter-named",
            group: "logs-filter-named-group",
            created_name: None,
            replacing_name: Some("logs-filter-named-renamed"),
            replacing_group: GROUP,
            creatable: true,
        },
        Row {
            case: "a named filter renamed",
            stack: "logs-filter-renamed",
            group: "logs-filter-renamed-group",
            created_name: Some("logs-filter-renamed-first"),
            replacing_name: Some("logs-filter-renamed-second"),
            replacing_group: GROUP,
            creatable: true,
        },
        Row {
            case: "a named filter moved to another group",
            stack: "logs-filter-moved",
            group: "logs-filter-moved-group",
            created_name: Some("logs-filter-moved-filter"),
            replacing_name: Some("logs-filter-moved-filter"),
            replacing_group: OTHER_GROUP,
            creatable: true,
        },
    ]
}

#[tokio::test]
async fn a_replaced_metric_filter_reports_the_delete_and_create_of_every_attempt() {
    for row in rows() {
        let case = row.case;
        let router = router();

        let deployed = template(
            row.group,
            properties(GROUP, CREATED_PATTERN, row.created_name),
        );
        let (status, created) = create_stack(&router, row.stack, &deployed, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} {created}"
        );
        let body = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the filter to be created, got {body}"
        );
        let put = held_filters(&router, case, row.group).await;
        assert_eq!(
            put.iter()
                .map(|(_, pattern)| pattern.as_str())
                .collect::<Vec<&str>>(),
            vec![CREATED_PATTERN],
            "case {case:?}: expected exactly the declared filter on the group, got {put:?}"
        );

        // The POSITIVE CONTROL: a change the owning service's own put carries is applied IN
        // PLACE, which is the in-place pair and nothing else.
        let created_transitions = resource_event_statuses(&router, case, row.stack, FILTER)
            .await
            .len();
        let in_place = template(
            row.group,
            properties(GROUP, IN_PLACE_PATTERN, row.created_name),
        );
        update_stack(&router, case, row.stack, &in_place).await;
        let body = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some(UPDATE_COMPLETE),
            "case {case:?}: expected the in-place change to be applied, got {body}"
        );
        let reported = transitions_after(&router, case, row.stack, created_transitions).await;
        assert_eq!(
            reported,
            vec![UPDATE_IN_PROGRESS.to_string(), UPDATE_COMPLETE.to_string()],
            "case {case:?}: expected the in-place pair alone, got {reported:?}"
        );

        // ...and the replacement, whose every step the resource's own stream carries.
        let before = resource_event_statuses(&router, case, row.stack, FILTER)
            .await
            .len();
        let replacing = template(
            row.group,
            properties(row.replacing_group, REPLACING_PATTERN, row.replacing_name),
        );
        update_stack(&router, case, row.stack, &replacing).await;
        settled_stack(&router, case, row.stack).await;
        let reported = transitions_after(&router, case, row.stack, before).await;
        let expected: Vec<String> = if row.creatable {
            REPLACED.iter().map(ToString::to_string).collect()
        } else {
            // The failed attempt, and then the rollback putting the resource back — which is
            // the same replacement in the other direction.
            REPLACEMENT_FAILED
                .iter()
                .chain(REPLACED.iter())
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the replacement's own transitions {expected:?}, got \
             {reported:?}"
        );
        if !row.creatable {
            // ...and the create that failed reports the refusal of the REQUEST as the validator
            // that holds a request to the constraints its call's model declares words it: the
            // value it rejected, the member of the call it was built onto and the expression
            // that member admits, under the class such a failure falls in. Nothing was asked of
            // the owning service — the request never reached it
            // (`logs_metric_filter_declaration_rules.rs` owns that rule).
            let reason =
                resource_event_reason(&router, row.stack, FILTER, "CREATE_FAILED").await;
            let (quoted, class) = quoted_and_class(case, &reason);
            assert_eq!(
                class, INVALID_REQUEST,
                "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?} in {reason:?}"
            );
            let expected = format!(
                "1 validation error detected: Value '{INVALID_FILTER_NAME}' at 'filterName' \
                 failed to satisfy constraint: Member must satisfy regular expression pattern: \
                 [^:*]*"
            );
            assert_eq!(
                quoted, expected,
                "case {case:?}: expected the refused request to be reported as {expected:?}, \
                 got {quoted:?}"
            );
        }

        // What the services really hold afterwards: one filter, under the name in force.
        let on_group = held_filters(&router, case, row.group).await;
        let on_other = held_filters(&router, case, &format!("{}-other", row.group)).await;
        let (expected_group, expected_other) = match (row.creatable, row.replacing_group) {
            (true, OTHER_GROUP) => (0, 1),
            (true, _) => (1, 0),
            // The rollback put the filter back in the group it was in.
            (false, _) => (1, 0),
        };
        assert_eq!(
            (on_group.len(), on_other.len()),
            (expected_group, expected_other),
            "case {case:?}: expected the filter to be held once, in the group in force, got \
             {on_group:?} and {on_other:?}"
        );
        // ...carrying the configuration the deployment in force asked for: the replacement was
        // created with the declaration that replaced the old one, and a rollback put back the
        // declaration that was in force before it.
        let in_force = match (row.creatable, row.replacing_group) {
            (true, OTHER_GROUP) => on_other.first(),
            _ => on_group.first(),
        };
        let expected_pattern = if row.creatable {
            REPLACING_PATTERN
        } else {
            IN_PLACE_PATTERN
        };
        assert_eq!(
            in_force.map(|(_, pattern)| pattern.as_str()),
            Some(expected_pattern),
            "case {case:?}: expected the filter in force to carry {expected_pattern:?}, got \
             {in_force:?}"
        );
    }
}
