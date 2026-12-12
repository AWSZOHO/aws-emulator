// SPDX-License-Identifier: CC0-1.0

//! The closed RANGE an `AWS::SNS::Topic`'s schema states for the largest message the topic
//! publishes, end to end over the awsQuery wire.
//!
//! RULE: a number a declaration states for a property whose resource type's schema bounds it is
//! held to that bound BEFORE anything is provisioned — a number outside it fails the
//! pre-deployment validation, which reports the count of errors it found on the stack's own
//! `CREATE_FAILED` event and each error's own diagnosis (the member as a pointer into the
//! resource's property document, the number the declaration carried and the bound it broke) on
//! the validation result recorded for that resource, provisions nothing and settles the stack
//! `ROLLBACK_COMPLETE` — while a number the range admits, each published bound included, is
//! deployed and reads back in the service that owns the resource.
//!
//! Why it matters: a client that reads a deployment's events to learn WHY it failed has to be
//! able to tell a template the schema refuses outright from a resource that tried and was
//! refused where it was created; the first carries the validation summary and a property path,
//! the second the owning service's refusal.
//!
//! The rows differ along what the rule generalises over: which end of the range the number
//! breaks (the floor, the ceiling), by how much (one past it, far past it), the form the number
//! takes (a number, the TEXT of one, which is how a value that travelled through a template
//! parameter arrives), the numbers the range admits (each published bound, and one well inside),
//! and a value that is NO number at all — which this stage decides nothing about, so Amazon
//! SNS's own refusal of it is what the resource's event carries.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::ranged_properties::{
    SNS_TOPIC_MAX_MAXIMUM_MESSAGE_SIZE, SNS_TOPIC_MIN_MAXIMUM_MESSAGE_SIZE,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::SNS_TOPIC;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    call, create_stack, member, router, settled_stack, xml_blocks, xml_text, xml_texts, REGION,
};
use crate::stack_lifecycle::sns;
use crate::stack_resources::sns_arn;
use crate::validation_failure_reported_at_two_levels::validation_results;

/// The logical id every template below declares its topic under.
const LOGICAL_ID: &str = "Topic";

/// The property whose number the schema bounds, and the attribute Amazon SNS carries it as.
const PROPERTY: &str = "MaximumMessageSize";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's contract. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// What a stack reports for a failure of a pre-deployment validation: the count of errors the
/// stage found and where their detail is read. The sentence AWS words it in; the crate's own
/// spelling of it is `state::early_validation::validation_failure_summary`.
fn summary(errors: usize) -> String {
    format!(
        "Validation failed with {errors} error(s). Call DescribeEvents to retrieve the full \
         list of issues with resource and property details, resolve each error, then retry \
         the operation."
    )
}

/// How the schema validator words a number BELOW the `minimum` the property's schema states:
/// the member as a pointer into the resource's property document, the number the declaration
/// carried and the floor it is held to — the floor read off the catalogue the stage judges
/// against rather than restated here.
fn below_the_floor(value: &str) -> String {
    format!("#/{PROPERTY}: {value} is not greater or equal to {SNS_TOPIC_MIN_MAXIMUM_MESSAGE_SIZE}")
}

/// The same sentence for the other end of the range.
fn above_the_ceiling(value: &str) -> String {
    format!("#/{PROPERTY}: {value} is not less or equal to {SNS_TOPIC_MAX_MAXIMUM_MESSAGE_SIZE}")
}

/// What the row expects of the deployment.
enum Expected {
    /// The pre-deployment validation refuses the declaration with this sentence.
    Refused(String),
    /// The range admits the number, so the topic is created carrying it as its attribute.
    Deployed,
    /// This stage decides nothing about the value, so the resource is created — and the refusal
    /// the resource's own event carries is Amazon SNS's, which this row's fragment appears in.
    LeftToSns(String),
}

/// One row: the number the template states for the property, and what must come of it.
struct Row {
    case: &'static str,
    stack: String,
    topic: String,
    declared: Value,
    expected: Expected,
}

/// Every row, in the order the test drives them.
fn rows() -> Vec<Row> {
    let names = |index: usize| {
        (
            format!("sns-message-size-{index:02}"),
            format!("sns-message-size-topic-{index:02}"),
        )
    };
    let mut rows = Vec::new();
    let mut row = |case: &'static str, declared: Value, expected: Expected| {
        let (stack, topic) = names(rows.len() + 1);
        rows.push(Row {
            case,
            stack,
            topic,
            declared,
            expected,
        });
    };

    row(
        "a size far below the floor the schema states",
        json!(100),
        Expected::Refused(below_the_floor("100")),
    );
    row(
        "a size one byte below that floor",
        json!(SNS_TOPIC_MIN_MAXIMUM_MESSAGE_SIZE - 1),
        Expected::Refused(below_the_floor(
            &(SNS_TOPIC_MIN_MAXIMUM_MESSAGE_SIZE - 1).to_string(),
        )),
    );
    row(
        "the TEXT of a size below that floor, as a template parameter delivers one",
        json!("100"),
        Expected::Refused(below_the_floor("100")),
    );
    row(
        "a size far past the ceiling the schema states",
        json!(2_000_000),
        Expected::Refused(above_the_ceiling("2000000")),
    );
    row(
        "a size one byte past that ceiling",
        json!(SNS_TOPIC_MAX_MAXIMUM_MESSAGE_SIZE + 1),
        Expected::Refused(above_the_ceiling(
            &(SNS_TOPIC_MAX_MAXIMUM_MESSAGE_SIZE + 1).to_string(),
        )),
    );
    row(
        "a size that IS the floor",
        json!(SNS_TOPIC_MIN_MAXIMUM_MESSAGE_SIZE),
        Expected::Deployed,
    );
    row(
        "a size that IS the ceiling",
        json!(SNS_TOPIC_MAX_MAXIMUM_MESSAGE_SIZE),
        Expected::Deployed,
    );
    row(
        "a size well inside the range",
        json!(2_048),
        Expected::Deployed,
    );
    row(
        // No number at all: nothing this stage can hold to a bound either way, so the
        // declaration is deployed and Amazon SNS is what refuses the attribute — under the
        // `Attributes` member its create carried it in.
        "a size that is no number, which this stage judges nothing of",
        json!("many"),
        Expected::LeftToSns(format!(
            "Invalid parameter: Attributes Reason: {PROPERTY}: many is not an integer between \
             {SNS_TOPIC_MIN_MAXIMUM_MESSAGE_SIZE} and {SNS_TOPIC_MAX_MAXIMUM_MESSAGE_SIZE} bytes"
        )),
    );
    rows
}

/// The `ResourceStatusReason` of every stack-level `CREATE_FAILED` event of `stack` — the
/// surface a client reads a refused deployment's own verdict off.
async fn stack_failure_reasons(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<String> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| {
            xml_text(event, "LogicalResourceId").as_deref() == Some(stack)
                && xml_text(event, "ResourceStatus").as_deref()
                    == Some(resource_status::CREATE_FAILED)
        })
        .map(|event| xml_text(event, "ResourceStatusReason").unwrap_or_default())
        .collect()
}

/// The `ResourceStatusReason` of the topic's own `CREATE_FAILED` event, or the empty string
/// where the stack recorded none.
async fn resource_failure_reason(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .find(|event| {
            xml_text(event, "LogicalResourceId").as_deref() == Some(LOGICAL_ID)
                && xml_text(event, "ResourceStatus").as_deref()
                    == Some(resource_status::CREATE_FAILED)
        })
        .and_then(|event| xml_text(event, "ResourceStatusReason"))
        .unwrap_or_default()
}

/// The logical ids `ListStackResources` reports for `stack`, sorted.
async fn managed_resources(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<String> {
    let (code, body) = call(router, "ListStackResources", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListStackResources must answer 200, got {code} {body}"
    );
    let mut managed = xml_texts(&body, "LogicalResourceId");
    managed.sort();
    managed
}

/// The value Amazon SNS holds for the topic's `MaximumMessageSize`, or `None` where the topic
/// does not answer at all.
async fn held_message_size(router: &MultiServiceRouter, topic: &str) -> Option<String> {
    let (code, body) = sns(router, "GetTopicAttributes", &[("TopicArn", &sns_arn(topic))]).await;
    if code != 200 {
        return None;
    }
    xml_blocks(&body, "entry")
        .iter()
        .find(|entry| xml_text(entry, "key").as_deref() == Some(PROPERTY))
        .and_then(|entry| xml_text(entry, "value"))
}

/// Every row: a number outside the range the type's schema states is refused at the two levels a
/// pre-deployment failure is reported at, with no topic created for it, while a number the range
/// admits reaches Amazon SNS and reads back as the topic's own attribute.
#[tokio::test]
async fn a_message_size_outside_the_schemas_range_is_refused_before_provisioning() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let stack = row.stack.as_str();
        let template = json!({
            "Resources": {
                LOGICAL_ID: {
                    "Type": SNS_TOPIC,
                    "Properties": {"TopicName": row.topic, PROPERTY: row.declared},
                },
            },
        })
        .to_string();

        let (code, created) = create_stack(&router, stack, &template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the body declares a type AWS \
             publishes — got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        let expected_status = match row.expected {
            Expected::Deployed => status::CREATE_COMPLETE,
            _ => status::ROLLBACK_COMPLETE,
        };
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?} \
             ({described})"
        );

        let stack_reasons = stack_failure_reasons(&router, case, stack).await;
        let results = validation_results(&router, case, stack).await;
        let managed = managed_resources(&router, case, stack).await;
        let held = held_message_size(&router, &row.topic).await;

        match &row.expected {
            Expected::Refused(reason) => {
                // The SUMMARY, on the stack's own failure event: one error, and where its
                // detail is read.
                assert_eq!(
                    stack_reasons,
                    vec![summary(1)],
                    "case {case:?}: expected the stack to report the one error the stage \
                     collected, got {stack_reasons:?}"
                );
                // ...and the DETAIL, on the validation result of the resource nothing was done
                // to: the sentence and the element of the template it was applied to.
                assert_eq!(
                    results,
                    vec![vec![
                        LOGICAL_ID.to_string(),
                        SNS_TOPIC.to_string(),
                        VALIDATION_ERROR.to_string(),
                        PROPERTY_VALIDATION.to_string(),
                        "FAILED".to_string(),
                        "FAIL".to_string(),
                        reason.clone(),
                        format!("/Resources/{LOGICAL_ID}/Properties/{PROPERTY}"),
                    ]],
                    "case {case:?}: expected one validation result carrying {reason:?}, got \
                     {results:?}"
                );
                assert!(
                    managed.is_empty(),
                    "case {case:?}: a declaration refused before provisioning must leave the \
                     stack managing nothing, got {managed:?}"
                );
                assert_eq!(
                    held, None,
                    "case {case:?}: expected Amazon SNS to hold no topic under \
                     {:?}, got {held:?}",
                    row.topic
                );
            }
            Expected::Deployed => {
                assert!(
                    stack_reasons.is_empty(),
                    "case {case:?}: expected no failure event on the stack, got \
                     {stack_reasons:?}"
                );
                assert!(
                    results.is_empty(),
                    "case {case:?}: expected no validation result, got {results:?}"
                );
                assert_eq!(
                    managed,
                    vec![LOGICAL_ID.to_string()],
                    "case {case:?}: expected the stack to manage the topic it declared, got \
                     {managed:?}"
                );
                assert_eq!(
                    held.as_deref(),
                    Some(row.declared.to_string().trim_matches('"')),
                    "case {case:?}: expected Amazon SNS to hold the declared size, got {held:?}"
                );
            }
            Expected::LeftToSns(fragment) => {
                // Nothing of this stage: no validation result at all, and the stack's own
                // failure never carries the validation summary.
                assert!(
                    results.is_empty(),
                    "case {case:?}: expected the stage to judge nothing of a value that is no \
                     number, got {results:?}"
                );
                assert!(
                    !stack_reasons
                        .iter()
                        .any(|reason| reason.contains("Validation failed with")),
                    "case {case:?}: expected no pre-deployment verdict on the stack, got \
                     {stack_reasons:?}"
                );
                // The refusal is the owning service's, reported on the RESOURCE's own event and
                // under the member Amazon SNS read the value from.
                let reason = resource_failure_reason(&router, case, stack).await;
                assert!(
                    reason.contains(fragment.as_str()),
                    "case {case:?}: expected the resource's failure to carry Amazon SNS's \
                     sentence {fragment:?}, got {reason:?}"
                );
                assert_eq!(
                    held, None,
                    "case {case:?}: a create Amazon SNS refused must leave no topic under \
                     {:?}, got {held:?}",
                    row.topic
                );
            }
        }
    }
}
