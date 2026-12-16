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
//! (an `AWS::APS::Workspace`, whose tags ride on `CreateWorkspace`, and an
//! `AWS::APS::RuleGroupsNamespace`, whose tags ride on `CreateRuleGroupsNamespace` on the
//! workspace it lives in) and what the declaration's own `Tags` ask for (none, one of its own,
//! a key the stack also states, and a key that is CloudFormation's own). Every resource is a
//! resource of ONE stack, so the two stack-level tags are the same across the rows while
//! `aws:cloudformation:logical-id` differs per resource. Every expected value is computed from
//! what the row declares plus the stack id `DescribeStacks` reports — never read back out of
//! the answer being checked.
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

/// One declared resource of the stack whose tags are read back.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The logical id the template declares it under, which is also what
    /// `aws:cloudformation:logical-id` must carry.
    logical_id: &'static str,
    /// The name a rule groups namespace is addressed by inside its workspace, or `""` for the
    /// row that IS the workspace.
    namespace: &'static str,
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
        namespace: "",
        declared_tags: &[("team", "observability")],
        kept_tags: &[("team", "observability")],
    },
    Row {
        // The recorded shape: a namespace carrying one tag of its own, so the stack's two
        // tags, that tag and CloudFormation's three are the whole set.
        case: "a namespace declaring a tag of its own",
        logical_id: "Rules",
        namespace: "aps-provenance-rules",
        declared_tags: &[("rules-owner", "aps-provenance-rules")],
        kept_tags: &[("rules-owner", "aps-provenance-rules")],
    },
    Row {
        // A declaration stating no tags at all: the stack's two and CloudFormation's three are
        // the whole set.
        case: "a namespace declaring no tags of its own",
        logical_id: "Bare",
        namespace: "aps-provenance-bare",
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
        namespace: "aps-provenance-claimed",
        declared_tags: &[
            ("owner", "the-resource"),
            ("aws:cloudformation:logical-id", "NotThisOne"),
        ],
        kept_tags: &[("owner", "the-resource")],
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

/// The template declaring every row, and publishing the workspace's ARN as an output — the
/// handle every call of that service on the workspace takes.
fn template() -> String {
    let mut resources = serde_json::Map::new();
    for row in ROWS {
        let mut properties = serde_json::Map::new();
        if let Some(tags) = declared_tags(row) {
            properties.insert("Tags".to_string(), tags);
        }
        if row.namespace.is_empty() {
            resources.insert(
                row.logical_id.to_string(),
                json!({
                    "Type": "AWS::APS::Workspace",
                    "Properties": Value::Object(properties),
                }),
            );
            continue;
        }
        properties.insert("Name".to_string(), json!(row.namespace));
        properties.insert("Data".to_string(), json!(RULES));
        properties.insert("Workspace".to_string(), json!({"Ref": WORKSPACE}));
        resources.insert(
            row.logical_id.to_string(),
            json!({
                "Type": "AWS::APS::RuleGroupsNamespace",
                "Properties": Value::Object(properties),
            }),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": resources,
        "Outputs": {"WorkspaceArn": {"Value": {"Ref": WORKSPACE}}},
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

/// The tags that service holds for one row's resource, with the status it answered.
async fn tags_of(
    router: &MultiServiceRouter,
    row: &Row,
    workspace_id: &str,
) -> (u16, Value, BTreeMap<String, String>) {
    if row.namespace.is_empty() {
        let (status, answered) = amp_get(router, &format!("/workspaces/{workspace_id}")).await;
        let held = reported_tags(&answered, &["workspace", "tags"]);
        return (status, answered, held);
    }
    let (status, answered) = amp_get(
        router,
        &format!(
            "/workspaces/{workspace_id}/rulegroupsnamespaces/{}",
            row.namespace
        ),
    )
    .await;
    let held = reported_tags(&answered, &["ruleGroupsNamespace", "tags"]);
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
    let workspace_arn = output_value(&described, "WorkspaceArn")
        .unwrap_or_else(|| panic!("the stack published no workspace ARN in {described}"));
    let workspace_id = workspace_id_of(&workspace_arn);

    for row in ROWS {
        let case = row.case;
        let (status, answered, held) = tags_of(&router, row, &workspace_id).await;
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
