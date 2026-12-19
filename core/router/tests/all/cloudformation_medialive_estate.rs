// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares AWS Elemental MediaLive resources deploys: the monitoring
//! templates and their groups, the MediaLive Anywhere network, cluster and channel placement
//! group, the SDI source, the signal map, and the INPUT and CHANNEL a live-video workflow is made
//! of are each created in MediaLive's own control plane — and deleting the stack takes every one
//! of them away.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is DEPLOYED by calling the service that OWNS the type — so the handle the
//! stack publishes (`Ref`) is the identifier that service minted, the ARN the type publishes is
//! the one it answered with, and the resource is one that service's own reads report.** Two crates
//! have to agree for that to hold (CloudFormation submits the template and makes the calls, and
//! MediaLive serves the eleven `AWS::MediaLive::*` types), so the suite lives here: a crate-local
//! test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: WHICH of the types a body declares and
//! how deep in an estate it sits, whether a declaration names its parent by `Ref` or by a literal
//! identifier, which published return value an output reads (`Ref`, `Fn::GetAtt Arn`,
//! `Fn::GetAtt Id`), the template spelling (JSON with long-form intrinsics, YAML with the
//! short-form tags), whether the type's identity is one identifier or the PAIR MediaLive addresses
//! it by, and whether the resource is one MediaLive brings up through a transient state.
//!
//! Nothing here waits a fixed time: a stack's transition and MediaLive's own coming-up states are
//! clock-owed, so every wait polls the condition until it holds or a generous deadline passes
//! ([`poll_until`], [`settled_stack`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery percent-encoder and the XML readers every awsQuery suite in this crate shares,
// written once in `all/query_wire.rs` so no suite re-derives the encoding or the reading its
// assertions depend on.
use crate::query_wire::{elements, form_encode, opt_element, outputs_of};

/// The region every request here is signed for, and so the region the stacks and the resources
/// they deploy belong to.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// How long a clock-owed transition is waited for before the wait is a failure: generously more
/// than the span a stack or a MediaLive resource owes, so a loaded host still reaches the
/// condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// MediaLive's signing name, which is also its ARN namespace (`sigv4Name: medialive`,
/// `awsService.arnNamespace: medialive`).
const MEDIALIVE: &str = "medialive";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with, which
/// is what the defect this suite pins answered for types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The resource types under test.
const ALARM_TEMPLATE_GROUP_TYPE: &str = "AWS::MediaLive::CloudWatchAlarmTemplateGroup";
const ALARM_TEMPLATE_TYPE: &str = "AWS::MediaLive::CloudWatchAlarmTemplate";
const RULE_TEMPLATE_GROUP_TYPE: &str = "AWS::MediaLive::EventBridgeRuleTemplateGroup";
const RULE_TEMPLATE_TYPE: &str = "AWS::MediaLive::EventBridgeRuleTemplate";
const SIGNAL_MAP_TYPE: &str = "AWS::MediaLive::SignalMap";
const NETWORK_TYPE: &str = "AWS::MediaLive::Network";
const CLUSTER_TYPE: &str = "AWS::MediaLive::Cluster";
const CHANNEL_PLACEMENT_GROUP_TYPE: &str = "AWS::MediaLive::ChannelPlacementGroup";
const SDI_SOURCE_TYPE: &str = "AWS::MediaLive::SdiSource";
const INPUT_TYPE: &str = "AWS::MediaLive::Input";
const CHANNEL_TYPE: &str = "AWS::MediaLive::Channel";

/// Build the emulator with the two services this suite exercises, on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation, and the AWS Elemental MediaLive control
/// plane the stack calls for its `AWS::MediaLive::*` types.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_medialive_medialive::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes the
/// request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=00000000"
    )
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one MediaLive operation over the method and URI its own `@http` binding names.
async fn medialive(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|document| document.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{MEDIALIVE}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(MEDIALIVE))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One MediaLive GET, answered as the document that service reported.
async fn read(router: &MultiServiceRouter, case: &str, what: &str, uri: &str) -> Value {
    let (status, answered) = medialive(router, "GET", uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 reading {what} at {uri}, got {status} with {answered}"
    );
    answered
}

/// Look again until `condition` holds or [`SETTLE_DEADLINE`] passes, panicking with `case` and
/// whatever the last look saw.
///
/// Every wait in this suite goes through here: what is being waited for is a CONDITION the clock
/// makes true, never an elapsed time, so nothing in this file sleeps for a span and then asserts.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F) -> String
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return seen;
        }
        if Instant::now() >= deadline {
            panic!("case {case:?}: timed out waiting for {waiting_for}; last saw {seen}");
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether a stack status is one a deployment STOPS in, rather than one it is passing through:
/// CloudFormation's own statuses end in `_IN_PROGRESS` while work is outstanding.
fn is_terminal(stack_status: &str) -> bool {
    stack_status.ends_with("_COMPLETE") || stack_status.ends_with("_FAILED")
}

/// Poll `DescribeStacks` until the stack rests in a terminal status, or until CloudFormation stops
/// reporting it at all — which the rollback of a create that never completed and a deletion that
/// did both reach — and answer the last body either way.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    poll_until(case, "the stack to rest in a terminal status", || async {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        if status != 200 {
            return (true, body);
        }
        let settled = opt_element(&body, "StackStatus").is_some_and(|it| is_terminal(&it));
        (settled, body)
    })
    .await
}

/// Every reason the stack's own events carry, which is what says WHICH resource failed and what the
/// service that owns it answered. Read only to word a failed assertion.
async fn stack_event_reasons(router: &MultiServiceRouter, stack_name: &str) -> Vec<(String, String)> {
    let (_, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    elements(&body, "LogicalResourceId")
        .into_iter()
        .zip(elements(&body, "ResourceStatusReason"))
        .collect()
}

/// Create a stack, wait for it to settle and answer the `DescribeStacks` body, asserting the submit
/// was admitted and the create completed.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every AWS Elemental MediaLive type to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let settled = settled_stack(router, case, stack_name).await;
    assert_eq!(
        opt_element(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create of {stack_name} to complete, got {settled} with \
         failure reasons {:?}",
        stack_event_reasons(router, stack_name).await
    );
    settled
}

/// Delete a stack and wait for CloudFormation to report the deletion done.
async fn delete_and_settle(router: &MultiServiceRouter, case: &str, stack_name: &str) {
    let (status, deleted) =
        cloudformation(router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack for {stack_name}, got {status} with \
         body {deleted}"
    );
    let settled = settled_stack(router, case, stack_name).await;
    assert!(
        !settled.contains("DELETE_FAILED"),
        "case {case:?}: expected {stack_name} to delete, got {settled} with failure reasons {:?}",
        stack_event_reasons(router, stack_name).await
    );
}

/// One output the stack must report, as the text it carries.
fn published(case: &str, body: &str, key: &str) -> String {
    outputs_of(body)
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
        .clone()
}

/// The ARN of an Amazon SNS topic in this account and region, which is what MediaLive admits as
/// the target of a rule template ("eventTargets.arn must be the ARN of an SNS topic or a
/// CloudWatch log group").
fn sns_topic_arn(name: &str) -> String {
    format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:{name}")
}

/// The monitoring estate: an alarm template group with the template inside it, and an EventBridge
/// rule template group with the template inside it, each template naming its group by `Ref`.
///
/// Both families are read back through MediaLive's own gets and listings by the identity the stack
/// published, and deleting the stack takes all four away.
#[tokio::test]
async fn a_deployed_medialive_monitoring_estate_is_held_by_medialive() {
    let case = "an alarm template group and template beside a rule template group and template";
    let router = build_router();
    let stack = "medialive-monitoring-estate";
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "AlarmGroup": {
                "Type": ALARM_TEMPLATE_GROUP_TYPE,
                "Properties": {"Name": "estate-alarm-group", "Description": "the alarm group"},
            },
            "AlarmTemplate": {
                "Type": ALARM_TEMPLATE_TYPE,
                "Properties": {
                    "Name": "estate-alarm-template",
                    "GroupIdentifier": {"Ref": "AlarmGroup"},
                    "ComparisonOperator": "GreaterThanThreshold",
                    "EvaluationPeriods": 5,
                    "MetricName": "4xxErrorRate",
                    "Period": 60,
                    "Statistic": "Average",
                    "TargetResourceType": "CLOUDFRONT_DISTRIBUTION",
                    "Threshold": 10.0,
                    "TreatMissingData": "notBreaching",
                },
            },
            "RuleGroup": {
                "Type": RULE_TEMPLATE_GROUP_TYPE,
                "Properties": {"Name": "estate-rule-group"},
            },
            "RuleTemplate": {
                "Type": RULE_TEMPLATE_TYPE,
                "Properties": {
                    "Name": "estate-rule-template",
                    "GroupIdentifier": {"Ref": "RuleGroup"},
                    "EventType": "MEDIALIVE_CHANNEL_STATE_CHANGE",
                    "EventTargets": [{"Arn": sns_topic_arn("estate-topic")}],
                },
            },
        },
        "Outputs": {
            "AlarmGroupRef": {"Value": {"Ref": "AlarmGroup"}},
            "AlarmTemplateRef": {"Value": {"Ref": "AlarmTemplate"}},
            "AlarmTemplateArn": {"Value": {"Fn::GetAtt": ["AlarmTemplate", "Arn"]}},
            "RuleGroupRef": {"Value": {"Ref": "RuleGroup"}},
            "RuleTemplateRef": {"Value": {"Ref": "RuleTemplate"}},
            "RuleTemplateArn": {"Value": {"Fn::GetAtt": ["RuleTemplate", "Arn"]}},
        },
    })
    .to_string();

    let settled = create_and_settle(&router, case, stack, &template).await;
    let alarm_group = published(case, &settled, "AlarmGroupRef");
    let alarm_template = published(case, &settled, "AlarmTemplateRef");
    let alarm_template_arn = published(case, &settled, "AlarmTemplateArn");
    let rule_group = published(case, &settled, "RuleGroupRef");
    let rule_template = published(case, &settled, "RuleTemplateRef");
    let rule_template_arn = published(case, &settled, "RuleTemplateArn");

    // The alarm template really exists in MediaLive, under the identity the stack published, with
    // the values the declaration asked for and the group its `Ref` resolved to.
    let read_alarm = read(
        &router,
        case,
        "the alarm template",
        &format!("/prod/cloudwatch-alarm-templates/{alarm_template}"),
    )
    .await;
    assert_eq!(
        (
            read_alarm.get("name").and_then(Value::as_str),
            read_alarm.get("comparisonOperator").and_then(Value::as_str),
            read_alarm.get("evaluationPeriods").and_then(Value::as_i64),
            read_alarm.get("period").and_then(Value::as_i64),
            read_alarm.get("threshold").and_then(Value::as_f64),
            read_alarm.get("groupId").and_then(Value::as_str),
            read_alarm.get("arn").and_then(Value::as_str),
        ),
        (
            Some("estate-alarm-template"),
            Some("GreaterThanThreshold"),
            Some(5),
            Some(60),
            Some(10.0),
            Some(alarm_group.as_str()),
            Some(alarm_template_arn.as_str()),
        ),
        "case {case:?}: expected the alarm template the declaration asked for, got {read_alarm}"
    );
    // ...and so does the group it is in, read back by the identity the stack published.
    let read_group = read(
        &router,
        case,
        "the alarm template group",
        &format!("/prod/cloudwatch-alarm-template-groups/{alarm_group}"),
    )
    .await;
    assert_eq!(
        (
            read_group.get("name").and_then(Value::as_str),
            read_group.get("description").and_then(Value::as_str),
        ),
        (Some("estate-alarm-group"), Some("the alarm group")),
        "case {case:?}: expected the alarm template group the declaration asked for, got \
         {read_group}"
    );

    // The rule template family answers the same way, which is the point of the rule: the arms are
    // per type, and every one of them really creates its resource.
    let read_rule = read(
        &router,
        case,
        "the rule template",
        &format!("/prod/eventbridge-rule-templates/{rule_template}"),
    )
    .await;
    assert_eq!(
        (
            read_rule.get("name").and_then(Value::as_str),
            read_rule.get("eventType").and_then(Value::as_str),
            read_rule.get("groupId").and_then(Value::as_str),
            read_rule.get("arn").and_then(Value::as_str),
            read_rule
                .get("eventTargets")
                .and_then(Value::as_array)
                .and_then(|targets| targets.first())
                .and_then(|target| target.get("arn"))
                .and_then(Value::as_str),
        ),
        (
            Some("estate-rule-template"),
            Some("MEDIALIVE_CHANNEL_STATE_CHANGE"),
            Some(rule_group.as_str()),
            Some(rule_template_arn.as_str()),
            Some(sns_topic_arn("estate-topic").as_str()),
        ),
        "case {case:?}: expected the rule template the declaration asked for, got {read_rule}"
    );

    // Deleting the stack takes all four away: MediaLive's own listings no longer report any of
    // the identities the stack published. (The account's own AWS-managed template groups stay:
    // the stack created none of them, so it deletes none of them either.)
    delete_and_settle(&router, case, stack).await;
    for (what, uri, member, gone) in [
        (
            "the alarm template groups",
            "/prod/cloudwatch-alarm-template-groups",
            "cloudWatchAlarmTemplateGroups",
            &alarm_group,
        ),
        (
            "the alarm templates",
            "/prod/cloudwatch-alarm-templates",
            "cloudWatchAlarmTemplates",
            &alarm_template,
        ),
        (
            "the rule template groups",
            "/prod/eventbridge-rule-template-groups",
            "eventBridgeRuleTemplateGroups",
            &rule_group,
        ),
        (
            "the rule templates",
            "/prod/eventbridge-rule-templates",
            "eventBridgeRuleTemplates",
            &rule_template,
        ),
    ] {
        let listed = read(&router, case, what, uri).await;
        let ids: Vec<String> = listed
            .get(member)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|entry| entry.get("id").and_then(Value::as_str).map(str::to_string))
            .collect();
        assert!(
            !ids.contains(gone),
            "case {case:?}: expected {gone} to be gone from {what} in MediaLive, got {ids:?}"
        );
    }
}

/// The MediaLive Anywhere estate: a network, the cluster whose interface mapping names it, and the
/// channel placement group inside that cluster — each created in MediaLive, each read back by the
/// identity the stack published, and all three torn down in dependency order with the stack.
#[tokio::test]
async fn a_deployed_medialive_anywhere_estate_is_held_by_medialive() {
    let case = "a network, a cluster mapped onto it and a placement group in that cluster";
    let router = build_router();
    let stack = "medialive-anywhere-estate";
    // YAML with the short-form intrinsic tags, which is the other spelling a client writes.
    let template = format!(
        "\
Resources:
  Net:
    Type: {NETWORK_TYPE}
    Properties:
      Name: estate-network
      IpPools:
        - Cidr: 10.0.0.0/24
      Routes:
        - Cidr: 0.0.0.0/0
          Gateway: 10.0.0.1
  Cluster:
    Type: {CLUSTER_TYPE}
    Properties:
      Name: estate-cluster
      ClusterType: ON_PREMISES
      NetworkSettings:
        DefaultRoute: primary
        InterfaceMappings:
          - LogicalInterfaceName: primary
            NetworkId: !Ref Net
  Placement:
    Type: {CHANNEL_PLACEMENT_GROUP_TYPE}
    Properties:
      Name: estate-placement
      ClusterId: !Ref Cluster
Outputs:
  NetworkRef:
    Value: !Ref Net
  NetworkArn:
    Value: !GetAtt Net.Arn
  ClusterRef:
    Value: !Ref Cluster
  ClusterArn:
    Value: !GetAtt Cluster.Arn
  PlacementRef:
    Value: !Ref Placement
  PlacementId:
    Value: !GetAtt Placement.Id
  PlacementArn:
    Value: !GetAtt Placement.Arn
"
    );

    let settled = create_and_settle(&router, case, stack, &template).await;
    let network = published(case, &settled, "NetworkRef");
    let network_arn = published(case, &settled, "NetworkArn");
    let cluster = published(case, &settled, "ClusterRef");
    let cluster_arn = published(case, &settled, "ClusterArn");
    let placement = published(case, &settled, "PlacementRef");
    let placement_arn = published(case, &settled, "PlacementArn");
    let placement_id = published(case, &settled, "PlacementId");

    // A channel placement group is addressed by the PAIR MediaLive nests it under, so the type's
    // primary identifier — what its `Ref` returns — is the group's own id joined with its
    // cluster's, while `Fn::GetAtt Id` is that group id on its own.
    assert_eq!(
        placement,
        format!("{placement_id}|{cluster}"),
        "case {case:?}: expected the placement group's Ref to be the pair MediaLive addresses it \
         by, got {placement:?}"
    );

    // The network MediaLive holds carries the pools and routes the declaration stated, and the
    // ARN the stack published is the one that service answered with.
    let read_network = read(
        &router,
        case,
        "the network",
        &format!("/prod/networks/{network}"),
    )
    .await;
    assert_eq!(
        (
            read_network.get("name").and_then(Value::as_str),
            read_network.get("arn").and_then(Value::as_str),
            read_network.get("ipPools").cloned(),
            read_network.get("routes").cloned(),
        ),
        (
            Some("estate-network"),
            Some(network_arn.as_str()),
            Some(json!([{"cidr": "10.0.0.0/24"}])),
            Some(json!([{"cidr": "0.0.0.0/0", "gateway": "10.0.0.1"}])),
        ),
        "case {case:?}: expected the network the declaration asked for, got {read_network}"
    );
    // A network is settled the moment MediaLive's own create answers: that service reports a
    // network no provisioning is done for in the `IDLE` it rests in until it is deleted, and the
    // stack's readiness wait holds a resource open only while that service reports a state it is
    // still coming up in.
    assert_eq!(
        read_network.get("state").and_then(Value::as_str),
        Some("IDLE"),
        "case {case:?}: expected MediaLive to report the network settled, got {read_network}"
    );

    let read_cluster = read(
        &router,
        case,
        "the cluster",
        &format!("/prod/clusters/{cluster}"),
    )
    .await;
    assert_eq!(
        (
            read_cluster.get("name").and_then(Value::as_str),
            read_cluster.get("arn").and_then(Value::as_str),
            read_cluster.get("clusterType").and_then(Value::as_str),
            read_cluster.get("state").and_then(Value::as_str),
            read_cluster
                .get("networkSettings")
                .and_then(|settings| settings.get("interfaceMappings"))
                .cloned(),
        ),
        (
            Some("estate-cluster"),
            Some(cluster_arn.as_str()),
            Some("ON_PREMISES"),
            Some("ACTIVE"),
            Some(json!([{"logicalInterfaceName": "primary", "networkId": network}])),
        ),
        "case {case:?}: expected the cluster the declaration asked for, got {read_cluster}"
    );

    let read_placement = read(
        &router,
        case,
        "the channel placement group",
        &format!("/prod/clusters/{cluster}/channelplacementgroups/{placement_id}"),
    )
    .await;
    assert_eq!(
        (
            read_placement.get("name").and_then(Value::as_str),
            read_placement.get("arn").and_then(Value::as_str),
            read_placement.get("clusterId").and_then(Value::as_str),
        ),
        (
            Some("estate-placement"),
            Some(placement_arn.as_str()),
            Some(cluster.as_str()),
        ),
        "case {case:?}: expected the placement group the declaration asked for, got \
         {read_placement}"
    );

    // Deleting the stack removes them in dependency order: a cluster still holding a placement
    // group refuses its own delete, and a network a cluster still uses refuses its own, so the
    // teardown has to wait each one out rather than report the stack deleted over a refusal.
    delete_and_settle(&router, case, stack).await;
    let listed = poll_until(case, "MediaLive to let the network go", || async {
        let listed = read(&router, case, "the networks", "/prod/networks").await;
        let live: Vec<Value> = listed
            .get("networks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|network| network.get("state").and_then(Value::as_str) != Some("DELETED"))
            .collect();
        (live.is_empty(), format!("{live:?}"))
    })
    .await;
    assert_eq!(
        listed, "[]",
        "case {case:?}: expected the network to be gone from MediaLive, got {listed}"
    );
    let read_cluster = read(
        &router,
        case,
        "the deleted cluster",
        &format!("/prod/clusters/{cluster}"),
    )
    .await;
    assert_eq!(
        read_cluster.get("state").and_then(Value::as_str),
        Some("DELETED"),
        "case {case:?}: expected MediaLive to report the cluster deleted, got {read_cluster}"
    );
}

/// The media resources a live-video workflow is made of: the SDI source, the INPUT and the
/// CHANNEL that ingests it — each created in MediaLive, with the input and the channel read back
/// through that service's own `ListInputs`/`ListChannels` and `DescribeInput`/`DescribeChannel` by
/// the identity and the ARN the stack published, and each left a `DELETED` tombstone once the
/// stack is gone.
#[tokio::test]
async fn a_deployed_medialive_input_is_held_by_medialive() {
    let case = "an SDI source, the input a channel takes its video from, and that channel";
    let router = build_router();
    let stack = "medialive-input-estate";
    let input_name = "estate-input";
    let channel_name = "estate-channel";
    let source_url = "s3://medialive-estate/a.mp4";
    let template = json!({
        "Resources": {
            "Sdi": {
                "Type": SDI_SOURCE_TYPE,
                "Properties": {"Name": "estate-sdi", "Mode": "QUADRANT", "Type": "QUAD"},
            },
            "Video": {
                "Type": INPUT_TYPE,
                "Properties": {
                    "Name": input_name,
                    "Type": "MP4_FILE",
                    "Sources": [{"Url": source_url}],
                },
            },
            "Live": {
                "Type": CHANNEL_TYPE,
                "Properties": {
                    "Name": channel_name,
                    "ChannelClass": "SINGLE_PIPELINE",
                    "InputAttachments": [
                        {"InputAttachmentName": "feed", "InputId": {"Ref": "Video"}}
                    ],
                    // The four members `EncoderSettings` declares, in the TEMPLATE's own
                    // spelling: every property is the API member of the same name with an
                    // upper-cased initial.
                    "EncoderSettings": {
                        "AudioDescriptions": [],
                        "OutputGroups": [],
                        "TimecodeConfig": {"Source": "EMBEDDED"},
                        "VideoDescriptions": [],
                    },
                },
            },
        },
        "Outputs": {
            "SdiRef": {"Value": {"Ref": "Sdi"}},
            "SdiArn": {"Value": {"Fn::GetAtt": ["Sdi", "Arn"]}},
            "InputRef": {"Value": {"Ref": "Video"}},
            "InputArn": {"Value": {"Fn::GetAtt": ["Video", "Arn"]}},
            "ChannelRef": {"Value": {"Ref": "Live"}},
            "ChannelArn": {"Value": {"Fn::GetAtt": ["Live", "Arn"]}},
        },
    })
    .to_string();

    let settled = create_and_settle(&router, case, stack, &template).await;
    let sdi = published(case, &settled, "SdiRef");
    let sdi_arn = published(case, &settled, "SdiArn");
    let input = published(case, &settled, "InputRef");
    let input_arn = published(case, &settled, "InputArn");
    let channel = published(case, &settled, "ChannelRef");
    let channel_arn = published(case, &settled, "ChannelArn");

    // The reported defect: `ListInputs` must contain exactly the input the stack published, with
    // the id its `Ref` returned and the ARN its `Fn::GetAtt Arn` reported.
    let listed = read(&router, case, "the inputs", "/prod/inputs").await;
    let pairs: Vec<(String, String)> = listed
        .get("inputs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| entry.get("name").and_then(Value::as_str) == Some(input_name))
        .filter_map(|entry| {
            Some((
                entry.get("id").and_then(Value::as_str)?.to_string(),
                entry.get("arn").and_then(Value::as_str)?.to_string(),
            ))
        })
        .collect();
    assert_eq!(
        pairs,
        vec![(input.clone(), input_arn.clone())],
        "case {case:?}: expected MediaLive to list exactly the input the stack published, got \
         {pairs:?} in {listed}"
    );

    // ...and `DescribeInput` reports the name, the kind and the source URLs the declaration
    // stated.
    let read_input = read(
        &router,
        case,
        "the input",
        &format!("/prod/inputs/{input}"),
    )
    .await;
    assert_eq!(
        (
            read_input.get("name").and_then(Value::as_str),
            read_input.get("type").and_then(Value::as_str),
            read_input.get("arn").and_then(Value::as_str),
            read_input
                .get("sources")
                .and_then(Value::as_array)
                .map(|sources| {
                    sources
                        .iter()
                        .filter_map(|source| source.get("url").and_then(Value::as_str))
                        .map(str::to_string)
                        .collect::<Vec<String>>()
                }),
        ),
        (
            Some(input_name),
            Some("MP4_FILE"),
            Some(input_arn.as_str()),
            Some(vec![source_url.to_string()]),
        ),
        "case {case:?}: expected the input the declaration asked for, got {read_input}"
    );

    // The SDI source beside it is real too, read back by the identity the stack published.
    let read_sdi = read(
        &router,
        case,
        "the SDI source",
        &format!("/prod/sdiSources/{sdi}"),
    )
    .await;
    assert_eq!(
        (
            read_sdi
                .get("sdiSource")
                .and_then(|source| source.get("name"))
                .and_then(Value::as_str),
            read_sdi
                .get("sdiSource")
                .and_then(|source| source.get("mode"))
                .and_then(Value::as_str),
            read_sdi
                .get("sdiSource")
                .and_then(|source| source.get("type"))
                .and_then(Value::as_str),
            read_sdi
                .get("sdiSource")
                .and_then(|source| source.get("arn"))
                .and_then(Value::as_str),
        ),
        (
            Some("estate-sdi"),
            Some("QUADRANT"),
            Some("QUAD"),
            Some(sdi_arn.as_str()),
        ),
        "case {case:?}: expected the SDI source the declaration asked for, got {read_sdi}"
    );

    // ...and so is the CHANNEL that ingests the input: `ListChannels` reports exactly the pair the
    // stack published, and `DescribeChannel` reports the attachment the declaration stated.
    let listed = read(&router, case, "the channels", "/prod/channels").await;
    let channels: Vec<(String, String)> = listed
        .get("channels")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| entry.get("name").and_then(Value::as_str) == Some(channel_name))
        .filter_map(|entry| {
            Some((
                entry.get("id").and_then(Value::as_str)?.to_string(),
                entry.get("arn").and_then(Value::as_str)?.to_string(),
            ))
        })
        .collect();
    assert_eq!(
        channels,
        vec![(channel.clone(), channel_arn.clone())],
        "case {case:?}: expected MediaLive to list exactly the channel the stack published, got \
         {channels:?} in {listed}"
    );
    let read_channel = read(
        &router,
        case,
        "the channel",
        &format!("/prod/channels/{channel}"),
    )
    .await;
    assert_eq!(
        (
            read_channel.get("name").and_then(Value::as_str),
            read_channel.get("arn").and_then(Value::as_str),
            read_channel.get("channelClass").and_then(Value::as_str),
            read_channel
                .get("inputAttachments")
                .and_then(Value::as_array)
                .and_then(|attached| attached.first())
                .and_then(|attachment| attachment.get("inputId"))
                .and_then(Value::as_str),
            read_channel
                .get("encoderSettings")
                .and_then(|settings| settings.get("timecodeConfig"))
                .and_then(|config| config.get("source"))
                .and_then(Value::as_str),
        ),
        (
            Some(channel_name),
            Some(channel_arn.as_str()),
            Some("SINGLE_PIPELINE"),
            Some(input.as_str()),
            Some("EMBEDDED"),
        ),
        "case {case:?}: expected the channel the declaration asked for, got {read_channel}"
    );

    // Deleting the stack takes the channel and the input away, in that order: MediaLive refuses
    // to delete an input a channel still attaches, so the teardown waits the channel's own removal
    // out — and neither delete is finished when its call answers, so the stack is not reported
    // deleted until that service reports both terminal.
    delete_and_settle(&router, case, stack).await;
    for (what, uri) in [
        ("the deleted channel", format!("/prod/channels/{channel}")),
        ("the deleted input", format!("/prod/inputs/{input}")),
    ] {
        let read_back = read(&router, case, what, &uri).await;
        assert_eq!(
            read_back.get("state").and_then(Value::as_str),
            Some("DELETED"),
            "case {case:?}: expected the settled stack deletion to leave {what} terminal in \
             MediaLive, got {read_back}"
        );
    }
}

/// A SIGNAL MAP declared over a channel that already exists: MediaLive discovers the workflow from
/// the entry point the declaration names, so the channel and the input it ingests through are made
/// through that service's OWN wire first, and the stack declares only the map.
///
/// The map is read back through `GetSignalMap` by the identity the stack published, and deleting
/// the stack takes it out of `ListSignalMaps`.
#[tokio::test]
async fn a_deployed_medialive_signal_map_is_held_by_medialive() {
    let case = "a signal map over a channel MediaLive already holds";
    let router = build_router();
    let stack = "medialive-signal-map-estate";

    // The entry point: an input MediaLive admits any pushed stream through, and the channel that
    // ingests it. Both are made through that service's own wire — a signal map's discovery
    // resolves its entry point against the resources that EXIST, so there has to be one.
    let (status, group) = medialive(
        &router,
        "POST",
        "/prod/inputSecurityGroups",
        Some(json!({"whitelistRules": [{"cidr": "0.0.0.0/0"}]})),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateInputSecurityGroup to answer 201, got {status} with {group}"
    );
    let group_id = group["securityGroup"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (status, created) = medialive(
        &router,
        "POST",
        "/prod/inputs",
        Some(json!({
            "name": "signal-map-feed",
            "type": "RTMP_PUSH",
            "requestId": "signal-map-feed",
            "inputSecurityGroups": [group_id],
            "destinations": [{"streamName": "live/a"}, {"streamName": "live/b"}],
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateInput to answer 201, got {status} with {created}"
    );
    let feed = created["input"]["id"].as_str().unwrap_or_default().to_string();
    let (status, channel) = medialive(
        &router,
        "POST",
        "/prod/channels",
        Some(json!({
            "name": "signal-map-channel",
            "requestId": "signal-map-channel",
            "encoderSettings": {
                "audioDescriptions": [],
                "outputGroups": [],
                "timecodeConfig": {"source": "EMBEDDED"},
                "videoDescriptions": [],
            },
            "inputAttachments": [{"inputAttachmentName": "feed", "inputId": feed}],
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateChannel to answer 201, got {status} with {channel}"
    );
    let entry_point = channel["channel"]["arn"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let template = json!({
        "Resources": {
            "Map": {
                "Type": SIGNAL_MAP_TYPE,
                "Properties": {
                    "Name": "estate-signal-map",
                    "Description": "the estate's signal map",
                    "DiscoveryEntryPointArn": entry_point,
                },
            },
        },
        "Outputs": {
            "MapRef": {"Value": {"Ref": "Map"}},
            "MapArn": {"Value": {"Fn::GetAtt": ["Map", "Arn"]}},
            "MapStatus": {"Value": {"Fn::GetAtt": ["Map", "Status"]}},
        },
    })
    .to_string();
    let settled = create_and_settle(&router, case, stack, &template).await;
    let signal_map = published(case, &settled, "MapRef");
    let signal_map_arn = published(case, &settled, "MapArn");
    let signal_map_status = published(case, &settled, "MapStatus");

    let read_map = read(
        &router,
        case,
        "the signal map",
        &format!("/prod/signal-maps/{signal_map}"),
    )
    .await;
    assert_eq!(
        (
            read_map.get("name").and_then(Value::as_str),
            read_map.get("description").and_then(Value::as_str),
            read_map
                .get("discoveryEntryPointArn")
                .and_then(Value::as_str),
            read_map.get("arn").and_then(Value::as_str),
        ),
        (
            Some("estate-signal-map"),
            Some("the estate's signal map"),
            Some(entry_point.as_str()),
            Some(signal_map_arn.as_str()),
        ),
        "case {case:?}: expected the signal map the declaration asked for, got {read_map}"
    );
    // A signal map comes up through the discovery MediaLive runs over its entry point, so the
    // stack is not complete while that service still reports it in progress — and the `Status` the
    // stack publishes is the one that service reports for the settled map, not the one its create
    // answered with.
    assert_eq!(
        (
            read_map.get("status").and_then(Value::as_str),
            signal_map_status.as_str(),
        ),
        (Some("CREATE_COMPLETE"), "CREATE_COMPLETE"),
        "case {case:?}: expected the published Status and MediaLive's own to agree on the settled \
         map, got {signal_map_status:?} against {read_map}"
    );

    // Deleting the stack takes the map away: MediaLive's own listing reports none.
    delete_and_settle(&router, case, stack).await;
    let listed = read(&router, case, "the signal maps", "/prod/signal-maps").await;
    let maps = listed
        .get("signalMaps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        maps.is_empty(),
        "case {case:?}: expected the signal map to be gone from MediaLive, got {maps:?}"
    );
}
