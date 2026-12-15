// SPDX-License-Identifier: CC0-1.0

//! A stack that declares the Amazon Managed Service for Prometheus resource types deploys: the
//! workspace is created in that service's own control plane, the anomaly detector, the resource
//! policy and the rule groups namespace are created ON it, the stack publishes the identities
//! that service minted — and a declaration that service REFUSES fails the resource with its own
//! refusal and rolls the stack back.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so what the stack
//! publishes is what that service answered, and what that service refuses is a FAILED RESOURCE
//! rather than a template-format error.** Which is why every row reads the resource back
//! through that service's OWN wire rather than out of the stack alone: a record CloudFormation
//! keeps is not the provisioning.
//!
//! The rows of the deploy table differ along what the rule generalises over: WHICH of the four
//! types the stack declares (the workspace alone, the workspace with each of its three children,
//! and with two of them at once), whether the workspace's declaration carries an alias and tags
//! or no property at all, which published return value the output reads (`Ref`,
//! `Fn::GetAtt Arn`, `Fn::GetAtt WorkspaceId`, `Fn::GetAtt PrometheusEndpoint`), how a child
//! names its workspace (`Ref` and `Fn::GetAtt Arn`), whether a modelled number is quoted, and
//! the template spelling (JSON with long-form intrinsics, YAML with the short-form tags).
//!
//! The refusal rows differ along the CLASS of declaration that service refuses: a child whose
//! workspace it does not hold, and a Random Cut Forest query no supported PromQL aggregation
//! operator wraps. Each is reported on the resource that failed, with the owning service's own
//! exception name and sentence inside the provider envelope — never the
//! `Template format error: Unrecognized resource types` a type CloudFormation does not know is
//! refused with, which no row of either table may ever see.
//!
//! Every wait here polls the condition the harness's own waiter polls; nothing sleeps for a
//! span or asserts how long a step took.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, member, quoted_and_class, router, settled_stack, stack_event_reasons, REGION,
};
use crate::stack_lifecycle::output_value;

/// The four resource types under test.
const WORKSPACE: &str = "AWS::APS::Workspace";
const ANOMALY_DETECTOR: &str = "AWS::APS::AnomalyDetector";
const RESOURCE_POLICY: &str = "AWS::APS::ResourcePolicy";
const RULE_GROUPS_NAMESPACE: &str = "AWS::APS::RuleGroupsNamespace";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The terminal statuses a create, a rolled-back create and a delete reach.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The status that service serves a resource of this family in.
const ACTIVE: &str = "ACTIVE";

/// The status that service answers for a resource it does not hold (the modelled 404 of every
/// read of this family).
const NOT_FOUND_STATUS: u16 = 404;

/// One call of Amazon Managed Service for Prometheus over the `restJson1` wire its model
/// declares, on the URI that operation's own `@http` binding names, signed for `aps` — that
/// model's own `sigv4Name` — in the Region the stack's resources live in.
pub(crate) async fn amp_get(router: &MultiServiceRouter, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://aps.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("aps.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/aps/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed Amazon Managed Service for Prometheus request");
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

/// The `ws-` id a workspace ARN carries, which is what every call of that service on the
/// workspace takes.
pub(crate) fn workspace_id_of(arn: &str) -> String {
    arn.rsplit_once(":workspace/")
        .unwrap_or_else(|| panic!("{arn:?} is no workspace ARN"))
        .1
        .to_string()
}

/// The ARN prefix a workspace of this account and Region carries (`WorkspaceArn`:
/// `^arn:aws[-a-z]*:aps:[-a-z0-9]+:[0-9]{12}:workspace/.+$`), built from the account the engine
/// mints rather than from a literal.
fn workspace_arn_prefix() -> String {
    format!(
        "arn:aws:aps:{REGION}:{}:workspace/",
        engine::emulator_account_id()
    )
}

/// What one row expects of a child the stack declares on its workspace.
enum Child {
    /// A rule groups namespace: the name it is addressed by and the rules document it holds.
    Namespace {
        output: &'static str,
        name: &'static str,
        data: &'static str,
    },
    /// The resource-based policy attached to the workspace, and the document it grants with.
    Policy {
        output: &'static str,
        document: &'static str,
    },
    /// An anomaly detector: the alias it is known by and the query it evaluates.
    Detector {
        output: &'static str,
        alias: &'static str,
        query: &'static str,
    },
}

/// One row of the deploy table: a template, and what the resources it declares must be.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: String,
    /// The alias the workspace must report, or `None` for a declaration that states none.
    alias: Option<&'static str>,
    children: Vec<Child>,
}

/// The rules documents the namespace rows hold, in the Prometheus rule-file form a rule groups
/// namespace's `data` carries.
const RULES: &str =
    "groups:\n  - name: example\n    rules:\n      - record: job:up:sum\n        expr: sum(up)\n";
const OTHER_RULES: &str =
    "groups:\n  - name: alerting\n    rules:\n      - alert: Down\n        expr: sum(up) == 0\n";

/// The policy document the policy row grants with — a resource-based policy over the
/// workspace's own query actions.
const POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Sid":"Query","Effect":"Allow","Principal":{"AWS":"*"},"Action":["aps:QueryMetrics"],"Resource":"*"}]}"#;

/// The four workspace outputs every row reads back, as the template writes them.
fn workspace_outputs() -> Value {
    json!({
        "WorkspaceRef": {"Value": {"Ref": "Workspace"}},
        "WorkspaceArn": {"Value": {"Fn::GetAtt": ["Workspace", "Arn"]}},
        "WorkspaceId": {"Value": {"Fn::GetAtt": ["Workspace", "WorkspaceId"]}},
        "Endpoint": {"Value": {"Fn::GetAtt": ["Workspace", "PrometheusEndpoint"]}},
    })
}

/// One output document with the workspace's four outputs and the keys `extra` adds.
fn outputs_with(extra: &[(&str, Value)]) -> Value {
    let mut outputs = workspace_outputs();
    let members = outputs.as_object_mut().expect("an output document");
    for (key, value) in extra {
        members.insert((*key).to_string(), value.clone());
    }
    outputs
}

fn rows() -> Vec<Row> {
    vec![
        // The workspace alone, with an alias and the type's own `Tags`, every published return
        // value read back, in JSON with long-form intrinsics.
        Row {
            case: "the workspace alone, with an alias and tags",
            stack: "aps-workspace-round-trip",
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    "Workspace": {
                        "Type": WORKSPACE,
                        "Properties": {
                            "Alias": "metrics-prod",
                            "Tags": [{"Key": "team", "Value": "observability"}],
                        }
                    }
                },
                "Outputs": workspace_outputs(),
            })
            .to_string(),
            alias: Some("metrics-prod"),
            children: Vec::new(),
        },
        // A workspace declaring NO property at all: every property of the type is optional, and
        // such a workspace is still one that service holds and serves.
        Row {
            case: "a workspace whose declaration states no property",
            stack: "aps-workspace-bare",
            template: json!({
                "Resources": {"Workspace": {"Type": WORKSPACE}},
                "Outputs": workspace_outputs(),
            })
            .to_string(),
            alias: None,
            children: Vec::new(),
        },
        // The workspace with a RULE GROUPS NAMESPACE on it, in YAML with the short-form
        // intrinsic tags: the child names its workspace by the ARN the sibling publishes.
        Row {
            case: "a rule groups namespace on the workspace, YAML spelling",
            stack: "aps-rule-groups-namespace",
            template: format!(
                "\
Resources:
  Workspace:
    Type: {WORKSPACE}
    Properties:
      Alias: metrics-rules
  Rules:
    Type: {RULE_GROUPS_NAMESPACE}
    Properties:
      Name: alerts
      Workspace: !GetAtt Workspace.Arn
      Data: |
{}
Outputs:
  WorkspaceRef:
    Value: !Ref Workspace
  WorkspaceArn:
    Value: !GetAtt Workspace.Arn
  WorkspaceId:
    Value: !GetAtt Workspace.WorkspaceId
  Endpoint:
    Value: !GetAtt Workspace.PrometheusEndpoint
  RulesRef:
    Value: !Ref Rules
",
                indented(RULES, 8)
            ),
            alias: Some("metrics-rules"),
            children: vec![Child::Namespace {
                output: "RulesRef",
                name: "alerts",
                data: RULES,
            }],
        },
        // The workspace with the RESOURCE POLICY that grants another principal access to it.
        Row {
            case: "a resource policy on the workspace",
            stack: "aps-resource-policy",
            template: json!({
                "Resources": {
                    "Workspace": {
                        "Type": WORKSPACE,
                        "Properties": {"Alias": "metrics-shared"}
                    },
                    "Policy": {
                        "Type": RESOURCE_POLICY,
                        "Properties": {
                            "WorkspaceArn": {"Fn::GetAtt": ["Workspace", "Arn"]},
                            "PolicyDocument": POLICY,
                        }
                    }
                },
                "Outputs": outputs_with(&[("PolicyRef", json!({"Value": {"Ref": "Policy"}}))]),
            })
            .to_string(),
            alias: Some("metrics-shared"),
            children: vec![Child::Policy {
                output: "PolicyRef",
                document: POLICY,
            }],
        },
        // The workspace with TWO children at once: an anomaly detector evaluating an aggregated
        // query — named by `Ref`, with a quoted interval, labels, tags, a missing-data action
        // and both near-expected thresholds — and a second rule groups namespace beside it.
        Row {
            case: "an anomaly detector and a rule groups namespace on one workspace",
            stack: "aps-anomaly-detector",
            template: json!({
                "Resources": {
                    "Workspace": {
                        "Type": WORKSPACE,
                        "Properties": {"Alias": "metrics-anomalies"}
                    },
                    "Detector": {
                        "Type": ANOMALY_DETECTOR,
                        "Properties": {
                            "Workspace": {"Ref": "Workspace"},
                            "Alias": "up-detector",
                            // Quoted, as a template that fed the value through a `Ref` to a
                            // `String` parameter writes it: the member is modelled as a number.
                            "EvaluationIntervalInSeconds": "300",
                            "MissingDataAction": {"Skip": true},
                            "Labels": {"severity": "high"},
                            "Tags": [{"Key": "team", "Value": "observability"}],
                            "Configuration": {
                                "RandomCutForest": {
                                    "Query": "sum(up)",
                                    "ShingleSize": 8,
                                    "SampleSize": 256,
                                    "IgnoreNearExpectedFromAbove": {"Ratio": 0.1},
                                    "IgnoreNearExpectedFromBelow": {"Amount": 1},
                                }
                            },
                        }
                    },
                    "Rules": {
                        "Type": RULE_GROUPS_NAMESPACE,
                        "Properties": {
                            "Name": "recording",
                            "Workspace": {"Fn::GetAtt": ["Workspace", "Arn"]},
                            "Data": OTHER_RULES,
                        }
                    }
                },
                "Outputs": outputs_with(&[
                    ("DetectorRef", json!({"Value": {"Ref": "Detector"}})),
                    ("RulesRef", json!({"Value": {"Ref": "Rules"}})),
                ]),
            })
            .to_string(),
            alias: Some("metrics-anomalies"),
            children: vec![
                Child::Detector {
                    output: "DetectorRef",
                    alias: "up-detector",
                    query: "sum(up)",
                },
                Child::Namespace {
                    output: "RulesRef",
                    name: "recording",
                    data: OTHER_RULES,
                },
            ],
        },
    ]
}

/// One document with every line indented by `spaces`, which is what a YAML block scalar takes.
fn indented(document: &str, spaces: usize) -> String {
    let pad = " ".repeat(spaces);
    document
        .lines()
        .map(|line| format!("{pad}{line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Submit one template and assert the submission was ADMITTED — the half of the rule a client
/// sees before any resource is attempted.
async fn create_stack(router: &MultiServiceRouter, case: &str, stack: &str, template: &str) {
    let (status, body) = call(
        router,
        "CreateStack",
        &[member("StackName", stack), member("TemplateBody", template)],
    )
    .await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every AWS::APS::* type to be recognised, got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
}

#[tokio::test]
async fn a_deployed_stack_publishes_the_prometheus_resources_that_service_made() {
    for row in rows() {
        let router = router();
        let case = row.case;
        create_stack(&router, case, row.stack, &row.template).await;
        let body = settled_stack(case, &router, REGION, row.stack).await;
        let reasons = stack_event_reasons(&router, REGION, row.stack).await;
        assert!(
            body.contains(CREATE_COMPLETE),
            "case {case:?}: expected the create to complete, got {body} with {reasons:?}"
        );
        let outputs: BTreeMap<String, String> = ["WorkspaceRef", "WorkspaceArn", "WorkspaceId", "Endpoint"]
            .into_iter()
            .chain(row.children.iter().map(child_output))
            .map(|key| {
                let value = output_value(&body, key).unwrap_or_else(|| {
                    panic!("case {case:?}: no {key} output in {body}")
                });
                (key.to_string(), value)
            })
            .collect();
        let output = |key: &str| outputs[key].clone();

        // "Ref returns the workspace ARN", so the two outputs are one value, of the form that
        // service's own `WorkspaceArn` publishes.
        let arn = output("WorkspaceArn");
        assert_eq!(
            output("WorkspaceRef"),
            arn,
            "case {case:?}: expected Ref to return the workspace ARN, got {body}"
        );
        assert!(
            arn.starts_with(&workspace_arn_prefix()) && arn.len() > workspace_arn_prefix().len(),
            "case {case:?}: expected a workspace ARN of the modelled form, got {arn:?}"
        );
        let workspace_id = workspace_id_of(&arn);
        assert_eq!(
            output("WorkspaceId"),
            workspace_id,
            "case {case:?}: expected the published id to be the one inside the ARN, got {body}"
        );

        // The identity the stack published is one the OWNING service resolves, and what it
        // resolves to is the workspace the template declared.
        let (status, reported) = amp_get(&router, &format!("/workspaces/{workspace_id}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the published workspace {workspace_id:?} to resolve in \
             Amazon Managed Service for Prometheus, got {status} with {reported}"
        );
        let workspace = reported
            .get("workspace")
            .unwrap_or_else(|| panic!("case {case:?}: no workspace in {reported}"));
        assert_eq!(
            workspace.get("arn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: expected that service to hold the published ARN, got {workspace}"
        );
        assert_eq!(
            workspace
                .get("status")
                .and_then(|status| status.get("statusCode"))
                .and_then(Value::as_str),
            Some(ACTIVE),
            "case {case:?}: expected the workspace to be serving, got {workspace}"
        );
        assert_eq!(
            workspace.get("alias").and_then(Value::as_str),
            row.alias,
            "case {case:?}: expected the declared alias to be the one the workspace carries, \
             got {workspace}"
        );

        // The endpoint the stack publishes is the one that service serves the workspace at —
        // its own announced path — under an address the client that reads it off the stack can
        // reach, rather than the host the in-process provisioning call was addressed to.
        let described = workspace
            .get("prometheusEndpoint")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no prometheusEndpoint in {workspace}"));
        let path = described
            .split_once("://")
            .and_then(|(_, authority)| authority.find('/').map(|slash| &authority[slash..]))
            .unwrap_or_else(|| panic!("case {case:?}: {described:?} is no URL"));
        let published = output("Endpoint");
        assert!(
            published.ends_with(path),
            "case {case:?}: expected the published endpoint to carry the path that service \
             announced ({path:?}), got {published:?}"
        );
        assert!(
            published.starts_with("https://") && !published.contains("amazonaws.com"),
            "case {case:?}: expected the published endpoint to lead back to this emulator, got \
             {published:?}"
        );

        for child in &row.children {
            assert_child(&router, case, &arn, &workspace_id, child, &outputs).await;
        }

        // Deleting the stack takes every one of them away in the service that owns them.
        let (status, deleted) =
            call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {deleted}"
        );
        let left = settled_stack(case, &router, REGION, row.stack).await;
        assert!(
            left.is_empty() || left.contains("DELETE_COMPLETE"),
            "case {case:?}: expected the stack to be deleted, got {left}"
        );
        let (status, reported) = amp_get(&router, &format!("/workspaces/{workspace_id}")).await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected the workspace to be gone with the stack, got {status} \
             with {reported}"
        );
    }
}

/// The output key one declared child publishes its identity under.
fn child_output(child: &Child) -> &'static str {
    match child {
        Child::Namespace { output, .. }
        | Child::Policy { output, .. }
        | Child::Detector { output, .. } => output,
    }
}

/// Assert one declared child of the workspace really is there, in the service that owns it, and
/// that the stack published the identity that service holds it under.
async fn assert_child(
    router: &MultiServiceRouter,
    case: &str,
    workspace_arn: &str,
    workspace_id: &str,
    child: &Child,
    outputs: &BTreeMap<String, String>,
) {
    let published = outputs[child_output(child)].clone();
    match child {
        Child::Namespace { name, data, .. } => {
            assert!(
                published.contains(&format!(":rulegroupsnamespace/{workspace_id}/{name}")),
                "case {case:?}: expected Ref to return the namespace ARN that service holds it \
                 under, got {published:?}"
            );
            let (status, reported) = amp_get(
                router,
                &format!("/workspaces/{workspace_id}/rulegroupsnamespaces/{name}"),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the namespace {name:?} to resolve, got {status} with \
                 {reported}"
            );
            let namespace = reported
                .get("ruleGroupsNamespace")
                .unwrap_or_else(|| panic!("case {case:?}: no ruleGroupsNamespace in {reported}"));
            assert_eq!(
                namespace.get("arn").and_then(Value::as_str),
                Some(published.as_str()),
                "case {case:?}: expected that service to hold the published ARN, got {namespace}"
            );
            assert_eq!(
                namespace
                    .get("status")
                    .and_then(|status| status.get("statusCode"))
                    .and_then(Value::as_str),
                Some(ACTIVE),
                "case {case:?}: expected the namespace to be serving, got {namespace}"
            );
            // `data` is a blob, which the restJson1 wire carries base64-encoded: the rules the
            // declaration stated are the bytes that service holds.
            let held = namespace
                .get("data")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let held = aws_smithy_types::base64::decode(held).unwrap_or_else(|error| {
                panic!("case {case:?}: the held data is no base64: {error}")
            });
            assert_eq!(
                String::from_utf8_lossy(&held),
                *data,
                "case {case:?}: expected the declared rules to be the document that service \
                 holds, got {namespace}"
            );
        }
        Child::Policy { document, .. } => {
            // The resource IS the attachment, so "Ref returns" the workspace the policy is on.
            assert_eq!(
                published, workspace_arn,
                "case {case:?}: expected Ref to return the workspace the policy is attached to"
            );
            let (status, reported) =
                amp_get(router, &format!("/workspaces/{workspace_id}/policy")).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the workspace to carry a policy, got {status} with \
                 {reported}"
            );
            assert_eq!(
                reported.get("policyDocument").and_then(Value::as_str),
                Some(*document),
                "case {case:?}: expected the declared document to be the one in force, got \
                 {reported}"
            );
            assert_eq!(
                reported.get("policyStatus").and_then(Value::as_str),
                Some(ACTIVE),
                "case {case:?}: expected the policy to be in force, got {reported}"
            );
        }
        Child::Detector { alias, query, .. } => {
            assert!(
                published.contains(&format!(":anomalydetector/{workspace_id}/ad-")),
                "case {case:?}: expected Ref to return the detector ARN that service minted, \
                 got {published:?}"
            );
            let detector_id = published
                .rsplit_once('/')
                .unwrap_or_else(|| panic!("case {case:?}: {published:?} is no detector ARN"))
                .1
                .to_string();
            let (status, reported) = amp_get(
                router,
                &format!("/workspaces/{workspace_id}/anomalydetectors/{detector_id}"),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the detector {detector_id:?} to resolve, got {status} \
                 with {reported}"
            );
            let detector = reported
                .get("anomalyDetector")
                .unwrap_or_else(|| panic!("case {case:?}: no anomalyDetector in {reported}"));
            assert_eq!(
                detector.get("arn").and_then(Value::as_str),
                Some(published.as_str()),
                "case {case:?}: expected that service to hold the published ARN, got {detector}"
            );
            assert_eq!(
                detector.get("alias").and_then(Value::as_str),
                Some(*alias),
                "case {case:?}: expected the declared alias, got {detector}"
            );
            assert_eq!(
                detector
                    .get("evaluationIntervalInSeconds")
                    .and_then(Value::as_i64),
                Some(300),
                "case {case:?}: expected the declared interval to reach the member the model \
                 types as a number, got {detector}"
            );
            assert_eq!(
                detector
                    .get("configuration")
                    .and_then(|configuration| configuration.get("randomCutForest"))
                    .and_then(|forest| forest.get("query"))
                    .and_then(Value::as_str),
                Some(*query),
                "case {case:?}: expected the declared query to be the one the detector \
                 evaluates, got {detector}"
            );
            assert_eq!(
                detector
                    .get("status")
                    .and_then(|status| status.get("statusCode"))
                    .and_then(Value::as_str),
                Some(ACTIVE),
                "case {case:?}: expected the detector to be serving, got {detector}"
            );
        }
    }
}

#[tokio::test]
async fn a_declaration_that_service_refuses_fails_its_resource_and_rolls_the_stack_back() {
    // (case, the stack, the template, the exception name and sentence that service answers).
    // Each row's declaration is one that service itself refuses: a child of a workspace it does
    // not hold, and a Random Cut Forest query no supported PromQL aggregation operator wraps.
    let absent_workspace =
        format!("{}ws-00000000-0000-4000-8000-000000000000", workspace_arn_prefix());
    let rows: Vec<(&str, &str, String, &str)> = vec![
        (
            "a rule groups namespace in a workspace that service does not hold",
            "aps-namespace-missing-workspace",
            json!({
                "Resources": {
                    "Rules": {
                        "Type": RULE_GROUPS_NAMESPACE,
                        "Properties": {
                            "Name": "alerts",
                            "Workspace": absent_workspace,
                            "Data": RULES,
                        }
                    }
                }
            })
            .to_string(),
            "ResourceNotFoundException: Workspace not found.",
        ),
        (
            "an anomaly detector whose query no aggregation operator wraps",
            "aps-detector-unaggregated",
            json!({
                "Resources": {
                    "Workspace": {
                        "Type": WORKSPACE,
                        "Properties": {"Alias": "metrics-refused"}
                    },
                    "Detector": {
                        "Type": ANOMALY_DETECTOR,
                        "Properties": {
                            "Workspace": {"Fn::GetAtt": ["Workspace", "Arn"]},
                            "Alias": "bare-selector",
                            "Configuration": {"RandomCutForest": {"Query": "up"}},
                        }
                    }
                }
            })
            .to_string(),
            "ValidationException: Unsupported PromQL expression for RandomCutForest, \
             expression's root must be a supported aggregation operator",
        ),
    ];

    for (case, stack, template, refusal) in rows {
        let router = router();
        create_stack(&router, case, stack, &template).await;
        let body = settled_stack(case, &router, REGION, stack).await;
        assert!(
            body.contains(ROLLBACK_COMPLETE),
            "case {case:?}: expected the stack to roll back, got {body}"
        );
        assert!(
            !body.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected the refusal to be the owning service's, got {body}"
        );

        // The refusal is reported ON the resource that failed, inside the provider envelope and
        // in the owning service's own words — its exception name and its sentence — rather than
        // as a verdict on the template's form.
        let reasons = stack_event_reasons(&router, REGION, stack).await;
        let quoted: Vec<String> = reasons
            .iter()
            .filter(|reason| reason.contains("Resource handler returned message"))
            .map(|reason| quoted_and_class(case, reason).0)
            .collect();
        assert!(
            quoted.iter().any(|message| message == refusal),
            "case {case:?}: expected the failed resource to carry {refusal:?}, got {quoted:?} \
             among {reasons:?}"
        );
    }
}
