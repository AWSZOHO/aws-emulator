// SPDX-License-Identifier: CC0-1.0

//! The five `AWS::ResilienceHubV2::*` resources a stack declares, end to end: each one exists
//! in AWS Resilience Hub itself, under the identity that service minted, a changed declaration
//! reaches it in place, dropping a child takes that child away, deleting the stack takes the
//! parent away — and a property the type's schema bounds is held to that bound before anything
//! is provisioned.
//!
//! RULE: a resource type AWS publishes is one a template may declare, and a declaration of it is
//! DEPLOYED by calling the service that owns the type — so the handle the stack publishes
//! (`Ref`) resolves in that service, the values the type publishes are the ones that service
//! reported, and what is refused is either the owning service's own refusal on the resource that
//! failed or, for a number the type's schema bounds, the pre-deployment validation's own
//! diagnosis. The `Template format error: Unrecognized resource types` refusal is reserved for a
//! type CloudFormation does not know at all.
//!
//! The deploy rows differ along what the rule generalises over: WHICH of the five types the
//! template declares, whether a child is declared beside its parent, which published return
//! value the output reads (`Ref`, `Fn::GetAtt`), whether the declaration carries the type's own
//! `Tags`, which optional target blocks a policy states, and the template spelling (JSON with
//! long-form intrinsics, YAML with the short-form tags).
//!
//! The refusal rows differ along which end of the schema's range the number breaks, by how much,
//! which bounded property carries it, and the form the number takes — with a value the schema
//! admits that the OWNING service does not left to that service, which is the other half of the
//! same rule.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::ranged_properties::{
    RESILIENCEHUBV2_MAX_AVAILABILITY_SLO_TARGET, RESILIENCEHUBV2_MIN_AVAILABILITY_SLO_TARGET,
    RESILIENCEHUBV2_MIN_RECOVERY_MINUTES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, stack_event_reasons, xml_blocks,
    xml_text, REGION, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::{describe_stack, form_encode, output_value};
use crate::validation_failure_reported_at_two_levels::validation_results;

/// The five resource types under test, as a template declares them.
const RESILIENCEHUBV2_POLICY: &str = "AWS::ResilienceHubV2::Policy";
const RESILIENCEHUBV2_SERVICE: &str = "AWS::ResilienceHubV2::Service";
const RESILIENCEHUBV2_SERVICE_FUNCTION: &str = "AWS::ResilienceHubV2::ServiceFunction";
const RESILIENCEHUBV2_SYSTEM: &str = "AWS::ResilienceHubV2::System";
const RESILIENCEHUBV2_USER_JOURNEY: &str = "AWS::ResilienceHubV2::UserJourney";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which no row of this suite may ever see.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The key every stack of this suite carries its own tag under, which CloudFormation propagates
/// to every resource it creates.
const STACK_TAG_KEY: &str = "sim2real";

/// The error code AWS Resilience Hub answers for a resource it does not hold, and the status
/// that error carries (the modelled 404 of each of its reads).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's contract. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// The availability targets AWS Resilience Hub itself offers — the discrete service levels a
/// policy can be measured against, which its own `CreatePolicy` admits and nothing else
/// (`services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/src/state/\
/// availability_slo.rs`). Every one of them is inside the range the type's schema states, so
/// these are the values a deployed policy carries.
const OFFERED_TARGETS: [f64; 3] = [99.9, 99.95, 99.99];

/// One AWS Resilience Hub call over the `restJson1` wire its model declares, on the method and
/// URI that operation's own `@http` binding names, signed for `resiliencehub` — that model's own
/// `sigv4Name` — in the Region the stack's resources live in.
async fn rh(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map(ToString::to_string).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://resiliencehub.{REGION}.amazonaws.com{uri}"
        ))
        .header("host", format!("resiliencehub.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/resiliencehub/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed AWS Resilience Hub request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// That service's own read of one policy, by the ARN it minted.
async fn get_policy(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    rh(
        router,
        "GET",
        &format!("/v2/get-policy?policyArn={}", form_encode(arn)),
        None,
    )
    .await
}

/// That service's own read of one service, by the ARN it minted.
async fn get_service(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    rh(
        router,
        "GET",
        &format!("/v2/get-service?serviceArn={}", form_encode(arn)),
        None,
    )
    .await
}

/// That service's own read of one system, by the ARN it minted.
async fn get_system(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    rh(
        router,
        "GET",
        &format!("/v2/get-system?systemArn={}", form_encode(arn)),
        None,
    )
    .await
}

/// That service's own read of one user journey, by the system holding it and the id it minted.
async fn get_user_journey(
    router: &MultiServiceRouter,
    system_arn: &str,
    journey_id: &str,
) -> (u16, Value) {
    rh(
        router,
        "GET",
        &format!(
            "/v2/get-user-journey?systemArn={}&userJourneyId={}",
            form_encode(system_arn),
            form_encode(journey_id)
        ),
        None,
    )
    .await
}

/// Every entry of one of that service's listings, under the member it answers them in.
async fn listed(router: &MultiServiceRouter, uri: &str, member_name: &str) -> Vec<Value> {
    let (_, answered) = rh(router, "GET", uri, None).await;
    answered
        .get(member_name)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The functions that service holds under one service, by that service's ARN.
async fn list_service_functions(router: &MultiServiceRouter, service_arn: &str) -> Vec<Value> {
    listed(
        router,
        &format!("/v2/list-functions?serviceArn={}", form_encode(service_arn)),
        "serviceFunctions",
    )
    .await
}

/// The user journeys that service holds under one system, by that system's ARN.
async fn list_user_journeys(router: &MultiServiceRouter, system_arn: &str) -> Vec<Value> {
    listed(
        router,
        &format!(
            "/v2/list-user-journeys?systemArn={}",
            form_encode(system_arn)
        ),
        "userJourneySummaries",
    )
    .await
}

/// The tags that service holds on one resource, by its ARN — the `@httpLabel` of
/// `GET /v2/tags/{resourceArn}`, escaped as a single path segment the way an SDK sends a
/// non-greedy label.
async fn list_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let (status, answered) = rh(
        router,
        "GET",
        &format!("/v2/tags/{}", form_encode(arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListTagsForResource for {arn}, got {status} with {answered}"
    );
    answered
        .get("tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The members every stack operation of this suite carries: the stack's own tag, which
/// CloudFormation propagates to every resource it creates, and the acknowledgement a template
/// that declares a named IAM resource requires.
fn stack_members(stack_name: &str) -> Vec<(String, String)> {
    vec![
        member("Tags.member.1.Key", STACK_TAG_KEY),
        member("Tags.member.1.Value", stack_name),
        member("Capabilities.member.1", "CAPABILITY_IAM"),
    ]
}

/// Submit `template` as `stack_name`, carrying the stack's own tag, and answer the `CreateStack`
/// body: a type AWS publishes is ADMITTED, so this never sees the template-format refusal.
async fn submitted(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(router, stack_name, template, &stack_members(stack_name)).await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — every AWS::ResilienceHubV2::* type \
         is one a template may declare — got {status} with body {body}"
    );
    body
}

/// Deploy `template` as `stack_name` and answer the `DescribeStacks` body of the COMPLETED
/// stack, quoting the stack's own failure reasons when the create did not complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    submitted(router, case, stack_name, template).await;
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    let (status, described) = describe_stack(router, stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {described}"
    );
    described
}

/// Update `stack_name` to `template` and answer the `DescribeStacks` body of the updated stack.
async fn updated(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let mut members = vec![
        member("StackName", stack_name),
        member("TemplateBody", template),
    ];
    members.extend(stack_members(stack_name));
    let (code, body) = call(router, "UpdateStack", &members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {code} with {body}"
    );
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the update to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    let (_, described) = describe_stack(router, stack_name).await;
    described
}

/// Whether `arn` is an ARN of that service's own namespace in this Region, whose resource path
/// is `<path>/…`.
fn is_a_resiliencehub_arn(arn: &str, path: &str) -> bool {
    arn.starts_with("arn:")
        && arn.contains(&format!(":resiliencehub:{REGION}:"))
        && arn.contains(&format!(":{path}/"))
}

/// The value one member of a record carries as text, where it carries one.
fn text_of(record: &Value, member_name: &str) -> Option<String> {
    record
        .get(member_name)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// One policy row: the template it deploys and what the deployed policy must report.
struct PolicyRow {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    name: &'static str,
    description: Option<&'static str>,
    target: f64,
    /// The type's own tags the declaration states, which the policy must carry beside the
    /// stack's propagated tag.
    tags: &'static [(&'static str, &'static str)],
}

fn policy_rows() -> Vec<PolicyRow> {
    vec![
        // The lowest offered target, with every optional target block stated, the type's own
        // tags and a description — in JSON with long-form intrinsics.
        PolicyRow {
            case: "the lowest offered target with every recovery block and the type's own tags",
            stack_name: "rhv2-policy-lowest",
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    "Pol": {
                        "Type": RESILIENCEHUBV2_POLICY,
                        "Properties": {
                            "Name": "lowest-policy",
                            "Description": "the lowest offered service level",
                            "AvailabilitySlo": {"Target": OFFERED_TARGETS[0]},
                            "MultiAz": {
                                "RtoInMinutes": 15,
                                "RpoInMinutes": 5,
                                "DisasterRecoveryApproach": "BACKUP_AND_RESTORE",
                            },
                            "MultiRegion": {"RtoInMinutes": 60, "RpoInMinutes": 30},
                            "DataRecovery": {"TimeBetweenBackupsInMinutes": 120},
                            "Tags": {"tier": "gold"},
                        }
                    }
                },
                "Outputs": {
                    "PolRef": {"Value": {"Ref": "Pol"}},
                    "PolArn": {"Value": {"Fn::GetAtt": ["Pol", "PolicyArn"]}}
                }
            })
            .to_string(),
            name: "lowest-policy",
            description: Some("the lowest offered service level"),
            target: OFFERED_TARGETS[0],
            tags: &[("tier", "gold")],
        },
        // The middle offered target, with no optional block and no tags of the declaration's
        // own — the same rule over a declaration that states the least it can.
        PolicyRow {
            case: "the middle offered target with nothing optional stated",
            stack_name: "rhv2-policy-middle",
            template: json!({
                "Resources": {
                    "Pol": {
                        "Type": RESILIENCEHUBV2_POLICY,
                        "Properties": {
                            "Name": "middle-policy",
                            "AvailabilitySlo": {"Target": OFFERED_TARGETS[1]},
                        }
                    }
                },
                "Outputs": {"PolRef": {"Value": {"Ref": "Pol"}}}
            })
            .to_string(),
            name: "middle-policy",
            description: None,
            target: OFFERED_TARGETS[1],
            tags: &[],
        },
        // The highest offered target, in YAML with the short-form intrinsic tags.
        PolicyRow {
            case: "the highest offered target, YAML with short-form intrinsics",
            stack_name: "rhv2-policy-highest",
            template: format!(
                "\
Resources:
  Pol:
    Type: {RESILIENCEHUBV2_POLICY}
    Properties:
      Name: highest-policy
      Description: the strictest offered service level
      AvailabilitySlo:
        Target: {}
Outputs:
  PolRef:
    Value: !Ref Pol
  PolArn:
    Value: !GetAtt Pol.PolicyArn
",
                OFFERED_TARGETS[2]
            ),
            name: "highest-policy",
            description: Some("the strictest offered service level"),
            target: OFFERED_TARGETS[2],
            tags: &[],
        },
    ]
}

/// Every policy row: the policy the stack claims to have created is one AWS Resilience Hub
/// holds, under the ARN the stack published, reporting exactly what the declaration asked for.
#[tokio::test]
async fn a_declared_policy_is_created_in_resilience_hub() {
    for row in policy_rows() {
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let case = row.case;
        let described = deployed(&router, case, row.stack_name, &row.template).await;

        let arn = output_value(&described, "PolRef").unwrap_or_else(|| {
            panic!("case {case:?}: expected the Ref output to carry the policy ARN, got {described}")
        });
        assert!(
            is_a_resiliencehub_arn(&arn, "policy"),
            "case {case:?}: expected Ref to publish the ARN that service minted, got {arn:?}"
        );
        if let Some(published) = output_value(&described, "PolArn") {
            assert_eq!(
                published, arn,
                "case {case:?}: expected the published PolicyArn to be the ARN Ref returned, got \
                 {described}"
            );
        }

        let (code, answered) = get_policy(&router, &arn).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected AWS Resilience Hub to report the policy the stack created \
             under {arn:?}, got {code} with {answered}"
        );
        let policy = answered
            .get("policy")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no policy in {answered}"));
        assert_eq!(
            text_of(&policy, "name").as_deref(),
            Some(row.name),
            "case {case:?}: expected the declared name, got {policy}"
        );
        assert_eq!(
            text_of(&policy, "description").as_deref(),
            row.description,
            "case {case:?}: expected the declared description, got {policy}"
        );
        assert_eq!(
            policy
                .get("availabilitySlo")
                .and_then(|slo| slo.get("target"))
                .and_then(Value::as_f64),
            Some(row.target),
            "case {case:?}: expected the declared availability target, got {policy}"
        );

        // The policy is in that service's own listing, so a client that never saw the stack
        // finds it.
        let policies = listed(&router, "/v2/list-policies", "policySummaries").await;
        assert!(
            policies
                .iter()
                .any(|entry| text_of(entry, "policyArn").as_deref() == Some(arn.as_str())),
            "case {case:?}: expected AWS Resilience Hub to list the policy {arn:?}, got \
             {policies:?}"
        );

        // The tags are the declaration's own beside the stack's, which CloudFormation
        // propagates to every resource it creates.
        let held = list_tags(&router, &arn).await;
        for (key, value) in row.tags {
            assert_eq!(
                held.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected the declared tag {key:?}={value:?}, got {held:?}"
            );
        }
        assert_eq!(
            held.get(STACK_TAG_KEY).map(String::as_str),
            Some(row.stack_name),
            "case {case:?}: expected the stack's own tag on the policy, got {held:?}"
        );
    }
}

/// `UpdatePolicy` takes the policy's ARN together with a new description, so a declaration that
/// changes only the description reaches the policy that exists: the ARN is the same, the instant
/// that service recorded it at stands still and its availability SLO is untouched. Deleting the
/// stack then takes it away, answered by that service's own not-found refusal.
#[tokio::test]
async fn a_changed_description_reaches_the_policy_in_place_and_the_stack_delete_removes_it() {
    let router = router();
    let case = "a policy whose description alone changes";
    let stack_name = "rhv2-policy-updated";
    let template = |description: &str| {
        json!({
            "Resources": {
                "Pol": {
                    "Type": RESILIENCEHUBV2_POLICY,
                    "Properties": {
                        "Name": "updated-policy",
                        "Description": description,
                        "AvailabilitySlo": {"Target": OFFERED_TARGETS[2]},
                    }
                }
            },
            "Outputs": {"PolRef": {"Value": {"Ref": "Pol"}}}
        })
        .to_string()
    };

    let described = deployed(&router, case, stack_name, &template("before")).await;
    let arn = output_value(&described, "PolRef")
        .unwrap_or_else(|| panic!("case {case:?}: no PolRef output in {described}"));
    let (_, before) = get_policy(&router, &arn).await;
    let created_at = before
        .get("policy")
        .and_then(|policy| policy.get("createdAt"))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no createdAt in {before}"));

    let described = updated(&router, case, stack_name, &template("after")).await;
    assert_eq!(
        output_value(&described, "PolRef").as_deref(),
        Some(arn.as_str()),
        "case {case:?}: expected the same policy to be reconfigured rather than replaced, got \
         {described}"
    );
    let (code, after) = get_policy(&router, &arn).await;
    let policy = after
        .get("policy")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no policy in {after}"));
    assert_eq!(
        (
            code,
            text_of(&policy, "description"),
            policy.get("createdAt").cloned(),
            policy
                .get("availabilitySlo")
                .and_then(|slo| slo.get("target"))
                .and_then(Value::as_f64),
        ),
        (
            200,
            Some("after".to_string()),
            Some(created_at.clone()),
            Some(OFFERED_TARGETS[2]),
        ),
        "case {case:?}: expected only the description to change, got {code} with {policy}"
    );

    let (code, body) = call(&router, "DeleteStack", &[member("StackName", stack_name)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {code} with {body}"
    );
    // The policy goes with the stack, answered by that service's own not-found refusal for the
    // identifier the request's ARN carries — its resource segment, which is what that service
    // reports as the refusal's `resourceId`.
    let policy_id = arn.splitn(6, ':').nth(5).unwrap_or_default().to_string();
    await_not_found(
        &router,
        case,
        &arn,
        &format!("Policy not found: {policy_id}"),
        Reader::Policy,
    )
    .await;

    // ...and the policy is gone from that service's own listing too.
    let policies = listed(&router, "/v2/list-policies", "policySummaries").await;
    assert!(
        !policies
            .iter()
            .any(|entry| text_of(entry, "policyArn").as_deref() == Some(arn.as_str())),
        "case {case:?}: expected the released policy to be gone from the listing, got \
         {policies:?}"
    );
}

/// A service and the function declared inside it: both reach AWS Resilience Hub, the service's
/// `Ref` is its ARN and the function's is the `<serviceArn>|<serviceFunctionId>` pair, and
/// dropping the function from the template takes it away in place.
#[tokio::test]
async fn a_declared_service_and_its_function_round_trip_and_the_child_can_be_dropped() {
    let router = router();
    let case = "a service with an in-stack invoker role and one function";
    let stack_name = "rhv2-service-estate";
    let template = |with_function: bool| {
        let mut resources = serde_json::Map::new();
        resources.insert(
            "Role".to_string(),
            json!({
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "resiliencehub.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    }
                }
            }),
        );
        resources.insert(
            "Svc".to_string(),
            json!({
                "Type": RESILIENCEHUBV2_SERVICE,
                "Properties": {
                    "Name": "estate-service",
                    "Regions": [REGION],
                    "DependencyDiscovery": "ENABLED",
                    "PermissionModel": {"InvokerRoleName": {"Ref": "Role"}},
                }
            }),
        );
        if with_function {
            resources.insert(
                "Fun".to_string(),
                json!({
                    "Type": RESILIENCEHUBV2_SERVICE_FUNCTION,
                    "Properties": {
                        "ServiceArn": {"Ref": "Svc"},
                        "Name": "checkout flow",
                        "Criticality": "PRIMARY",
                    }
                }),
            );
        }
        let mut outputs = serde_json::Map::new();
        outputs.insert("SvcRef".to_string(), json!({"Value": {"Ref": "Svc"}}));
        outputs.insert("RoleRef".to_string(), json!({"Value": {"Ref": "Role"}}));
        if with_function {
            outputs.insert("FunRef".to_string(), json!({"Value": {"Ref": "Fun"}}));
        }
        json!({
            "Resources": Value::Object(resources),
            "Outputs": Value::Object(outputs),
        })
        .to_string()
    };

    let described = deployed(&router, case, stack_name, &template(true)).await;
    let service_arn = output_value(&described, "SvcRef")
        .unwrap_or_else(|| panic!("case {case:?}: no SvcRef output in {described}"));
    assert!(
        is_a_resiliencehub_arn(&service_arn, "service"),
        "case {case:?}: expected Ref to publish the service ARN that service minted, got \
         {service_arn:?}"
    );
    let role_name = output_value(&described, "RoleRef")
        .unwrap_or_else(|| panic!("case {case:?}: no RoleRef output in {described}"));
    let function_ref = output_value(&described, "FunRef")
        .unwrap_or_else(|| panic!("case {case:?}: no FunRef output in {described}"));
    let (published_service, function_id) = function_ref
        .split_once('|')
        .unwrap_or_else(|| panic!("case {case:?}: expected a composite Ref, got {function_ref:?}"));
    assert_eq!(
        published_service, service_arn,
        "case {case:?}: expected the function's Ref to carry its service's ARN, got \
         {function_ref:?}"
    );

    let (code, answered) = get_service(&router, &service_arn).await;
    let service = answered
        .get("service")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no service in {answered}"));
    assert_eq!(
        (
            code,
            text_of(&service, "name"),
            service
                .get("regions")
                .and_then(Value::as_array)
                .map(|regions| regions.len()),
            service
                .get("dependencyDiscovery")
                .and_then(|discovery| text_of(discovery, "status")),
            service
                .get("permissionModel")
                .and_then(|model| text_of(model, "invokerRoleName")),
        ),
        (
            200,
            Some("estate-service".to_string()),
            Some(1),
            Some("ENABLED".to_string()),
            Some(role_name.clone()),
        ),
        "case {case:?}: expected the declared service, got {code} with {service}"
    );

    // The service is in that service's own listing, and its tags carry the stack's own.
    let services = listed(&router, "/v2/list-services", "serviceSummaries").await;
    assert!(
        services
            .iter()
            .any(|entry| text_of(entry, "serviceArn").as_deref() == Some(service_arn.as_str())),
        "case {case:?}: expected AWS Resilience Hub to list the service, got {services:?}"
    );
    let held = list_tags(&router, &service_arn).await;
    assert_eq!(
        held.get(STACK_TAG_KEY).map(String::as_str),
        Some(stack_name),
        "case {case:?}: expected the stack's own tag on the service, got {held:?}"
    );

    // ...and the function the template declared is the one that service holds under it.
    let functions = list_service_functions(&router, &service_arn).await;
    assert_eq!(
        functions
            .iter()
            .map(|function| {
                (
                    text_of(function, "serviceFunctionId"),
                    text_of(function, "name"),
                    text_of(function, "criticality"),
                )
            })
            .collect::<Vec<_>>(),
        vec![(
            Some(function_id.to_string()),
            Some("checkout flow".to_string()),
            Some("PRIMARY".to_string()),
        )],
        "case {case:?}: expected exactly the declared function, got {functions:?}"
    );

    // Dropping the child updates in place: the function is gone and the service is the same one,
    // recorded at the same instant.
    let created_at = service.get("createdAt").cloned();
    let described = updated(&router, case, stack_name, &template(false)).await;
    assert_eq!(
        output_value(&described, "SvcRef").as_deref(),
        Some(service_arn.as_str()),
        "case {case:?}: expected the service to survive the child's removal, got {described}"
    );
    let functions = list_service_functions(&router, &service_arn).await;
    assert!(
        functions.is_empty(),
        "case {case:?}: expected the dropped function to be gone, got {functions:?}"
    );
    let (_, answered) = get_service(&router, &service_arn).await;
    assert_eq!(
        answered
            .get("service")
            .and_then(|service| service.get("createdAt"))
            .cloned(),
        created_at,
        "case {case:?}: expected the service's own creation instant to stand still, got \
         {answered}"
    );
}

/// A system and the user journey declared inside it: both reach AWS Resilience Hub, the system's
/// `Ref` is its ARN with `Fn::GetAtt SystemId` the id that service reports, the journey's `Ref`
/// is the `<systemArn>|<userJourneyId>` pair, dropping the journey takes it away in place, and
/// deleting the stack takes the system away.
#[tokio::test]
async fn a_declared_system_and_its_user_journey_round_trip_then_are_released() {
    let router = router();
    let case = "a system with one user journey";
    let stack_name = "rhv2-system-estate";
    let template = |with_journey: bool| {
        let mut resources = serde_json::Map::new();
        resources.insert(
            "Sys".to_string(),
            json!({
                "Type": RESILIENCEHUBV2_SYSTEM,
                "Properties": {"Name": "estate-system", "Description": "the payments estate"}
            }),
        );
        if with_journey {
            resources.insert(
                "Journey".to_string(),
                json!({
                    "Type": RESILIENCEHUBV2_USER_JOURNEY,
                    "Properties": {
                        "SystemIdentifier": {"Ref": "Sys"},
                        "Name": "place an order",
                        "Description": "the critical path through the estate",
                    }
                }),
            );
        }
        let mut outputs = serde_json::Map::new();
        outputs.insert("SysRef".to_string(), json!({"Value": {"Ref": "Sys"}}));
        outputs.insert(
            "SysId".to_string(),
            json!({"Value": {"Fn::GetAtt": ["Sys", "SystemId"]}}),
        );
        if with_journey {
            outputs.insert(
                "JourneyRef".to_string(),
                json!({"Value": {"Ref": "Journey"}}),
            );
        }
        json!({
            "Resources": Value::Object(resources),
            "Outputs": Value::Object(outputs),
        })
        .to_string()
    };

    let described = deployed(&router, case, stack_name, &template(true)).await;
    let system_arn = output_value(&described, "SysRef")
        .unwrap_or_else(|| panic!("case {case:?}: no SysRef output in {described}"));
    assert!(
        is_a_resiliencehub_arn(&system_arn, "system"),
        "case {case:?}: expected Ref to publish the system ARN, got {system_arn:?}"
    );
    let journey_ref = output_value(&described, "JourneyRef")
        .unwrap_or_else(|| panic!("case {case:?}: no JourneyRef output in {described}"));
    let (published_system, journey_id) = journey_ref
        .split_once('|')
        .unwrap_or_else(|| panic!("case {case:?}: expected a composite Ref, got {journey_ref:?}"));
    assert_eq!(
        published_system, system_arn,
        "case {case:?}: expected the journey's Ref to carry its system's ARN, got {journey_ref:?}"
    );

    let (code, answered) = get_system(&router, &system_arn).await;
    let system = answered
        .get("system")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no system in {answered}"));
    assert_eq!(
        (
            code,
            text_of(&system, "name"),
            text_of(&system, "description"),
        ),
        (
            200,
            Some("estate-system".to_string()),
            Some("the payments estate".to_string()),
        ),
        "case {case:?}: expected the declared system, got {code} with {system}"
    );
    assert_eq!(
        output_value(&described, "SysId"),
        text_of(&system, "systemId"),
        "case {case:?}: expected the published SystemId to be the id that service reports, got \
         {described}"
    );
    let systems = listed(&router, "/v2/list-systems", "systemSummaries").await;
    assert!(
        systems
            .iter()
            .any(|entry| text_of(entry, "systemArn").as_deref() == Some(system_arn.as_str())),
        "case {case:?}: expected AWS Resilience Hub to list the system, got {systems:?}"
    );
    let held = list_tags(&router, &system_arn).await;
    assert_eq!(
        held.get(STACK_TAG_KEY).map(String::as_str),
        Some(stack_name),
        "case {case:?}: expected the stack's own tag on the system, got {held:?}"
    );

    let (code, answered) = get_user_journey(&router, &system_arn, journey_id).await;
    let journey = answered
        .get("userJourney")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no userJourney in {answered}"));
    assert_eq!(
        (
            code,
            text_of(&journey, "name"),
            text_of(&journey, "description"),
        ),
        (
            200,
            Some("place an order".to_string()),
            Some("the critical path through the estate".to_string()),
        ),
        "case {case:?}: expected the declared user journey, got {code} with {journey}"
    );
    let journeys = list_user_journeys(&router, &system_arn).await;
    assert_eq!(
        journeys.len(),
        1,
        "case {case:?}: expected exactly the declared journey, got {journeys:?}"
    );

    // Dropping the child updates in place: the journey is gone, answered by that service's own
    // not-found refusal, and the system is the same one recorded at the same instant.
    let created_at = system.get("createdAt").cloned();
    updated(&router, case, stack_name, &template(false)).await;
    let (code, answered) = get_user_journey(&router, &system_arn, journey_id).await;
    assert_eq!(
        (
            code,
            text_of(&answered, "__type"),
            text_of(&answered, "message"),
        ),
        (
            NOT_FOUND_STATUS,
            Some(RESOURCE_NOT_FOUND.to_string()),
            Some(format!("User journey not found: {journey_id}")),
        ),
        "case {case:?}: expected that service's own refusal for the dropped journey, got {code} \
         with {answered}"
    );
    let (_, answered) = get_system(&router, &system_arn).await;
    assert_eq!(
        answered
            .get("system")
            .and_then(|system| system.get("createdAt"))
            .cloned(),
        created_at,
        "case {case:?}: expected the system's own creation instant to stand still, got {answered}"
    );

    // Deleting the stack takes the system away.
    let (code, body) = call(&router, "DeleteStack", &[member("StackName", stack_name)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {code} with {body}"
    );
    let system_id = system_arn.rsplit('/').next().unwrap_or_default().to_string();
    await_not_found(
        &router,
        case,
        &system_arn,
        &format!("System not found: {system_id}"),
        Reader::System,
    )
    .await;
}

/// Which of that service's reads [`await_not_found`] polls.
#[derive(Clone, Copy)]
enum Reader {
    Policy,
    System,
}

/// Poll that service's read of `arn` until it answers its own not-found refusal, carrying
/// `message`.
///
/// The removal is owed to the stack's own clock, so what is waited for is the CONDITION rather
/// than a span of wall clock, under a generous deadline.
async fn await_not_found(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    message: &str,
    reader: Reader,
) {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, answered) = match reader {
            Reader::Policy => get_policy(router, arn).await,
            Reader::System => get_system(router, arn).await,
        };
        if code == NOT_FOUND_STATUS {
            assert_eq!(
                (
                    text_of(&answered, "__type"),
                    text_of(&answered, "message"),
                ),
                (
                    Some(RESOURCE_NOT_FOUND.to_string()),
                    Some(message.to_string()),
                ),
                "case {case:?}: expected that service's own wording for a resource it does not \
                 hold, got {answered}"
            );
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected {arn:?} to be released with the stack, it is still held: \
             {answered}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// What a refusal row expects of the deployment.
enum Expected {
    /// The pre-deployment validation refuses the declaration with this sentence, at this path.
    Refused { reason: String, path: String },
    /// The range admits the number, so the policy is created carrying it.
    Deployed,
    /// The schema's range admits the number and the OWNING service does not, so the declaration
    /// is deployed and that service's own refusal is what fails the resource.
    LeftToTheService,
}

/// One refusal row: the property the template bounds-breaks and what must come of it.
struct Refusal {
    case: &'static str,
    stack: String,
    /// The policy properties the template declares, beside its name.
    properties: Value,
    expected: Expected,
}

/// How the schema validator words a number outside the bound its property's schema states.
fn above_the_ceiling(property: &str, value: &str, maximum: i64) -> String {
    format!("#/{property}: {value} is not less or equal to {maximum}")
}

fn below_the_floor(property: &str, value: &str, minimum: i64) -> String {
    format!("#/{property}: {value} is not greater or equal to {minimum}")
}

fn refusal_rows() -> Vec<Refusal> {
    let mut rows: Vec<Refusal> = Vec::new();
    let mut row = |case: &'static str, properties: Value, expected: Expected| {
        let stack = format!("rhv2-policy-bound-{:02}", rows.len() + 1);
        rows.push(Refusal {
            case,
            stack,
            properties,
            expected,
        });
    };

    row(
        "a target far past the ceiling the schema states",
        json!({"AvailabilitySlo": {"Target": 150}}),
        Expected::Refused {
            reason: above_the_ceiling(
                "AvailabilitySlo/Target",
                "150",
                RESILIENCEHUBV2_MAX_AVAILABILITY_SLO_TARGET,
            ),
            path: "/Resources/Pol/Properties/AvailabilitySlo/Target".to_string(),
        },
    );
    row(
        "a target one past that ceiling",
        json!({"AvailabilitySlo": {"Target": RESILIENCEHUBV2_MAX_AVAILABILITY_SLO_TARGET + 1}}),
        Expected::Refused {
            reason: above_the_ceiling(
                "AvailabilitySlo/Target",
                &(RESILIENCEHUBV2_MAX_AVAILABILITY_SLO_TARGET + 1).to_string(),
                RESILIENCEHUBV2_MAX_AVAILABILITY_SLO_TARGET,
            ),
            path: "/Resources/Pol/Properties/AvailabilitySlo/Target".to_string(),
        },
    );
    row(
        "the TEXT of a target past that ceiling, as a template parameter delivers one",
        json!({"AvailabilitySlo": {"Target": "150"}}),
        Expected::Refused {
            reason: above_the_ceiling(
                "AvailabilitySlo/Target",
                "150",
                RESILIENCEHUBV2_MAX_AVAILABILITY_SLO_TARGET,
            ),
            path: "/Resources/Pol/Properties/AvailabilitySlo/Target".to_string(),
        },
    );
    row(
        "a target one below the floor the schema states, the other end of the same range",
        json!({"AvailabilitySlo": {"Target": RESILIENCEHUBV2_MIN_AVAILABILITY_SLO_TARGET - 1}}),
        Expected::Refused {
            reason: below_the_floor(
                "AvailabilitySlo/Target",
                &(RESILIENCEHUBV2_MIN_AVAILABILITY_SLO_TARGET - 1).to_string(),
                RESILIENCEHUBV2_MIN_AVAILABILITY_SLO_TARGET,
            ),
            path: "/Resources/Pol/Properties/AvailabilitySlo/Target".to_string(),
        },
    );
    row(
        // ANOTHER bounded property of the same type, which is what makes the rule about the
        // schema's bounds rather than about one member.
        "a multi-AZ recovery time below the floor its own schema states",
        json!({
            "AvailabilitySlo": {"Target": OFFERED_TARGETS[0]},
            "MultiAz": {"RtoInMinutes": RESILIENCEHUBV2_MIN_RECOVERY_MINUTES - 1},
        }),
        Expected::Refused {
            reason: below_the_floor(
                "MultiAz/RtoInMinutes",
                &(RESILIENCEHUBV2_MIN_RECOVERY_MINUTES - 1).to_string(),
                RESILIENCEHUBV2_MIN_RECOVERY_MINUTES,
            ),
            path: "/Resources/Pol/Properties/MultiAz/RtoInMinutes".to_string(),
        },
    );
    row(
        "a target the range admits and the service offers",
        json!({"AvailabilitySlo": {"Target": OFFERED_TARGETS[0]}}),
        Expected::Deployed,
    );
    row(
        // The published CEILING is inside the schema's range, so this stage admits it — and the
        // owning service, which offers only its own discrete service levels, is what refuses it.
        "a target that IS the published ceiling, which the owning service does not offer",
        json!({"AvailabilitySlo": {"Target": RESILIENCEHUBV2_MAX_AVAILABILITY_SLO_TARGET}}),
        Expected::LeftToTheService,
    );
    rows
}

/// The `ResourceStatusReason` of every stack-level `CREATE_FAILED` event of `stack`.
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

/// Every refusal row: a number outside the range the type's schema states is refused before
/// anything is provisioned, with the stage's own diagnosis on the resource's validation result
/// and no policy created for it — while a number the range admits is deployed, and one the range
/// admits but the owning service does not is refused by that service on the resource itself.
#[tokio::test]
async fn an_availability_target_outside_the_schemas_range_is_refused_before_provisioning() {
    for row in refusal_rows() {
        let router = router();
        let case = row.case;
        let stack = row.stack.as_str();
        let mut properties = row
            .properties
            .as_object()
            .cloned()
            .unwrap_or_else(serde_json::Map::new);
        properties.insert("Name".to_string(), json!("bounded-policy"));
        let template = json!({
            "Resources": {
                "Pol": {"Type": RESILIENCEHUBV2_POLICY, "Properties": Value::Object(properties)}
            },
            "Outputs": {"PolRef": {"Value": {"Ref": "Pol"}}}
        })
        .to_string();

        submitted(&router, case, stack, &template).await;
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        let expected_status = match row.expected {
            Expected::Deployed => status::CREATE_COMPLETE,
            _ => status::ROLLBACK_COMPLETE,
        };
        assert_eq!(
            settled, expected_status,
            "case {case:?}: expected the stack to settle {expected_status}, got {settled:?} with \
             failure reasons {:?}",
            stack_event_reasons(&router, REGION, stack).await
        );

        let results = validation_results(&router, case, stack).await;
        let policies = listed(&router, "/v2/list-policies", "policySummaries").await;
        let held = policies
            .iter()
            .any(|entry| text_of(entry, "name").as_deref() == Some("bounded-policy"));
        match &row.expected {
            Expected::Refused { reason, path } => {
                // The DETAIL of the refusal, on the validation result of the resource nothing
                // was done to.
                assert_eq!(
                    results,
                    vec![vec![
                        "Pol".to_string(),
                        RESILIENCEHUBV2_POLICY.to_string(),
                        VALIDATION_ERROR.to_string(),
                        PROPERTY_VALIDATION.to_string(),
                        "FAILED".to_string(),
                        "FAIL".to_string(),
                        reason.clone(),
                        path.clone(),
                    ]],
                    "case {case:?}: expected one validation result carrying {reason:?}, got \
                     {results:?}"
                );
                assert!(
                    !held,
                    "case {case:?}: expected no policy for a declaration refused before \
                     provisioning, got {policies:?}"
                );
            }
            Expected::Deployed => {
                assert!(
                    results.is_empty(),
                    "case {case:?}: expected no validation result, got {results:?}"
                );
                assert!(
                    held,
                    "case {case:?}: expected the policy to be created, got {policies:?}"
                );
            }
            Expected::LeftToTheService => {
                // Nothing for this stage to decide, so the failure is the OWNING service's own
                // refusal on the resource — never a validation result and never a
                // template-format error.
                assert!(
                    results.is_empty(),
                    "case {case:?}: expected this stage to judge nothing, got {results:?}"
                );
                let reasons = stack_event_reasons(&router, REGION, stack).await;
                assert!(
                    reasons
                        .iter()
                        .any(|reason| reason.contains("availabilitySlo.target")),
                    "case {case:?}: expected the owning service's own refusal of the target, got \
                     {reasons:?}"
                );
                assert!(
                    !held,
                    "case {case:?}: expected the rolled-back policy to be gone, got {policies:?}"
                );
            }
        }

        if matches!(row.expected, Expected::Refused { .. }) {
            // The stack's own failure event carries the stage's summary, not a template-format
            // error: the type IS one a template may declare.
            let summary = stack_failure_reasons(&router, case, stack).await;
            assert!(
                summary
                    .iter()
                    .all(|reason| !reason.contains(UNRECOGNIZED_TYPES)),
                "case {case:?}: expected no template-format error for a type AWS publishes, got \
                 {summary:?}"
            );
        }
    }
}

/// Each published type is recognised, and a near miss of one in the same namespace is not —
/// which is the restrictive half of the same rule.
#[tokio::test]
async fn the_published_types_are_recognised_while_a_neighbouring_name_is_not() {
    let router = router();
    let rows: &[(&str, &str, bool)] = &[
        ("the published policy type", RESILIENCEHUBV2_POLICY, true),
        ("the published service type", RESILIENCEHUBV2_SERVICE, true),
        (
            "the published service function type",
            RESILIENCEHUBV2_SERVICE_FUNCTION,
            true,
        ),
        ("the published system type", RESILIENCEHUBV2_SYSTEM, true),
        (
            "the published user journey type",
            RESILIENCEHUBV2_USER_JOURNEY,
            true,
        ),
        (
            "a name the namespace does not publish",
            "AWS::ResilienceHubV2::NotAThing",
            false,
        ),
        (
            "a near miss of the published policy type",
            "AWS::ResilienceHubV2::Policies",
            false,
        ),
    ];
    for (case, resource_type, recognised) in rows {
        let template = json!({
            "Resources": {"R": {"Type": resource_type, "Properties": {"Name": "admitted"}}}
        })
        .to_string();
        let (code, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &template)],
        )
        .await;
        if *recognised {
            assert_eq!(
                (code, body.contains(UNRECOGNIZED_TYPES)),
                (200, false),
                "case {case:?}: expected {resource_type} to be recognised, got {code} with {body}"
            );
        } else {
            assert_eq!(
                code, 400,
                "case {case:?}: expected {resource_type} to be refused, got {code} with {body}"
            );
            assert!(
                body.contains(&format!(
                    "Template format error: Unrecognized resource types: [{resource_type}]"
                )),
                "case {case:?}: expected the template-format refusal naming {resource_type}, got \
                 {body}"
            );
        }
    }
}
