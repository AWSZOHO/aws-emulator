// SPDX-License-Identifier: CC0-1.0

//! What an `UpdateStack` does to the `AWS::EC2::SecurityGroup` a stack already created, when
//! the revision restates one of that group's rule or tag properties.
//!
//! RULE: **a property AWS's CloudFormation resource reference publishes as updatable for a
//! resource type — "Update requires: No interruption" — is applied BY CloudFormation to the
//! resource that already exists, through the calls the owning service publishes for it. The
//! resource keeps the physical id that service minted, so every `Ref` and `Fn::GetAtt` to it
//! holds its value; what the revision did not restate is left as it is; and the stack settles
//! `UPDATE_COMPLETE` with an `UPDATE_IN_PROGRESS` -> `UPDATE_COMPLETE` pair for that logical id
//! and no `UPDATE_FAILED`. Only a CREATE-ONLY property — one the reference marks "Update
//! requires: Replacement" — asks for a different resource, which the deployment replaces.
//! There is no third answer: a change to an updatable property is never refused.**
//!
//! For `AWS::EC2::SecurityGroup` the updatable properties are its two inline rule lists and its
//! tags, each of which reaches Amazon EC2 as that service's own authorize, revoke,
//! rule-description and tagging calls, while `GroupDescription`, `GroupName` and `VpcId` are
//! create-only. The suite therefore drives both halves of the rule over the assembled emulator
//! the way a client drives it (CloudFormation makes the calls, Amazon EC2 serves them), and
//! judges every outcome by what Amazon EC2 itself reports: `DescribeSecurityGroupRules`, which
//! reports each rule with the `sgr-…` id EC2 minted for it, and `DescribeSecurityGroups`.
//!
//! The rows of the first test differ along what the rule generalises over — a declared value
//! (a rule's port, its source range's prefix length), the COUNT of rules declared (one rule
//! added beside another, then one withdrawn), the FORM of a rule (a single port against a port
//! range), the protocol a rule names, and a rule's description on its own — and every row
//! carries the rule's invariants: the group keeps its `sg-…` id and its description, the
//! outbound rule Amazon EC2 gave the group is untouched, and a permission the revision still
//! states keeps the rule id EC2 minted for it rather than being revoked and authorized again.
//!
//! The second test covers the two updatable properties the first one holds fixed: the outbound
//! rule list, which a revision may state where the declaration in force stated none, and the
//! tag set. The third is the rule's other half: restating the create-only `GroupDescription`
//! replaces the group, and under `UpdateReplacePolicy: Retain` the group it replaced is kept.
//!
//! The router, the two query wires and the settled-stack read come from
//! `cloudformation_ec2_volume_snapshot_deletion_policy.rs`, so this suite and that one cannot
//! disagree about what they call or about when a stack has settled.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The CloudFormation + Amazon EC2 router, the two query wires and the settled-stack read this
// crate writes ONCE, rather than a second copy of each here.
use super::cloudformation_ec2_volume_snapshot_deletion_policy::{
    build_router, cloudformation, ec2, settled_status,
};
// The awsQuery form encoder and the XML element readers this crate writes ONCE
// (`tests/all/query_wire.rs`): "Nothing new should write another one — call this module."
use super::query_wire::{
    block_of, element, items_of, members_of, opt_element, outputs_of, physical_ids_of,
};

/// The logical ids the templates below declare, and the output the group's id is published
/// under.
const VPC_LOGICAL: &str = "Vpc";
const GROUP_LOGICAL: &str = "SecurityGroup";
const GROUP_ID_OUTPUT: &str = "GroupId";

/// The address range of the VPC every group here is created in: a private range, so the
/// template asks for nothing routable.
const VPC_CIDR: &str = "10.0.0.0/16";

/// The description the group is created with, which is create-only: every in-place row must
/// leave it exactly as it is.
const GROUP_DESCRIPTION: &str = "service traffic";

/// The stack statuses the three tests assert on.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The resource statuses an update records against a logical id, and the one no update of an
/// updatable property may record.
const UPDATE_IN_PROGRESS_STATUS: &str = "UPDATE_IN_PROGRESS";
const UPDATE_COMPLETE_STATUS: &str = "UPDATE_COMPLETE";
const UPDATE_FAILED_STATUS: &str = "UPDATE_FAILED";

/// The statuses a deployment records for the resource it REPLACED: the delete a retaining
/// policy skipped, and the one it would have recorded had it deleted the resource.
const DELETE_SKIPPED_STATUS: &str = "DELETE_SKIPPED";
const DELETE_COMPLETE_STATUS: &str = "DELETE_COMPLETE";

/// The port-range sentinel a rule on a protocol that admits no port range carries at both
/// ends, and the protocol such a rule names: "use `-1` to specify all protocols", and
/// `FromPort`/`ToPort` are "the ICMP type or -1 (all ICMP types)"
/// (`smithy_query(query="shape",shape="SecurityGroupRule")`).
const ALL_PROTOCOLS: &str = "-1";
const ALL_PORTS: &str = "-1";

/// Where the outbound rule a new group carries sends traffic: "a security group has an
/// outbound rule that allows all outbound traffic" (Amazon VPC User Guide, "Security group
/// rules").
const ALL_IPV4: &str = "0.0.0.0/0";

/// The PERMISSION one security group rule is: the protocol, the port range and the one source
/// the rule names, each as `DescribeSecurityGroupRules` reports it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Permission {
    protocol: String,
    from_port: String,
    to_port: String,
    cidr: String,
}

/// One rule as a declaration states it: the permission, and the description the entry carries
/// (the empty string for an entry that carries none).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct DeclaredRule {
    permission: Permission,
    description: String,
}

/// One rule as Amazon EC2 holds it: what the declaration states, plus the `sgr-…` id that
/// service minted for the rule.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct HeldRule {
    id: String,
    declared: DeclaredRule,
}

/// A rule on a protocol with a port range, over one IPv4 source — written as
/// `DescribeSecurityGroupRules` reports it, so a row's expectation is in the units the answer
/// carries.
fn rule(
    protocol: &str,
    from_port: i32,
    to_port: i32,
    cidr: &str,
    description: &str,
) -> DeclaredRule {
    DeclaredRule {
        permission: Permission {
            protocol: protocol.to_string(),
            from_port: from_port.to_string(),
            to_port: to_port.to_string(),
            cidr: cidr.to_string(),
        },
        description: description.to_string(),
    }
}

/// The outbound rule Amazon EC2 gives a group it creates: all protocols, every port, every
/// IPv4 address, and no description.
fn allow_all_outbound() -> DeclaredRule {
    DeclaredRule {
        permission: Permission {
            protocol: ALL_PROTOCOLS.to_string(),
            from_port: ALL_PORTS.to_string(),
            to_port: ALL_PORTS.to_string(),
            cidr: ALL_IPV4.to_string(),
        },
        description: String::new(),
    }
}

/// One inline rule of a group, as a template entry: the members an `Ingress`/`Egress` entry
/// states for a rule on one IPv4 range (source: the type's `Ingress` and `Egress` property
/// types in AWS's resource and property reference).
fn entry(
    protocol: &str,
    from_port: i32,
    to_port: i32,
    cidr: &str,
    description: Option<&str>,
) -> Value {
    let mut declared = json!({
        "IpProtocol": protocol,
        "FromPort": from_port,
        "ToPort": to_port,
        "CidrIp": cidr,
    });
    if let Some(description) = description {
        declared["Description"] = json!(description);
    }
    declared
}

/// One revision of the group's declaration: the `SecurityGroupIngress` the template now
/// states, and the inbound rules Amazon EC2 must hold for the group once it is applied.
struct Revision {
    case: &'static str,
    ingress: Value,
    inbound: Vec<DeclaredRule>,
}

/// The documentation-only source ranges the rows grant to, one per row that moves a source.
const FIRST_SOURCE: &str = "203.0.113.0/24";
const NARROWED_SOURCE: &str = "192.0.2.128/25";
const SECOND_SOURCE: &str = "198.51.100.0/24";

/// The class the rule covers, as the revisions of ONE group's inbound rules: the first row is
/// the create, and each row after it is an `UpdateStack` whose only change is the one its case
/// names. The rows differ along what the rule generalises over — a declared value, the number
/// of rules declared, the form a rule takes, the protocol it names, and a description on its
/// own — so a deployment that applied only the recorded kind of change fails a later row.
fn inbound_revisions() -> Vec<Revision> {
    vec![
        Revision {
            case: "the create: one rule on a single TCP port",
            ingress: json!([entry("tcp", 1024, 1024, FIRST_SOURCE, None)]),
            inbound: vec![rule("tcp", 1024, 1024, FIRST_SOURCE, "")],
        },
        Revision {
            case: "the rule's port moves",
            ingress: json!([entry("tcp", 2048, 2048, FIRST_SOURCE, None)]),
            inbound: vec![rule("tcp", 2048, 2048, FIRST_SOURCE, "")],
        },
        Revision {
            case: "the rule's source range narrows",
            ingress: json!([entry("tcp", 2048, 2048, NARROWED_SOURCE, None)]),
            inbound: vec![rule("tcp", 2048, 2048, NARROWED_SOURCE, "")],
        },
        Revision {
            case: "a second rule, over a port RANGE, is added beside the first",
            ingress: json!([
                entry("tcp", 2048, 2048, NARROWED_SOURCE, None),
                entry("tcp", 3000, 3010, SECOND_SOURCE, None),
            ]),
            inbound: vec![
                rule("tcp", 2048, 2048, NARROWED_SOURCE, ""),
                rule("tcp", 3000, 3010, SECOND_SOURCE, ""),
            ],
        },
        Revision {
            case: "the first rule is withdrawn, leaving the range rule",
            ingress: json!([entry("tcp", 3000, 3010, SECOND_SOURCE, None)]),
            inbound: vec![rule("tcp", 3000, 3010, SECOND_SOURCE, "")],
        },
        Revision {
            case: "the rule's protocol changes to UDP",
            ingress: json!([entry("udp", 3000, 3010, SECOND_SOURCE, None)]),
            inbound: vec![rule("udp", 3000, 3010, SECOND_SOURCE, "")],
        },
        Revision {
            case: "a description is added to the rule, which changes nothing else about it",
            ingress: json!([entry(
                "udp",
                3000,
                3010,
                SECOND_SOURCE,
                Some("operations subnet")
            )]),
            inbound: vec![rule("udp", 3000, 3010, SECOND_SOURCE, "operations subnet")],
        },
    ]
}

/// The template the suite deploys: the VPC the group is created in, and the group itself with
/// the rule properties and tags a revision states. The group publishes the `GroupId` return
/// value its type documents, which is what a client reads its identity by, and carries
/// `UpdateReplacePolicy: Retain`, so a replacement is observable as the group it kept.
fn template(
    description: &str,
    ingress: &Value,
    egress: Option<&Value>,
    tags: &[(&str, &str)],
) -> String {
    let mut properties = json!({
        "GroupDescription": description,
        "VpcId": { "Ref": VPC_LOGICAL },
        "SecurityGroupIngress": ingress.clone(),
    });
    if let Some(egress) = egress {
        properties["SecurityGroupEgress"] = egress.clone();
    }
    if !tags.is_empty() {
        properties["Tags"] = Value::Array(
            tags.iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect(),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            VPC_LOGICAL: {
                "Type": "AWS::EC2::VPC",
                "Properties": { "CidrBlock": VPC_CIDR },
            },
            GROUP_LOGICAL: {
                "Type": "AWS::EC2::SecurityGroup",
                "UpdateReplacePolicy": "Retain",
                "Properties": properties,
            },
        },
        "Outputs": {
            GROUP_ID_OUTPUT: { "Value": { "Fn::GetAtt": [GROUP_LOGICAL, "GroupId"] } },
        },
    })
    .to_string()
}

/// Deploy `template` as a new stack and assert it settles `CREATE_COMPLETE`, answering the
/// stack's own id.
async fn created_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    body: &str,
) -> String {
    let (status, answered) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", body)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateStack to answer 200, got HTTP {status} with body \
         {answered}"
    );
    let stack_id = element(&answered, "StackId");
    let settled = settled_status(router, case, &stack_id).await;
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {case:?}: expected the create to settle {CREATE_COMPLETE}, got {settled:?}; the \
         stack's events: {:?}",
        resource_events(router, &stack_id).await
    );
    stack_id
}

/// Apply `body` to the stack and assert the update settles `UPDATE_COMPLETE` with no resource
/// of it reporting `UPDATE_FAILED`, answering the stack's whole event trail.
async fn updated_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack_id: &str,
    body: &str,
) -> Vec<(String, String, String)> {
    let (status, answered) = cloudformation(
        router,
        "UpdateStack",
        &[("StackName", stack_id), ("TemplateBody", body)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected UpdateStack to answer 200, got HTTP {status} with body \
         {answered}"
    );
    let settled = settled_status(router, case, stack_id).await;
    let events = resource_events(router, stack_id).await;
    let failed: Vec<&(String, String, String)> = events
        .iter()
        .filter(|(_, status, _)| status == UPDATE_FAILED_STATUS)
        .collect();
    assert!(
        failed.is_empty(),
        "case {case:?}: expected no resource of the stack to fail its update, got {failed:?}"
    );
    assert_eq!(
        settled, UPDATE_COMPLETE,
        "case {case:?}: expected the update to settle {UPDATE_COMPLETE}, got {settled:?}; the \
         stack's events: {events:?}"
    );
    events
}

/// How many events `events` carries for the group under `status`.
fn group_events(events: &[(String, String, String)], status: &str) -> usize {
    events
        .iter()
        .filter(|(logical, recorded, _)| logical == GROUP_LOGICAL && recorded == status)
        .count()
}

/// Assert the group's event trail carries the `UPDATE_IN_PROGRESS` -> `UPDATE_COMPLETE` pair of
/// an IN-PLACE update, once per update applied to it so far: an update that reported the
/// resource as changed twice, or not at all, fails here.
fn in_place_pairs(case: &str, events: &[(String, String, String)], completed: usize) {
    for status in [UPDATE_IN_PROGRESS_STATUS, UPDATE_COMPLETE_STATUS] {
        let recorded = group_events(events, status);
        assert_eq!(
            recorded, completed,
            "case {case:?}: expected {completed} {status} event(s) for {GROUP_LOGICAL} after \
             {completed} in-place update(s), got {recorded} in {events:?}"
        );
    }
}

/// Every `(logical id, resource status, reason)` the stack's event trail carries.
async fn resource_events(
    router: &MultiServiceRouter,
    stack_id: &str,
) -> Vec<(String, String, String)> {
    let (status, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_id)]).await;
    assert_eq!(
        status, 200,
        "expected DescribeStackEvents to succeed, got HTTP {status} with body {body}"
    );
    members_of(&body)
        .into_iter()
        .filter_map(|event| {
            Some((
                opt_element(event, "LogicalResourceId")?,
                opt_element(event, "ResourceStatus")?,
                opt_element(event, "ResourceStatusReason").unwrap_or_default(),
            ))
        })
        .collect()
}

/// The group id the stack publishes, read through BOTH records a client reads a resource's
/// identity by — the `Fn::GetAtt` output and `DescribeStackResources` — which must agree.
async fn published_group_id(router: &MultiServiceRouter, case: &str, stack_id: &str) -> String {
    let (status, described) =
        cloudformation(router, "DescribeStacks", &[("StackName", stack_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeStacks to succeed, got HTTP {status} with body \
         {described}"
    );
    let published = outputs_of(&described)
        .get(GROUP_ID_OUTPUT)
        .cloned()
        .unwrap_or_default();
    let (status, resources) =
        cloudformation(router, "DescribeStackResources", &[("StackName", stack_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeStackResources to succeed, got HTTP {status} with body \
         {resources}"
    );
    let physical = physical_ids_of(&resources)
        .get(GROUP_LOGICAL)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        published, physical,
        "case {case:?}: expected the published {GROUP_ID_OUTPUT} and the reported physical id of \
         {GROUP_LOGICAL} to be one value, got {published:?} and {physical:?}"
    );
    assert!(
        published.starts_with("sg-"),
        "case {case:?}: expected the stack to publish the group id Amazon EC2 minted, got \
         {published:?}"
    );
    published
}

/// The rules Amazon EC2 holds for one group, read through the operation that reports each rule
/// with its own id, split into the inbound and the outbound ones.
async fn held_rules(
    router: &MultiServiceRouter,
    case: &str,
    group_id: &str,
) -> (Vec<HeldRule>, Vec<HeldRule>) {
    let (status, body) = ec2(
        router,
        "DescribeSecurityGroupRules",
        &[
            ("Filter.1.Name", "group-id"),
            ("Filter.1.Value.1", group_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeSecurityGroupRules to succeed for {group_id}, got HTTP \
         {status} with body {body}"
    );
    let mut inbound: Vec<HeldRule> = Vec::new();
    let mut outbound: Vec<HeldRule> = Vec::new();
    for item in items_of(&body) {
        let Some(id) = opt_element(item, "securityGroupRuleId") else {
            continue;
        };
        let held = HeldRule {
            id,
            declared: DeclaredRule {
                permission: Permission {
                    protocol: opt_element(item, "ipProtocol").unwrap_or_default(),
                    from_port: opt_element(item, "fromPort").unwrap_or_default(),
                    to_port: opt_element(item, "toPort").unwrap_or_default(),
                    cidr: opt_element(item, "cidrIpv4").unwrap_or_default(),
                },
                description: opt_element(item, "description").unwrap_or_default(),
            },
        };
        if opt_element(item, "isEgress").as_deref() == Some("true") {
            outbound.push(held);
        } else {
            inbound.push(held);
        }
    }
    inbound.sort();
    outbound.sort();
    (inbound, outbound)
}

/// The rules of `held`, without the ids Amazon EC2 minted: what a row's expectation is written
/// as.
fn declared_of(held: &[HeldRule]) -> Vec<DeclaredRule> {
    held.iter().map(|rule| rule.declared.clone()).collect()
}

/// A permission still in force keeps the rule id Amazon EC2 minted for it: a rule the revision
/// still states is not revoked and authorized again, so neither its id nor its place among the
/// group's rules moves. Asserted against the rules held BEFORE the update.
fn ids_of_persisting_permissions(held: &[HeldRule]) -> BTreeMap<Permission, String> {
    held.iter()
        .map(|rule| (rule.declared.permission.clone(), rule.id.clone()))
        .collect()
}

/// The description and the tags Amazon EC2 reports for one group, with the HTTP status of the
/// read: `None` for a group that service does not hold.
async fn described_group(
    router: &MultiServiceRouter,
    group_id: &str,
) -> (u16, Option<(String, BTreeMap<String, String>)>) {
    let (status, body) = ec2(router, "DescribeSecurityGroups", &[("GroupId.1", group_id)]).await;
    if status != 200 {
        return (status, None);
    }
    let description = opt_element(&body, "groupDescription").unwrap_or_default();
    let tags: BTreeMap<String, String> = block_of(&body, "tagSet")
        .map(|set| {
            items_of(set)
                .into_iter()
                .filter_map(|tag| {
                    Some((
                        opt_element(tag, "key")?,
                        opt_element(tag, "value").unwrap_or_default(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    (status, Some((description, tags)))
}

#[tokio::test]
async fn an_updatable_rule_property_is_applied_to_the_group_that_exists() {
    let router = build_router();
    let revisions = inbound_revisions();
    let (create, updates) = revisions
        .split_first()
        .expect("the revisions begin with the create");

    let stack_id = created_stack(
        &router,
        create.case,
        "security-group-rule-revisions",
        &template(GROUP_DESCRIPTION, &create.ingress, None, &[]),
    )
    .await;
    let group_id = published_group_id(&router, create.case, &stack_id).await;

    let (mut inbound, outbound_at_create) = held_rules(&router, create.case, &group_id).await;
    assert_eq!(
        declared_of(&inbound),
        create.inbound,
        "case {:?}: expected Amazon EC2 to hold the declared inbound rules of {group_id}, got \
         {inbound:?}",
        create.case
    );
    assert_eq!(
        declared_of(&outbound_at_create),
        vec![allow_all_outbound()],
        "case {:?}: expected the group to carry the one outbound rule Amazon EC2 gives a new \
         group, got {outbound_at_create:?}",
        create.case
    );

    for (applied, revision) in updates.iter().enumerate() {
        let case = revision.case;
        let held_before = ids_of_persisting_permissions(&inbound);
        let events = updated_stack(
            &router,
            case,
            &stack_id,
            &template(GROUP_DESCRIPTION, &revision.ingress, None, &[]),
        )
        .await;
        in_place_pairs(case, &events, applied + 1);

        // The group kept its identity: an in-place update neither replaces the resource nor
        // moves the value every reference to it resolves to.
        let reported = published_group_id(&router, case, &stack_id).await;
        assert_eq!(
            reported, group_id,
            "case {case:?}: expected the group to keep the id it was created with, got \
             {reported:?}"
        );

        let (held_inbound, held_outbound) = held_rules(&router, case, &group_id).await;
        assert_eq!(
            declared_of(&held_inbound),
            revision.inbound,
            "case {case:?}: expected Amazon EC2 to hold exactly the rules the revision \
             declares, got {held_inbound:?}"
        );
        assert_eq!(
            held_outbound, outbound_at_create,
            "case {case:?}: expected the outbound rule Amazon EC2 gave the group to be \
             untouched by an inbound change, got {held_outbound:?}"
        );
        for rule in &held_inbound {
            if let Some(id) = held_before.get(&rule.declared.permission) {
                assert_eq!(
                    &rule.id, id,
                    "case {case:?}: expected the rule {:?} the revision still states to keep \
                     the id Amazon EC2 minted for it, got {:?}",
                    rule.declared.permission, rule.id
                );
            }
        }

        // `GroupDescription` is create-only, so an in-place update leaves it alone.
        let (status, described) = described_group(&router, &group_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon EC2 to still hold {group_id}, got HTTP {status}"
        );
        let (description, _) = described.unwrap_or_default();
        assert_eq!(
            description, GROUP_DESCRIPTION,
            "case {case:?}: expected the group to keep the description it was created with, got \
             {description:?}"
        );
        inbound = held_inbound;
    }
}

#[tokio::test]
async fn a_declared_outbound_rule_and_a_changed_tag_set_reach_the_group_that_exists() {
    let router = build_router();
    let ingress = json!([entry("tcp", 1024, 1024, FIRST_SOURCE, None)]);
    let first_tags = [("Owner", "platform"), ("Rotation", "weekly")];

    let stack_id = created_stack(
        &router,
        "the create",
        "security-group-outbound-and-tags",
        &template(GROUP_DESCRIPTION, &ingress, None, &first_tags),
    )
    .await;
    let group_id = published_group_id(&router, "the create", &stack_id).await;
    let (inbound_at_create, outbound_at_create) =
        held_rules(&router, "the create", &group_id).await;
    assert_eq!(
        declared_of(&outbound_at_create),
        vec![allow_all_outbound()],
        "the create: expected the group to carry the one outbound rule Amazon EC2 gives a new \
         group, got {outbound_at_create:?}"
    );

    // A revision that states OUTBOUND rules where the one in force stated none: the group
    // carries THOSE and no others, which is the same reading a create applies to a declaration
    // that states them from the start.
    let case = "an outbound rule is declared where none was";
    let egress = json!([entry("udp", 53, 53, SECOND_SOURCE, None)]);
    let events = updated_stack(
        &router,
        case,
        &stack_id,
        &template(GROUP_DESCRIPTION, &ingress, Some(&egress), &first_tags),
    )
    .await;
    in_place_pairs(case, &events, 1);
    let reported = published_group_id(&router, case, &stack_id).await;
    assert_eq!(
        reported, group_id,
        "case {case:?}: expected the group to keep the id it was created with, got {reported:?}"
    );
    let (inbound, outbound) = held_rules(&router, case, &group_id).await;
    assert_eq!(
        declared_of(&outbound),
        vec![rule("udp", 53, 53, SECOND_SOURCE, "")],
        "case {case:?}: expected the group's outbound rules to be exactly the declared one, got \
         {outbound:?}"
    );
    assert_eq!(
        inbound, inbound_at_create,
        "case {case:?}: expected the inbound rules the revision did not restate to be \
         untouched, got {inbound:?}"
    );

    // The tag set is the type's third updatable property, reconciled on the resource that
    // exists: this revision WITHDRAWS one key, re-values another and adds a third, so a
    // reconciliation that only ever adds, or only ever re-values, fails here.
    let case = "the tag set is restated";
    let next_tags = [("Owner", "network"), ("Tier", "edge")];
    let events = updated_stack(
        &router,
        case,
        &stack_id,
        &template(GROUP_DESCRIPTION, &ingress, Some(&egress), &next_tags),
    )
    .await;
    in_place_pairs(case, &events, 2);
    let reported = published_group_id(&router, case, &stack_id).await;
    assert_eq!(
        reported, group_id,
        "case {case:?}: expected the group to keep the id it was created with, got {reported:?}"
    );
    let (status, described) = described_group(&router, &group_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon EC2 to still hold {group_id}, got HTTP {status}"
    );
    let (description, tags) = described.unwrap_or_default();
    assert_eq!(
        description, GROUP_DESCRIPTION,
        "case {case:?}: expected the group to keep the description it was created with, got \
         {description:?}"
    );
    for (key, value) in next_tags {
        assert_eq!(
            tags.get(key).map(String::as_str),
            Some(value),
            "case {case:?}: expected the group to carry the declared tag {key}={value}, got \
             {tags:?}"
        );
    }
    // ...and NOTHING else of a caller's: a key the revision no longer states is removed rather
    // than left on the resource. The tags CloudFormation records on a resource it provisions
    // are its own ("the `aws:` prefix is reserved for AWS use"), so they are not a caller's
    // tags and are not part of the declared set.
    let callers_keys: Vec<&String> = tags
        .keys()
        .filter(|key| !key.to_ascii_lowercase().starts_with("aws:"))
        .collect();
    assert_eq!(
        callers_keys.len(),
        next_tags.len(),
        "case {case:?}: expected the group to carry exactly the declared tags, got {tags:?}"
    );
    let (inbound_now, outbound_now) = held_rules(&router, case, &group_id).await;
    assert_eq!(
        (&inbound_now, &outbound_now),
        (&inbound, &outbound),
        "case {case:?}: expected a tag change to leave every rule of the group as it is, got \
         {inbound_now:?} and {outbound_now:?}"
    );
}

#[tokio::test]
async fn a_create_only_property_replaces_the_group_and_retains_the_one_it_replaced() {
    let router = build_router();
    let ingress = json!([entry("tcp", 1024, 1024, FIRST_SOURCE, None)]);
    let case = "the group's create-only description is restated";
    let replaced_description = "service traffic, second revision";

    let stack_id = created_stack(
        &router,
        "the create",
        "security-group-create-only-change",
        &template(GROUP_DESCRIPTION, &ingress, None, &[]),
    )
    .await;
    let first_group = published_group_id(&router, "the create", &stack_id).await;

    let events = updated_stack(
        &router,
        case,
        &stack_id,
        &template(replaced_description, &ingress, None, &[]),
    )
    .await;
    // A REPLACEMENT is still one update of the logical resource, which the trail reports
    // finished once; the resource it replaced is not deleted under `Retain`, which the trail
    // reports as the delete it skipped rather than as one it carried out.
    assert_eq!(
        group_events(&events, UPDATE_COMPLETE_STATUS),
        1,
        "case {case:?}: expected one {UPDATE_COMPLETE_STATUS} event for {GROUP_LOGICAL}, got \
         {events:?}"
    );
    assert_eq!(
        group_events(&events, DELETE_SKIPPED_STATUS),
        1,
        "case {case:?}: expected the replaced group to be reported as a delete the policy \
         skipped, got {events:?}"
    );
    assert_eq!(
        group_events(&events, DELETE_COMPLETE_STATUS),
        0,
        "case {case:?}: expected no delete of {GROUP_LOGICAL} to be reported as carried out, \
         got {events:?}"
    );

    // A create-only property asks for a DIFFERENT resource, so the logical resource now
    // reports the group the deployment made for it.
    let second_group = published_group_id(&router, case, &stack_id).await;
    assert_ne!(
        second_group, first_group,
        "case {case:?}: expected restating a create-only property to replace the group, the \
         stack still reports {first_group}"
    );
    let (status, described) = described_group(&router, &second_group).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon EC2 to hold the group the replacement created, got HTTP \
         {status}"
    );
    let (description, _) = described.unwrap_or_default();
    assert_eq!(
        description, replaced_description,
        "case {case:?}: expected the new group to carry the restated description, got \
         {description:?}"
    );
    let (inbound, outbound) = held_rules(&router, case, &second_group).await;
    assert_eq!(
        declared_of(&inbound),
        vec![rule("tcp", 1024, 1024, FIRST_SOURCE, "")],
        "case {case:?}: expected the new group to carry the declared inbound rule, got \
         {inbound:?}"
    );
    assert_eq!(
        declared_of(&outbound),
        vec![allow_all_outbound()],
        "case {case:?}: expected the new group to carry the outbound rule Amazon EC2 gives a \
         new group, got {outbound:?}"
    );

    // `UpdateReplacePolicy: Retain` keeps the resource the replacement took out of the stack.
    let (status, retained) = described_group(&router, &first_group).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the replaced group {first_group} to be retained, got HTTP \
         {status}"
    );
    let (retained_description, _) = retained.unwrap_or_default();
    assert_eq!(
        retained_description, GROUP_DESCRIPTION,
        "case {case:?}: expected the retained group to keep the description it was created \
         with, got {retained_description:?}"
    );
}
