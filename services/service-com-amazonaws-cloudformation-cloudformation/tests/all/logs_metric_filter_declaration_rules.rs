// SPDX-License-Identifier: CC0-1.0

//! What a declaration of an `AWS::Logs::*` resource is held to BEFORE and AT the call that
//! creates it, and which of the stack's tags the resource ends up carrying — end to end over
//! the awsQuery wire, with the CloudWatch Logs reads over that service's own awsJson1_1 wire.
//!
//! RULES under test, one per test below:
//!
//! * a member a type's schema does not state — in the property document or in a structure
//!   nested inside one of its properties — and a property that schema marks required and the
//!   declaration does not carry, fail the PRE-DEPLOYMENT validation: nothing is asked of the
//!   owning service, the stack rolls back, and the failure is reported as the validation it is
//!   (`Unsupported property [<member>]` / `Required property [<member>] not found`, at the
//!   pointer of the element judged);
//! * a value the MODEL of the call a provider is about to make does not admit is refused where
//!   that request is BUILT, so no call is made at all and the resource fails carrying the
//!   request validator's own envelope — the value it rejected, the member of the call it was
//!   built onto, and the expression that member admits;
//! * a property the schema marks READ-ONLY may be declared and is ignored, the resource being
//!   created as though the declaration had not carried it;
//! * a resource CloudFormation creates carries the stack's own tags AND the three
//!   `aws:cloudformation:*` records CloudFormation keeps about it, and a later deployment that
//!   states the stack's tags differently brings the resource's set into line.
//!
//! The rows of each table differ along what its rule generalises over: WHICH member is at
//! fault and at which depth (the document, a transformation inside a list-valued property, a
//! dimension inside one of those), which character the refused name carries, and whether a
//! declaration states a read-only property at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::logs_group_children_resources::logs;
use crate::stack_lifecycle::{
    call, create_stack, member, router, xml_blocks, xml_text, REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical ids every template here declares its resources under.
const GROUP_LOGICAL_ID: &str = "Group";
const FILTER_LOGICAL_ID: &str = "Filter";

/// The validation CloudFormation names for the stage that holds a declaration's properties to
/// what its type's contract requires and admits. Source:
/// `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// `OperationEvent$EventType` for a validation that reported an error, from the model's
/// `EventType` enum.
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `StackEvent$DetailedStatus` for an operation a pre-deployment validation failed, from the
/// model's `DetailedStatus` enum (`[CONFIGURATION_COMPLETE, VALIDATION_FAILED]`).
const DETAILED_STATUS_VALIDATION_FAILED: &str = "VALIDATION_FAILED";

/// The expression `PutMetricFilter$filterName` admits, as a request validator states it:
/// neither a colon nor a star, anywhere in the name. Source: that member's shape
/// (`FilterName`, `@pattern ^[^:*]*$`) as the CloudWatch Logs model declares it.
const FILTER_NAME_PATTERN: &str = "[^:*]*";

/// A template declaring one log group and one metric filter on it, the filter carrying
/// `properties` beside the group it names.
fn template(group: &str, properties: Value) -> String {
    let mut filter = json!({"LogGroupName": group});
    if let (Some(target), Some(stated)) = (filter.as_object_mut(), properties.as_object()) {
        for (member, value) in stated {
            target.insert(member.clone(), value.clone());
        }
    }
    json!({
        "Resources": {
            GROUP_LOGICAL_ID: {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {"LogGroupName": group},
            },
            FILTER_LOGICAL_ID: {
                "Type": "AWS::Logs::MetricFilter",
                "Properties": filter,
            },
        }
    })
    .to_string()
}

/// One transformation every well-formed declaration below carries.
fn transformation(extra: Value) -> Value {
    let mut carried = json!({
        "MetricName": "Errors",
        "MetricNamespace": "Service/Logs",
        "MetricValue": "1",
    });
    if let (Some(target), Some(stated)) = (carried.as_object_mut(), extra.as_object()) {
        for (member, value) in stated {
            target.insert(member.clone(), value.clone());
        }
    }
    carried
}

/// One row of the validation table: the case, the stack, the filter's declared properties, and
/// the reason and pointer the stage must report — `None` for a declaration it passes.
struct Refused {
    case: &'static str,
    stack: &'static str,
    properties: Value,
    reported: Option<(String, String)>,
}

/// The sentence the stage reports for a member a contract does not state. Source:
/// `state::property_validation::declared_properties::unsupported_property_reason`.
fn unsupported(member: &str) -> String {
    format!("Unsupported property [{member}]")
}

/// ...and the one it reports for a required member that is not there. Source:
/// `state::property_validation::missing_property_reason`.
fn required(member: &str) -> String {
    format!("Required property [{member}] not found")
}

/// The pointer into the submitted template one validation was applied at.
fn at(path: &str) -> String {
    format!("/Resources/{FILTER_LOGICAL_ID}/Properties{path}")
}

/// The rows: the member at fault at each depth a declaration of this type has, and the control
/// row whose every member the contract states.
fn refused_rows() -> Vec<Refused> {
    vec![
        Refused {
            case: "a filter carrying a tag set its type publishes no property for",
            stack: "logs-filter-rules-tags",
            properties: json!({
                "FilterPattern": "{ $.latency > 0 }",
                "MetricTransformations": [transformation(json!({}))],
                "Tags": [{"Key": "team", "Value": "ops"}],
            }),
            reported: Some((unsupported("Tags"), at("/Tags"))),
        },
        Refused {
            case: "a transformation carrying a member its own contract does not publish",
            stack: "logs-filter-rules-transformation",
            properties: json!({
                "FilterPattern": "{ $.latency > 0 }",
                "MetricTransformations": [transformation(json!({"StorageResolution": 1}))],
            }),
            reported: Some((
                unsupported("StorageResolution"),
                at("/MetricTransformations/0"),
            )),
        },
        Refused {
            case: "a dimension carrying the owning API's spelling of the pair",
            stack: "logs-filter-rules-dimension",
            properties: json!({
                "FilterPattern": "{ $.latency > 0 }",
                "MetricTransformations": [transformation(json!({
                    "Dimensions": [{"Name": "Stage", "Value": "$.stage"}],
                }))],
            }),
            // The members a structure REQUIRES are judged before the ones it has at all, so a
            // pair spelled the API's way is reported for the key it does not carry.
            reported: Some((
                required("Key"),
                at("/MetricTransformations/0/Dimensions/0"),
            )),
        },
        Refused {
            case: "a filter stating no pattern at all",
            stack: "logs-filter-rules-no-pattern",
            properties: json!({
                "MetricTransformations": [transformation(json!({}))],
            }),
            reported: Some((required("FilterPattern"), at(""))),
        },
        Refused {
            case: "a transformation stating no metric name",
            stack: "logs-filter-rules-no-metric-name",
            properties: json!({
                "FilterPattern": "{ $.latency > 0 }",
                "MetricTransformations": [json!({
                    "MetricNamespace": "Service/Logs",
                    "MetricValue": "1",
                })],
            }),
            reported: Some((
                required("MetricName"),
                at("/MetricTransformations/0"),
            )),
        },
        Refused {
            case: "a dimension stating a key and no value",
            stack: "logs-filter-rules-no-dimension-value",
            properties: json!({
                "FilterPattern": "{ $.latency > 0 }",
                "MetricTransformations": [transformation(json!({
                    "Dimensions": [{"Key": "Stage"}],
                }))],
            }),
            reported: Some((
                required("Value"),
                at("/MetricTransformations/0/Dimensions/0"),
            )),
        },
        Refused {
            case: "a filter every member of whose declaration the contract states",
            stack: "logs-filter-rules-deployed",
            properties: json!({
                "ApplyOnTransformedLogs": false,
                "FilterPattern": "{ $.latency > 0 }",
                "MetricTransformations": [transformation(json!({
                    "Unit": "Count",
                    "Dimensions": [{"Key": "Stage", "Value": "$.stage"}],
                }))],
            }),
            reported: None,
        },
    ]
}

/// RULE: a member a schema does not state, and a member it requires that the declaration does
/// not carry, fail the pre-deployment validation — wherever in the declaration they sit — and
/// a declaration the stage passes is deployed.
#[tokio::test]
async fn a_declaration_the_schema_refuses_rolls_the_stack_back() {
    for row in refused_rows() {
        // A router of its own per row: what each case is about is its own declaration.
        let router = router();
        let group = format!("{}-group", row.stack);
        let body = template(&group, row.properties.clone());

        let (code, created) = create_stack(&router, row.stack, &body, &[]).await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {created}",
            row.case
        );
        let expected_status = match row.reported {
            Some(_) => status::ROLLBACK_COMPLETE,
            None => status::CREATE_COMPLETE,
        };
        let settled =
            crate::harness::settled_stack_status(row.case, &router, REGION, row.stack).await;
        assert_eq!(
            settled, expected_status,
            "case {:?}: expected the stack to settle {expected_status}, got {settled:?}",
            row.case
        );

        // The detail of the failure: one validation result about the resource NOTHING was done
        // to, naming the validation, the member and the element of the template judged.
        let (code, events) = call(
            &router,
            "DescribeEvents",
            &[member("StackName", row.stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {:?}: the operation's events must be readable, got {code} {events}",
            row.case
        );
        let results: Vec<Vec<String>> = xml_blocks(&events, "member")
            .iter()
            .filter(|event| xml_text(event, "ValidationName").is_some())
            .map(|event| {
                [
                    "LogicalResourceId",
                    "EventType",
                    "ValidationName",
                    "ValidationStatusReason",
                    "ValidationPath",
                ]
                .iter()
                .map(|field| xml_text(event, field).unwrap_or_default())
                .collect()
            })
            .collect();
        let expected: Vec<Vec<String>> = row
            .reported
            .iter()
            .map(|(reason, path)| {
                vec![
                    FILTER_LOGICAL_ID.to_string(),
                    VALIDATION_ERROR.to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    reason.clone(),
                    path.clone(),
                ]
            })
            .collect();
        assert_eq!(
            results, expected,
            "case {:?}: expected the validation results {expected:?}, got {results:?}",
            row.case
        );

        // ...and the stack's own failure event, which is what a client reading the stream sees
        // of a failure CloudFormation caught before provisioning.
        let (code, stack_events) = call(
            &router,
            "DescribeStackEvents",
            &[member("StackName", row.stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {:?}: the stack's events must be readable, got {code} {stack_events}",
            row.case
        );
        let detailed: Vec<String> = xml_blocks(&stack_events, "member")
            .iter()
            .filter(|event| {
                xml_text(event, "LogicalResourceId").as_deref() == Some(row.stack)
                    && xml_text(event, "ResourceStatus").as_deref()
                        == Some(resource_status::CREATE_FAILED)
            })
            .map(|event| xml_text(event, "DetailedStatus").unwrap_or_default())
            .collect();
        let expected_detailed: Vec<String> = row
            .reported
            .iter()
            .map(|_| DETAILED_STATUS_VALIDATION_FAILED.to_string())
            .collect();
        assert_eq!(
            detailed, expected_detailed,
            "case {:?}: expected the stack's failure events to report \
             {expected_detailed:?}, got {stack_events}",
            row.case
        );

        // Nothing was put on the group either way the row goes: the refused declarations never
        // reached the owning service, and the one that deployed put its filter on the group it
        // named.
        let put = filters_on(&router, &group).await;
        let expected_put = usize::from(row.reported.is_none());
        assert_eq!(
            put.len(),
            expected_put,
            "case {:?}: expected {expected_put} filter(s) on {group}, got {put:?}",
            row.case
        );
    }
}

/// The names of the metric filters CloudWatch Logs holds on `group`.
async fn filters_on(router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let (status, document) = logs(
        router,
        "DescribeMetricFilters",
        &json!({"logGroupName": group}),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    document
        .get("metricFilters")
        .and_then(Value::as_array)
        .map(|filters| {
            filters
                .iter()
                .filter_map(|filter| {
                    filter
                        .get("filterName")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a filter name the model of the call does not admit is refused where that request is
/// BUILT — the resource fails with the request validator's own envelope, naming the value, the
/// member of the call and the expression it admits, and nothing is put on the group.
#[tokio::test]
async fn a_filter_name_outside_the_calls_own_class_fails_the_resource() {
    // (case, the name declared, whether the call's model admits it)
    let rows: &[(&str, &str, bool)] = &[
        ("a name carrying a colon", "logs-filter-name:invalid", false),
        ("a name carrying a star", "logs-filter-name*invalid", false),
        ("a name carrying both", "logs-filter*name:invalid", false),
        ("a name the expression admits", "logs-filter-name.ok", true),
    ];
    for (case, name, admitted) in rows {
        let router = router();
        let stack = "logs-filter-name-rules";
        let group = format!("{stack}-group");
        let body = template(
            &group,
            json!({
                "FilterName": name,
                "FilterPattern": "{ $.latency > 0 }",
                "MetricTransformations": [transformation(json!({}))],
            }),
        );

        let (code, created) = create_stack(&router, stack, &body, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let expected_status = if *admitted {
            status::CREATE_COMPLETE
        } else {
            status::ROLLBACK_COMPLETE
        };
        let settled = crate::harness::settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?}"
        );
        if *admitted {
            let put = filters_on(&router, &group).await;
            assert_eq!(
                put,
                vec![(*name).to_string()],
                "case {case:?}: expected the filter put under its declared name, got {put:?}"
            );
            continue;
        }

        let reason = crate::stack_lifecycle::resource_event_reason(
            &router,
            stack,
            FILTER_LOGICAL_ID,
            resource_status::CREATE_FAILED,
        )
        .await;
        let (quoted, class) = crate::harness::quoted_and_class(case, &reason);
        let expected = format!(
            "1 validation error detected: Value '{name}' at 'filterName' failed to satisfy \
             constraint: Member must satisfy regular expression pattern: {FILTER_NAME_PATTERN}"
        );
        assert_eq!(
            quoted, expected,
            "case {case:?}: expected the provider to report {expected:?}, got {reason:?}"
        );
        assert_eq!(
            class, "InvalidRequest",
            "case {case:?}: expected a refused request to be classed InvalidRequest, got \
             {reason:?}"
        );
        let put = filters_on(&router, &group).await;
        assert!(
            put.is_empty(),
            "case {case:?}: expected no filter on {group}, got {put:?}"
        );
    }
}

/// RULE: a property the type's schema marks READ-ONLY may be carried by a declaration and is
/// ignored — the group is created as though it had not — and the group carries the stack's own
/// tags plus the three records CloudFormation keeps about a resource it provisioned, which a
/// later deployment stating the stack's tags differently brings into line.
#[tokio::test]
async fn a_read_only_property_is_ignored_and_the_stack_tags_travel() {
    let case = "a group round-tripped with the ARN its own service minted";
    let router = router();
    let stack = "logs-group-read-only-arn";
    let group = format!("{stack}-group");
    // What a template that round-trips a DESCRIBED group carries: the ARN that service built,
    // which no member of any call accepts.
    let declared = json!({
        "Resources": {
            GROUP_LOGICAL_ID: {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {
                    "LogGroupName": group,
                    "Arn": format!(
                        "arn:aws:logs:{REGION}:000000000000:log-group:{group}:*"
                    ),
                    "Tags": [{"Key": "owner", "Value": "platform"}],
                },
            },
        }
    })
    .to_string();

    let (code, created) = create_stack(
        &router,
        stack,
        &declared,
        &[member("Tags.member.1.Key", "env"), member("Tags.member.1.Value", "v1")],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let settled = crate::harness::settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: a read-only property must not block the create, got {settled:?}"
    );

    let stack_id = stack_id_of(&router, case, stack).await;
    let provenance = |value: &str| {
        vec![
            ("aws:cloudformation:stack-name".to_string(), stack.to_string()),
            ("aws:cloudformation:stack-id".to_string(), stack_id.clone()),
            (
                "aws:cloudformation:logical-id".to_string(),
                GROUP_LOGICAL_ID.to_string(),
            ),
            ("env".to_string(), value.to_string()),
            ("owner".to_string(), "platform".to_string()),
        ]
    };
    let mut expected = provenance("v1");
    expected.sort();
    let held = group_tags(&router, &group).await;
    assert_eq!(
        held, expected,
        "case {case:?}: expected the group to carry {expected:?}, got {held:?}"
    );

    // ...and the stack's tags stated differently are a change to the resource they were
    // propagated to.
    let (code, updated) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", &declared),
            member("Tags.member.1.Key", "env"),
            member("Tags.member.1.Value", "v2"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200, got {code} {updated}"
    );
    let settled = crate::harness::settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the re-tagging update to complete, got {settled:?}"
    );
    let mut expected = provenance("v2");
    expected.sort();
    let held = group_tags(&router, &group).await;
    assert_eq!(
        held, expected,
        "case {case:?}: expected the group's tags brought into line as {expected:?}, got \
         {held:?}"
    );
}

/// The stack id `DescribeStacks` reports for `stack`, which one of the three records
/// CloudFormation keeps about a resource it provisioned carries.
async fn stack_id_of(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStacks must answer 200, got {code} {body}"
    );
    xml_text(&body, "StackId").unwrap_or_default()
}

/// The tag set CloudWatch Logs holds for the log group `name`, sorted, as that service's own
/// `ListTagsForResource` reports it.
async fn group_tags(router: &MultiServiceRouter, name: &str) -> Vec<(String, String)> {
    let arn = format!("arn:aws:logs:{REGION}:000000000000:log-group:{name}");
    let (status, document) = logs(
        router,
        "ListTagsForResource",
        &json!({"resourceArn": arn}),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    let mut held: Vec<(String, String)> = document
        .get("tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default();
    held.sort();
    held
}
