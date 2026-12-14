// SPDX-License-Identifier: CC0-1.0

//! RULE: every list this service edits as a SET — a monitor's `localResources` and
//! `remoteResources`, a performance monitor's `targets` and a scope's `targets` —
//! is merged by ONE rule, whatever the members that identify one of its entries:
//! the request's removals land first, every stored entry they do not name keeps its
//! stored position, and then the additions whose identity the result does not
//! already hold are appended in the order the request named them, each identity
//! once.
//!
//! The suite drives ONE table of merge cases through an operation of each list — a
//! scope's `targets`, identified by Region + target type + account, through
//! `UpdateScope`; a monitor's two resource lists and a performance monitor's
//! `targets`, identified by type + identifier, through `UpdateMonitor` and
//! `UpdatePerformanceMonitor`. Every record is read back through its own Get, so
//! what each case asserts is the list the store holds rather than the answer the
//! update happened to render.
//!
//! Every call goes over the service's own `restJson1` wire protocol through the one
//! harness this crate shares.

use serde_json::{json, Value};

use crate::harness::{client_token, targets, Emulator, ACCOUNT_ID, REGION};

/// One case of the merge table, as the entry INDICES each list maps to its own wire
/// entries: what the record holds, what the update removes, what it adds, and the
/// list the record must hold afterwards.
struct Row {
    case: &'static str,
    stored: &'static [u32],
    remove: &'static [u32],
    add: &'static [u32],
    merged: &'static [u32],
}

/// The table. The rows differ along what the rule generalises over: whether the
/// request removes, adds or does both; whether an entry it names is held or absent;
/// where in the stored list the removals sit; how many entries each list names; the
/// order the additions arrive in; and whether an addition is named twice.
const ROWS: &[Row] = &[
    Row {
        case: "a removal of a held entry leaves the others in their stored order",
        stored: &[1, 2, 3],
        remove: &[2],
        add: &[],
        merged: &[1, 3],
    },
    Row {
        case: "an addition lands after every survivor",
        stored: &[1, 2, 3],
        remove: &[],
        add: &[4],
        merged: &[1, 2, 3, 4],
    },
    Row {
        case: "the removals land before the additions",
        stored: &[1, 2, 3],
        remove: &[1, 3],
        add: &[4, 5],
        merged: &[2, 4, 5],
    },
    Row {
        case: "a removal of an entry the list never held changes nothing",
        stored: &[1, 2, 3],
        remove: &[9],
        add: &[],
        merged: &[1, 2, 3],
    },
    Row {
        case: "an addition named twice is held once",
        stored: &[1, 2, 3],
        remove: &[],
        add: &[4, 4],
        merged: &[1, 2, 3, 4],
    },
    Row {
        case: "the additions keep the order the request named them",
        stored: &[1, 2, 3],
        remove: &[2],
        add: &[5, 4],
        merged: &[1, 3, 5, 4],
    },
    Row {
        case: "every stored entry removed lands on the additions alone",
        stored: &[1, 2, 3],
        remove: &[1, 2, 3],
        add: &[4, 5],
        merged: &[4, 5],
    },
    Row {
        case: "one stored entry, a removal that misses it and one addition",
        stored: &[1],
        remove: &[7],
        add: &[2],
        merged: &[1, 2],
    },
];

/// The `index`-th scope target of a case: the (account, Region) pair a target's
/// identity is, in the one Region `UpdateScope` accepts an addition from. The
/// account ids match `AccountId`'s own pattern `^[0-9]{12}$`.
fn scope_target(index: u32) -> Value {
    let account = format!("{:012}", 100_000_000_000u64 + u64::from(index));
    targets(&[(account.as_str(), REGION)])[0].clone()
}

/// The `index`-th resource-list entry of a case, identified by the two members a
/// monitor resource's identity is (`type` + `identifier`).
///
/// One function for all three resource lists: `AWS::EC2::VPC` is a declared value
/// of `MonitorLocalResourceType`, of `MonitorRemoteResourceType` and of
/// `PerformanceMonitorTargetType`, and the ARN identifier satisfies the 20..128
/// `@length` and the `^arn:.*$` pattern a performance monitor's target carries
/// (`smithy_query(query="shape",shape="MonitorLocalResourceType,MonitorRemoteResourceType,PerformanceMonitorTarget")`).
fn vpc_entry(index: u32) -> Value {
    json!({
        "type": "AWS::EC2::VPC",
        "identifier": format!("arn:aws:ec2:{REGION}:{ACCOUNT_ID}:vpc/vpc-{index:08x}"),
    })
}

/// The wire list the entry indices `indices` name, each built by `entry`.
fn list(indices: &[u32], entry: fn(u32) -> Value) -> Value {
    Value::Array(indices.iter().copied().map(entry).collect())
}

/// An update body naming each member of `members` the case names entries for.
///
/// A member whose list is empty is left OUT rather than sent as `[]`: the list
/// shapes these members target carry a `@length` minimum, so an empty list is not
/// something a caller can send.
fn update_body(members: &[(&str, &[u32])], entry: fn(u32) -> Value) -> Value {
    let mut body = serde_json::Map::new();
    for (member, indices) in members {
        if !indices.is_empty() {
            body.insert((*member).to_string(), list(indices, entry));
        }
    }
    Value::Object(body)
}

#[tokio::test]
async fn update_scope_merges_the_targets_by_the_shared_rule() {
    for (index, row) in ROWS.iter().enumerate() {
        // One store per row: a scope is a per-account/Region singleton, so each
        // row's create claims the slot of its own emulator.
        let emulator = Emulator::new();
        let created = emulator
            .create_scope(json!({
                "targets": list(row.stored, scope_target),
                "clientToken": client_token(1_000 + index as u32),
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected the create to answer 200, got {} with body {}",
            row.case, created.status, created.body
        );
        let scope_id = created.text("scopeId");

        let updated = emulator
            .update_scope(
                &scope_id,
                update_body(
                    &[
                        ("resourcesToDelete", row.remove),
                        ("resourcesToAdd", row.add),
                    ],
                    scope_target,
                ),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected the update to answer 200, got {} with body {}",
            row.case, updated.status, updated.body
        );

        let read = emulator.get_scope(&scope_id).await;
        assert_eq!(
            read.member("targets"),
            &list(row.merged, scope_target),
            "case {:?}: expected the merged targets, got {:?}",
            row.case,
            read.member("targets")
        );
    }
}

#[tokio::test]
async fn update_monitor_merges_both_resource_lists_by_the_shared_rule() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("merge-case-{index}");
        let created = emulator
            .create_monitor(json!({
                "monitorName": name,
                "scopeArn": scope_arn,
                "localResources": list(row.stored, vpc_entry),
                "remoteResources": list(row.stored, vpc_entry),
                "clientToken": client_token(2_000 + index as u32),
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected the create to answer 200, got {} with body {}",
            row.case, created.status, created.body
        );

        let updated = emulator
            .update_monitor(
                &name,
                update_body(
                    &[
                        ("localResourcesToRemove", row.remove),
                        ("localResourcesToAdd", row.add),
                        ("remoteResourcesToRemove", row.remove),
                        ("remoteResourcesToAdd", row.add),
                    ],
                    vpc_entry,
                ),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected the update to answer 200, got {} with body {}",
            row.case, updated.status, updated.body
        );

        let read = emulator.get_monitor(&name).await;
        for member in ["localResources", "remoteResources"] {
            assert_eq!(
                read.member(member),
                &list(row.merged, vpc_entry),
                "case {:?}: expected {member} to hold the merged list, got {:?}",
                row.case,
                read.member(member)
            );
        }
    }
}

#[tokio::test]
async fn update_performance_monitor_merges_its_targets_by_the_shared_rule() {
    let emulator = Emulator::new();

    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("merge-case-{index}");
        let created = emulator
            .create_performance_monitor(json!({
                "monitorName": name,
                "targets": list(row.stored, vpc_entry),
                "clientToken": client_token(3_000 + index as u32),
            }))
            .await;
        // `CreatePerformanceMonitor`'s own success status, from its `@http` trait.
        assert_eq!(
            created.status, 201,
            "case {:?}: expected the create to answer 201, got {} with body {}",
            row.case, created.status, created.body
        );

        let updated = emulator
            .update_performance_monitor(
                &name,
                update_body(
                    &[("targetsToRemove", row.remove), ("targetsToAdd", row.add)],
                    vpc_entry,
                ),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected the update to answer 200, got {} with body {}",
            row.case, updated.status, updated.body
        );

        let read = emulator.get_performance_monitor(&name).await;
        assert_eq!(
            read.member("targets"),
            &list(row.merged, vpc_entry),
            "case {:?}: expected the merged targets, got {:?}",
            row.case,
            read.member("targets")
        );
    }
}
