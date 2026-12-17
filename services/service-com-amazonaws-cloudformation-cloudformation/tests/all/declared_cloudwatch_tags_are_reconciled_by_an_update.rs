// SPDX-License-Identifier: CC0-1.0

//! The tags a stack-provisioned Amazon CloudWatch resource carries once the stack has UPDATED
//! its declaration IN PLACE — an `AWS::CloudWatch::Alarm`, an `AWS::CloudWatch::CompositeAlarm`
//! and an `AWS::CloudWatch::MetricStream`.
//!
//! RULE under test: **a template's `Tags` are the COMPLETE tag set CloudFormation keeps on the
//! resource, so a deployment that re-states them brings the live resource to exactly that set
//! through the owning service's own tagging calls** — every one of these types reaches
//! CloudWatch through a put whose `Tags` member applies only to the resource it CREATES
//! ("if you are using this operation to update an existing alarm, any tags you specify in this
//! parameter are ignored. To change the tags of an existing alarm, use TagResource or
//! UntagResource", `PutMetricAlarmInput$Tags` and `PutCompositeAlarmInput$Tags`; "If you're
//! using PutMetricStream to update an existing stream, you can't change the tags of the
//! existing stream", `PutMetricStreamInput$Tags`) — so after the update
//! `cloudwatch:ListTagsForResource` on the handle the stack publishes answers with the keys
//! the template and the stack now state and with no key either of them dropped, while the
//! three `aws:cloudformation:*` records CloudFormation keeps about a resource it manages,
//! being part of every deployment's set, are still there.
//!
//! The reported case deployed an alarm tagged `team=payments, tier=gold` and updated it to
//! `team=checkout`: the live alarm still answered with the old pair, so a caller that removed a
//! tag through a stack update believed it was gone while a policy keyed on it still matched.
//!
//! The rows differ along what the rule generalises over rather than restating that one
//! template: WHICH of the three CloudWatch types the template declares, and HOW the set moves
//! — a key dropped while another is re-valued, a key added, every declared key dropped, a set
//! left exactly as it was (nothing is called and nothing moves), and the change stated on the
//! STACK's own `Tags` rather than in the resource's declaration.
//!
//! No expected value is read out of the answer being checked: each tag set is computed from
//! what the row states, and every read is taken by the ARN the stack publishes, over
//! CloudWatch's own `awsJson1_0` wire through the one router `harness.rs` builds.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::cloudwatch_alarm_and_ecs_service_resources::cloudwatch;
use crate::dynamodb_table_resources::failure_reasons;
use crate::harness::{call, create_stack, member, router, settled_stack, xml_text, REGION};
use crate::lambda_function_stack_tags::tag_members;
use crate::stack_lifecycle::output_value;

/// The logical ids the templates here declare their resources under.
const WATCHED_ID: &str = "Watched";
const ROLL_UP_ID: &str = "RollUp";
const STREAM_ID: &str = "Stream";

/// The output every row reads the resource's ARN from — the handle CloudWatch's tagging calls
/// take ("The ARN format of an alarm is arn:aws:cloudwatch:Region:account-id:alarm:alarm-name
/// … The ARN format of a metric stream is
/// arn:aws:cloudwatch:Region:account-id:metric-stream/metric-stream-name",
/// `TagResourceInput$ResourceARN`).
const ARN_OUTPUT: &str = "ResourceArn";

/// The three tags CloudFormation records on every resource it manages, as its own
/// documentation names them (`crate::state::provisioning`'s `STACK_NAME_TAG` / `STACK_ID_TAG` /
/// `LOGICAL_ID_TAG`).
const STACK_NAME_TAG: &str = "aws:cloudformation:stack-name";
const STACK_ID_TAG: &str = "aws:cloudformation:stack-id";
const LOGICAL_ID_TAG: &str = "aws:cloudformation:logical-id";

/// Which CloudWatch type a row declares — the three the one rule covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    MetricAlarm,
    CompositeAlarm,
    MetricStream,
}

impl Kind {
    /// The logical id the tagged resource is declared under, which is also what
    /// `aws:cloudformation:logical-id` must carry for it.
    fn logical_id(self) -> &'static str {
        match self {
            Self::MetricAlarm => WATCHED_ID,
            Self::CompositeAlarm => ROLL_UP_ID,
            Self::MetricStream => STREAM_ID,
        }
    }
}

/// One row: the type, how the resource's own `Tags` move, how the stack's own `Tags` move, and
/// whether the second revision also changes a property BESIDE the tags.
///
/// A revision that changes nothing at all is no deployment — "No updates are to be performed" —
/// so the row whose tag sets agree on both sides states a configuration change instead, which is
/// what makes it the case where the reconciliation must leave the set exactly as it is.
struct Row {
    case: &'static str,
    stack: &'static str,
    kind: Kind,
    declared_before: &'static [(&'static str, &'static str)],
    declared_after: &'static [(&'static str, &'static str)],
    stack_tags_before: &'static [(&'static str, &'static str)],
    stack_tags_after: &'static [(&'static str, &'static str)],
    changes_configuration: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a metric alarm whose update drops a declared key and re-values the other",
        stack: "cw-tags-alarm-dropped",
        kind: Kind::MetricAlarm,
        declared_before: &[("team", "payments"), ("tier", "gold")],
        declared_after: &[("team", "checkout")],
        stack_tags_before: &[("owner-team", "platform")],
        stack_tags_after: &[("owner-team", "platform")],
        changes_configuration: false,
    },
    Row {
        case: "a metric alarm whose update adds a key to the set",
        stack: "cw-tags-alarm-added",
        kind: Kind::MetricAlarm,
        declared_before: &[("team", "checkout")],
        declared_after: &[("team", "checkout"), ("tier", "silver")],
        stack_tags_before: &[],
        stack_tags_after: &[],
        changes_configuration: false,
    },
    Row {
        case: "a metric alarm whose update declares no tags at all",
        stack: "cw-tags-alarm-emptied",
        kind: Kind::MetricAlarm,
        declared_before: &[("team", "payments"), ("tier", "gold")],
        declared_after: &[],
        stack_tags_before: &[],
        stack_tags_after: &[],
        changes_configuration: false,
    },
    Row {
        case: "a metric alarm whose update restates the same set beside a changed property",
        stack: "cw-tags-alarm-unchanged",
        kind: Kind::MetricAlarm,
        declared_before: &[("team", "checkout")],
        declared_after: &[("team", "checkout")],
        stack_tags_before: &[("environment", "test")],
        stack_tags_after: &[("environment", "test")],
        changes_configuration: true,
    },
    Row {
        case: "a metric alarm whose STACK drops a tag the resource never declared",
        stack: "cw-tags-alarm-stack-level",
        kind: Kind::MetricAlarm,
        declared_before: &[("team", "checkout")],
        declared_after: &[("team", "checkout")],
        stack_tags_before: &[("environment", "test"), ("retired-key", "yes")],
        stack_tags_after: &[("environment", "production")],
        changes_configuration: false,
    },
    Row {
        case: "a composite alarm whose update drops a declared key and re-values the other",
        stack: "cw-tags-composite-dropped",
        kind: Kind::CompositeAlarm,
        declared_before: &[("team", "payments"), ("tier", "gold")],
        declared_after: &[("team", "checkout")],
        stack_tags_before: &[("owner-team", "platform")],
        stack_tags_after: &[("owner-team", "platform")],
        changes_configuration: false,
    },
    Row {
        case: "a composite alarm whose update declares no tags at all",
        stack: "cw-tags-composite-emptied",
        kind: Kind::CompositeAlarm,
        declared_before: &[("tier", "gold")],
        declared_after: &[],
        stack_tags_before: &[],
        stack_tags_after: &[],
        changes_configuration: false,
    },
    Row {
        case: "a metric stream whose update drops a declared key and adds another",
        stack: "cw-tags-stream-dropped",
        kind: Kind::MetricStream,
        declared_before: &[("team", "payments"), ("tier", "gold")],
        declared_after: &[("team", "payments"), ("retention", "short")],
        stack_tags_before: &[("owner-team", "platform")],
        stack_tags_after: &[("owner-team", "observability")],
        changes_configuration: false,
    },
    Row {
        case: "a metric stream whose update declares no tags at all",
        stack: "cw-tags-stream-emptied",
        kind: Kind::MetricStream,
        declared_before: &[("team", "payments")],
        declared_after: &[],
        stack_tags_before: &[],
        stack_tags_after: &[],
        changes_configuration: false,
    },
    Row {
        case: "a metric stream whose update restates the same set beside a changed property",
        stack: "cw-tags-stream-unchanged",
        kind: Kind::MetricStream,
        declared_before: &[("team", "payments")],
        declared_after: &[("team", "payments")],
        stack_tags_before: &[("environment", "test")],
        stack_tags_after: &[("environment", "test")],
        changes_configuration: true,
    },
];

/// A declared `Tags` property as the `[{Key, Value}]` list a template writes it in.
fn declared_tags(tags: &[(&str, &str)]) -> Value {
    Value::Array(
        tags.iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// One row's template at the stated tag set: the resource the row's `kind` names, publishing
/// the ARN CloudWatch holds it under.
///
/// `revised` is the SECOND revision, which carries a changed property beside the tags for a row
/// that asks for one ([`Row::changes_configuration`]): an alarm's own `AlarmDescription`, which
/// `PutMetricAlarm` and `PutCompositeAlarm` each take, and a stream's `OutputFormat`, which
/// `PutMetricStream` does.
fn template(row: &Row, tags: &[(&str, &str)], revised: bool) -> String {
    let changed = revised && row.changes_configuration;
    let watched = json!({
        "Namespace": "Flint/Frames",
        "MetricName": format!("{}-errors", row.stack),
        "Statistic": "Sum",
        "Period": 60,
        "EvaluationPeriods": 1,
        "Threshold": 1.0,
        "ComparisonOperator": "GreaterThanThreshold",
    });
    let mut resources = serde_json::Map::new();
    match row.kind {
        Kind::MetricAlarm => {
            let mut properties = watched;
            if !tags.is_empty() {
                properties["Tags"] = declared_tags(tags);
            }
            if changed {
                properties["AlarmDescription"] = json!("the revised description");
            }
            resources.insert(
                WATCHED_ID.to_string(),
                json!({ "Type": "AWS::CloudWatch::Alarm", "Properties": properties }),
            );
        }
        Kind::CompositeAlarm => {
            // A composite alarm's rule is an expression over OTHER alarms, so the child the
            // rule names is declared beside it and referenced by the name the stack gave it.
            resources.insert(
                WATCHED_ID.to_string(),
                json!({ "Type": "AWS::CloudWatch::Alarm", "Properties": watched }),
            );
            let mut properties = json!({
                "AlarmRule": { "Fn::Sub": format!("ALARM(${{{WATCHED_ID}}})") },
            });
            if !tags.is_empty() {
                properties["Tags"] = declared_tags(tags);
            }
            if changed {
                properties["AlarmDescription"] = json!("the revised description");
            }
            resources.insert(
                ROLL_UP_ID.to_string(),
                json!({ "Type": "AWS::CloudWatch::CompositeAlarm", "Properties": properties }),
            );
        }
        Kind::MetricStream => {
            let mut properties = json!({
                "FirehoseArn": firehose_arn(row.stack),
                "RoleArn": role_arn(row.stack),
                // One of `MetricStreamOutputFormat`'s values
                // (`smithy_query(query="shape",shape="MetricStreamOutputFormat")`).
                "OutputFormat": if changed { "opentelemetry1.0" } else { "json" },
            });
            if !tags.is_empty() {
                properties["Tags"] = declared_tags(tags);
            }
            resources.insert(
                STREAM_ID.to_string(),
                json!({ "Type": "AWS::CloudWatch::MetricStream", "Properties": properties }),
            );
        }
    }
    json!({
        "Resources": Value::Object(resources),
        "Outputs": {
            ARN_OUTPUT: { "Value": { "Fn::GetAtt": [row.kind.logical_id(), "Arn"] } },
        },
    })
    .to_string()
}

/// The delivery stream a declared metric stream writes to, and the role it writes with: ARNs of
/// THIS account and Region, which is what `PutMetricStream` requires of both members ("the ARN
/// of the Amazon Kinesis Data Firehose delivery stream that is used by this metric stream").
pub(crate) fn firehose_arn(stack: &str) -> String {
    format!(
        "arn:aws:firehose:{REGION}:{}:deliverystream/{stack}",
        crate::stack_lifecycle::ACCOUNT_ID
    )
}

/// See [`firehose_arn`].
pub(crate) fn role_arn(stack: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{stack}-metric-stream",
        crate::stack_lifecycle::ACCOUNT_ID
    )
}

/// `cloudwatch:ListTagsForResource(ResourceARN)` as the map a client reads: the tags CloudWatch
/// holds on the resource right now.
pub(crate) async fn held_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (status, read) = cloudwatch(
        router,
        "ListTagsForResource",
        &json!({ "ResourceARN": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource({arn:?}) must answer 200, got {status} {read}"
    );
    read.get("Tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    Some((
                        tag.get("Key").and_then(Value::as_str)?.to_string(),
                        tag.get("Value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tag set the resource must end up carrying: the keys its declaration states, the keys the
/// stack states that the declaration does not, and the three records CloudFormation keeps about
/// the resource itself.
fn expected_tags(
    declared: &[(&str, &str)],
    stack_tags: &[(&str, &str)],
    stack: &str,
    stack_id: &str,
    logical_id: &str,
) -> BTreeMap<String, String> {
    let mut expected: BTreeMap<String, String> = BTreeMap::new();
    for (key, value) in stack_tags.iter().chain(declared) {
        expected.insert((*key).to_string(), (*value).to_string());
    }
    expected.insert(STACK_NAME_TAG.to_string(), stack.to_string());
    expected.insert(STACK_ID_TAG.to_string(), stack_id.to_string());
    expected.insert(LOGICAL_ID_TAG.to_string(), logical_id.to_string());
    expected
}

#[tokio::test]
async fn an_update_brings_a_cloudwatch_resource_to_the_declared_tag_set() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let logical_id = row.kind.logical_id();

        let created = template(row, row.declared_before, false);
        let (code, body) = create_stack(
            &router,
            row.stack,
            &created,
            &tag_members(row.stack_tags_before),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            !stack_id.is_empty(),
            "case {case:?}: expected CreateStack to report a StackId, got {body}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the create to complete, got {described} because {:?}",
            failure_reasons(&router, row.stack).await
        );
        let arn = output_value(&described, ARN_OUTPUT).unwrap_or_else(|| {
            panic!("case {case:?}: expected the stack to publish {ARN_OUTPUT}, got {described}")
        });

        // What the CREATE left on the resource, which is the set the update has to move.
        let held = held_tags(&router, case, &arn).await;
        let expected = expected_tags(
            row.declared_before,
            row.stack_tags_before,
            row.stack,
            &stack_id,
            logical_id,
        );
        assert_eq!(
            held, expected,
            "case {case:?}: the created resource ({arn:?}) must carry {expected:?}, got {held:?}"
        );

        let revised = template(row, row.declared_after, true);
        let mut members = vec![
            member("StackName", row.stack),
            member("TemplateBody", &revised),
        ];
        members.extend(tag_members(row.stack_tags_after));
        let (code, body) = call(&router, "UpdateStack", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must be accepted, got {code} {body}"
        );
        let redescribed = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&redescribed, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: expected the update to complete, got {redescribed} because {:?}",
            failure_reasons(&router, row.stack).await
        );

        // The update was IN PLACE: the handle the stack publishes did not move...
        let republished = output_value(&redescribed, ARN_OUTPUT).unwrap_or_default();
        assert_eq!(
            republished, arn,
            "case {case:?}: an in-place update keeps the ARN the stack published ({arn:?}), got \
             {republished:?}"
        );

        // ...and THE RULE: the live resource carries exactly the set the updated template and
        // the update's own stack tags state, with CloudFormation's three records still on it.
        let held = held_tags(&router, case, &arn).await;
        let expected = expected_tags(
            row.declared_after,
            row.stack_tags_after,
            row.stack,
            &stack_id,
            logical_id,
        );
        assert_eq!(
            held, expected,
            "case {case:?}: after the update the resource ({arn:?}) must carry {expected:?}, got \
             {held:?}"
        );
    }
}
