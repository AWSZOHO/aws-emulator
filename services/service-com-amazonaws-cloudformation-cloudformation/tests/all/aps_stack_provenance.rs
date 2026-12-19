// SPDX-License-Identifier: CC0-1.0

//! What a stack's provisioning records ON the Amazon Managed Service for Prometheus resources
//! it declares, read back through that service's own API, with it mounted beside
//! CloudFormation on one engine.
//!
//! RULE: a resource CloudFormation provisions carries, in the service that owns it, the
//! stack-level `Tags` the stack operation supplied PLUS the three tags CloudFormation records
//! itself — `aws:cloudformation:stack-name` (the stack's name), `aws:cloudformation:stack-id`
//! (its id) and `aws:cloudformation:logical-id` (the resource's logical id in the template) —
//! and a key the resource's own declaration states keeps that declaration's value, except
//! those three, which are CloudFormation's to set whatever a declaration spells. Those keys
//! sit in the namespace AWS reserves, which the owning service refuses to a CALLER and takes
//! from the provisioning path that is AWS's own.
//!
//! Those three tags are the resource-to-stack reverse lookup: a client holding only a
//! workspace or a namespace uses them to discover the stack that owns it, to tell a
//! stack-managed resource from a hand-made one, and to attribute cost or scope policy by
//! stack. A resource provisioned without them answers its owning service's read with no stack
//! attribution at all.
//!
//! The rows differ along what the rule generalises over: the resource TYPE whose tags are read
//! (an `AWS::APS::Workspace`, whose tags ride on `CreateWorkspace`, an
//! `AWS::APS::RuleGroupsNamespace`, whose tags ride on `CreateRuleGroupsNamespace` on the
//! workspace it lives in, and an `AWS::APS::AnomalyDetector`, whose tags ride on
//! `CreateAnomalyDetector` on that same workspace) and what the declaration's own `Tags` ask
//! for (none, one of its own, a key the stack also states, and a key that is CloudFormation's
//! own). Every resource is a resource of ONE stack, so the two stack-level tags are the same
//! across the rows while `aws:cloudformation:logical-id` differs per resource. Every expected
//! value is computed from what the row declares plus the stack id `DescribeStacks` reports —
//! never read back out of the answer being checked.
//!
//! Every wait here polls the condition the harness's own waiter polls; nothing sleeps for a
//! span or asserts how long a step took.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::aps_provisioning::{amp_get, workspace_id_of};
use crate::harness::{call, member, router, settled_stack, xml_text, REGION};
use crate::stack_lifecycle::output_value;
use crate::stack_tag_propagation::{expected_tags, tag_members};

/// The stack every row is deployed in: one provisioning is what the rule is about, so the rows
/// are resources of ONE stack rather than a stack each.
const STACK: &str = "aps-stack-provenance";

/// The stack-level `Tags` the `CreateStack` call supplies, which every resource of the stack
/// must carry beside CloudFormation's own three.
const STACK_TAGS: &[(&str, &str)] = &[("sim2real", STACK), ("owner", "the-stack")];

/// The logical id of the workspace every namespace of this stack lives in.
const WORKSPACE: &str = "Metrics";

/// The rules document each namespace holds, in the Prometheus rule-file form a rule groups
/// namespace's `data` carries.
const RULES: &str =
    "groups:\n  - name: example\n    rules:\n      - record: job:up:sum\n        expr: sum(up)\n";

/// The query an anomaly detector row evaluates: a PromQL expression wrapped in an
/// aggregation operator, which is what `RandomCutForestConfiguration$query` takes.
const QUERY: &str = "sum(up)";

/// Which of the taggable types of this family one row declares, and the handle that service
/// addresses a resource of that type by.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// The workspace every other row's resource lives on. Its tags ride on `CreateWorkspace`.
    Workspace,
    /// A rule groups namespace, addressed by the name it holds inside its workspace. Its tags
    /// ride on `CreateRuleGroupsNamespace`.
    Namespace(&'static str),
    /// An anomaly detector, created under this alias. Its tags ride on
    /// `CreateAnomalyDetector`, and the `ad-` id that service minted for it is read off the
    /// ARN the stack publishes.
    Detector(&'static str),
}

/// One declared resource of the stack whose tags are read back.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The logical id the template declares it under, which is also what
    /// `aws:cloudformation:logical-id` must carry.
    logical_id: &'static str,
    /// Which type the row declares, and how that service addresses it.
    kind: Kind,
    /// The `Tags` the declaration asks for.
    declared_tags: &'static [(&'static str, &'static str)],
    /// The declared tags that must read back under their declared value: every one whose key
    /// is the declaration's own to set, which is every one outside the three CloudFormation
    /// records itself.
    kept_tags: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        // The workspace itself, declaring one tag of its own.
        case: "the workspace, declaring a tag of its own",
        logical_id: WORKSPACE,
        kind: Kind::Workspace,
        declared_tags: &[("team", "observability")],
        kept_tags: &[("team", "observability")],
    },
    Row {
        // The recorded shape: a namespace carrying one tag of its own, so the stack's two
        // tags, that tag and CloudFormation's three are the whole set.
        case: "a namespace declaring a tag of its own",
        logical_id: "Rules",
        kind: Kind::Namespace("aps-provenance-rules"),
        declared_tags: &[("rules-owner", "aps-provenance-rules")],
        kept_tags: &[("rules-owner", "aps-provenance-rules")],
    },
    Row {
        // A declaration stating no tags at all: the stack's two and CloudFormation's three are
        // the whole set.
        case: "a namespace declaring no tags of its own",
        logical_id: "Bare",
        kind: Kind::Namespace("aps-provenance-bare"),
        declared_tags: &[],
        kept_tags: &[],
    },
    Row {
        // A key the stack ALSO states: the declaration is the more specific statement about
        // this one resource, so its value is the one the namespace carries. And a declaration
        // spelling one of CloudFormation's OWN three keys does not displace it, wherever it is
        // written.
        case: "a namespace restating a stack key and one of CloudFormation's own",
        logical_id: "Claimed",
        kind: Kind::Namespace("aps-provenance-claimed"),
        declared_tags: &[
            ("owner", "the-resource"),
            ("aws:cloudformation:logical-id", "NotThisOne"),
        ],
        kept_tags: &[("owner", "the-resource")],
    },
    Row {
        // An anomaly detector carrying one tag of its own: the third taggable type of this
        // family, whose tags ride on a create of its own on the same workspace.
        case: "a detector declaring a tag of its own",
        logical_id: "Detector",
        kind: Kind::Detector("aps-provenance-detector"),
        declared_tags: &[("detector-owner", "aps-provenance-detector")],
        kept_tags: &[("detector-owner", "aps-provenance-detector")],
    },
    Row {
        // A detector declaring no tags at all: the stack's two and CloudFormation's three are
        // the whole set, so the three are not something a declared tag set drags along.
        case: "a detector declaring no tags of its own",
        logical_id: "BareDetector",
        kind: Kind::Detector("aps-provenance-bare-detector"),
        declared_tags: &[],
        kept_tags: &[],
    },
    Row {
        // A detector restating a stack key and one of CloudFormation's own — here the key
        // naming the stack's ID, so the exception is pinned on another of the three.
        case: "a detector restating a stack key and one of CloudFormation's own",
        logical_id: "ClaimedDetector",
        kind: Kind::Detector("aps-provenance-claimed-detector"),
        declared_tags: &[
            ("owner", "the-detector"),
            ("aws:cloudformation:stack-id", "not-this-stack"),
        ],
        kept_tags: &[("owner", "the-detector")],
    },
];

/// The `Tags` property a row declares, as the `[{Key, Value}]` list the type publishes.
fn declared_tags(row: &Row) -> Option<Value> {
    if row.declared_tags.is_empty() {
        return None;
    }
    Some(Value::Array(
        row.declared_tags
            .iter()
            .map(|(key, value)| json!({"Key": key, "Value": value}))
            .collect(),
    ))
}

/// The output key one row's handle is published under: `Ref` returns the ARN that service
/// holds each of these resources under, which is what the read of its tags is addressed by.
fn handle_output(row: &Row) -> String {
    format!("{}Handle", row.logical_id)
}

/// The template declaring every row, and publishing each declared resource's own handle as an
/// output — for the workspace the ARN every call of that service on it takes, and for a
/// detector the ARN the `ad-` id that service minted sits inside.
fn template() -> String {
    let mut resources = serde_json::Map::new();
    let mut outputs = serde_json::Map::new();
    for row in ROWS {
        let mut properties = serde_json::Map::new();
        if let Some(tags) = declared_tags(row) {
            properties.insert("Tags".to_string(), tags);
        }
        let resource_type = match row.kind {
            Kind::Workspace => "AWS::APS::Workspace",
            Kind::Namespace(name) => {
                properties.insert("Name".to_string(), json!(name));
                properties.insert("Data".to_string(), json!(RULES));
                properties.insert("Workspace".to_string(), json!({"Ref": WORKSPACE}));
                "AWS::APS::RuleGroupsNamespace"
            }
            Kind::Detector(alias) => {
                properties.insert("Alias".to_string(), json!(alias));
                properties.insert("Workspace".to_string(), json!({"Ref": WORKSPACE}));
                properties.insert(
                    "Configuration".to_string(),
                    json!({"RandomCutForest": {"Query": QUERY}}),
                );
                "AWS::APS::AnomalyDetector"
            }
        };
        resources.insert(
            row.logical_id.to_string(),
            json!({
                "Type": resource_type,
                "Properties": Value::Object(properties),
            }),
        );
        outputs.insert(
            handle_output(row),
            json!({"Value": {"Ref": row.logical_id}}),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": resources,
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// The `tags` map one answer of that service reports, as a client reads it.
fn reported_tags(answered: &Value, path: &[&str]) -> BTreeMap<String, String> {
    let mut held = answered;
    for segment in path {
        held = match held.get(segment) {
            Some(found) => found,
            None => return BTreeMap::new(),
        };
    }
    held.as_object()
        .map(|map| {
            map.iter()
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

/// The `ad-` id an anomaly detector ARN carries, which is what `DescribeAnomalyDetector`
/// takes beside the workspace: that service minted it, so it is read off the ARN the stack
/// published for the detector rather than out of the answer being checked.
fn detector_id_of(arn: &str) -> &str {
    arn.rsplit_once(":anomalydetector/")
        .unwrap_or_else(|| panic!("{arn:?} is no anomaly detector ARN"))
        .1
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("{arn:?} names no detector inside its workspace"))
        .1
}

/// The tags that service holds for one row's resource, with the status it answered.
///
/// `published` is the handle the stack published for that resource — the ARN `Ref` returns —
/// which is what addresses the read of its tags.
async fn tags_of(
    router: &MultiServiceRouter,
    row: &Row,
    workspace_id: &str,
    published: &str,
) -> (u16, Value, BTreeMap<String, String>) {
    let (uri, path): (String, &[&str]) = match row.kind {
        Kind::Workspace => (
            format!("/workspaces/{workspace_id}"),
            &["workspace", "tags"],
        ),
        Kind::Namespace(name) => (
            format!("/workspaces/{workspace_id}/rulegroupsnamespaces/{name}"),
            &["ruleGroupsNamespace", "tags"],
        ),
        Kind::Detector(_) => (
            format!(
                "/workspaces/{workspace_id}/anomalydetectors/{}",
                detector_id_of(published)
            ),
            &["anomalyDetector", "tags"],
        ),
    };
    let (status, answered) = amp_get(router, &uri).await;
    let held = reported_tags(&answered, path);
    (status, answered, held)
}

#[tokio::test]
async fn a_stacks_aps_resources_carry_the_stacks_tags_and_cloudformations_own_records() {
    let router = router();
    let mut members = vec![
        member("StackName", STACK),
        member("TemplateBody", &template()),
    ];
    members.extend(tag_members(STACK_TAGS));
    let (status, body) = call(&router, "CreateStack", &members).await;
    assert_eq!(
        status, 200,
        "CreateStack must answer 200, got {status} {body}"
    );

    let described = settled_stack("the stack", &router, REGION, STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "expected the create to complete, got {described}"
    );
    let stack_id = xml_text(&described, "StackId").unwrap_or_default();
    assert!(
        !stack_id.is_empty(),
        "expected the stack to report its id, got {described}"
    );
    let handles: BTreeMap<String, String> = ROWS
        .iter()
        .map(|row| {
            let key = handle_output(row);
            let published = output_value(&described, &key)
                .unwrap_or_else(|| panic!("the stack published no {key} output in {described}"));
            (key, published)
        })
        .collect();
    let workspace_row = ROWS
        .iter()
        .find(|row| matches!(row.kind, Kind::Workspace))
        .expect("one row declares the workspace the others live on");
    let workspace_id = workspace_id_of(&handles[&handle_output(workspace_row)]);

    for row in ROWS {
        let case = row.case;
        let published = handles[&handle_output(row)].clone();
        let (status, answered, held) = tags_of(&router, row, &workspace_id, &published).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected that service to hold the resource the stack created, got \
             {status} {answered}"
        );
        let expected = expected_tags(STACK_TAGS, row.kept_tags, STACK, &stack_id, row.logical_id);
        assert_eq!(
            held, expected,
            "case {case:?}: expected the stack's tags and CloudFormation's own three on the \
             resource, got {held:?}"
        );
    }
}
