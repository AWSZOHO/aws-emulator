// SPDX-License-Identifier: CC0-1.0

//! What an operation-log entry's `status` and `isTerminal` report, driven over
//! the wire through the same front door a client uses.
//!
//! The rule under test: `Operation$status` (the modelled `OperationStatus` enum)
//! and `Operation$isTerminal` ("a Boolean value indicating whether the operation
//! is terminal") describe the WORK the call handed off, never the handler that
//! wrote the entry. A call whose whole effect is recorded in the service's state
//! by the time the response is written answers a terminal `Succeeded` entry —
//! including when the resource it changed carries its own modelled status member
//! for the rest of the change, which is then where the progress is read. A call
//! that leaves work this entry is the only report of answers a non-terminal
//! `Started` entry, and the clock owes it its terminal status.
//!
//! The rows span what the rule generalises over: the kind of work (a restart
//! inside the resource, an attribute switch, a configuration modification, a
//! teardown), the kind of resource (instance, load balancer, CDN distribution,
//! managed relational database), the state the resource is in (running and
//! stopped), and both sides of the rule.
//!
//! The HTTP harness and the instance settle poll are the ones
//! `instance_lifecycle.rs` already publishes to this test target.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::instance_lifecycle::{is_uuid_shaped, wait_for_state, Emulator};

/// The one Region Lightsail serves the distribution APIs from ("Distribution-
/// related APIs are available only in the N. Virginia (us-east-1) Amazon Web
/// Services Region", the `SetIpAddressType$resourceType` documentation).
const DISTRIBUTION_REGION: &str = "us-east-1";

/// How long to wait for a clock-owed settle before giving up. Generous: the
/// settle arrives on the clock, and a loaded host may read it late.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(10);

/// One call under the rule: how it is set up and made.
#[derive(Debug, Clone, Copy)]
enum Call {
    /// A restart that happens inside the instance: the call rewrites no member of
    /// the record, and the instance's own `state` is where the restart is read.
    RebootARunningInstance,
    /// An attribute switch recorded in full as the call answers.
    SetAnInstancesAddressType,
    /// The same switch on a resource whose addresses are not members of its
    /// record at all.
    SetALoadBalancersAddressType,
    /// The same switch on a resource that redeploys: what it still owes is
    /// reported by the modelled `LightsailDistribution$status`.
    SetADistributionsAddressType,
    /// A configuration modification recorded in full, whose rest is reported by
    /// the modelled `InstanceMetadataOptions$state` (`pending` -> `applied`).
    UpdateMetadataOptionsOnARunningInstance,
    /// The same modification on an instance that processes no metadata traffic,
    /// so there is nothing left for that member to report either.
    UpdateMetadataOptionsOnAStoppedInstance,
    /// A teardown: the record leaves the control plane, so no resource member is
    /// left to report how far it has got.
    DeleteARelationalDatabase,
}

impl Call {
    /// The `operationType` the entry this call appends carries.
    fn operation_type(self) -> &'static str {
        match self {
            Call::RebootARunningInstance => "RebootInstance",
            Call::SetAnInstancesAddressType
            | Call::SetALoadBalancersAddressType
            | Call::SetADistributionsAddressType => "SetIpAddressType",
            Call::UpdateMetadataOptionsOnARunningInstance
            | Call::UpdateMetadataOptionsOnAStoppedInstance => "UpdateInstanceMetadataOptions",
            Call::DeleteARelationalDatabase => "DeleteRelationalDatabase",
        }
    }
}

/// One row of the table: a call and the terminality its entry must carry.
#[derive(Debug)]
struct Row {
    case: &'static str,
    call: Call,
    /// `true` for a call whose whole effect is in the service's state as it
    /// answers, `false` for one whose entry is the only report of the work that
    /// is still going on.
    terminal: bool,
}

/// Both sides of the rule, over four kinds of work and four kinds of resource.
const ROWS: &[Row] = &[
    Row {
        case: "a reboot, whose restart happens inside the instance",
        call: Call::RebootARunningInstance,
        terminal: true,
    },
    Row {
        case: "an instance's address type, recorded with its addresses",
        call: Call::SetAnInstancesAddressType,
        terminal: true,
    },
    Row {
        case: "a load balancer's address type",
        call: Call::SetALoadBalancersAddressType,
        terminal: true,
    },
    Row {
        case: "a distribution's address type, which its own status redeploys",
        call: Call::SetADistributionsAddressType,
        terminal: true,
    },
    Row {
        case: "metadata options on a running instance, pending in their own member",
        call: Call::UpdateMetadataOptionsOnARunningInstance,
        terminal: true,
    },
    Row {
        case: "metadata options on a stopped instance, with nothing to put in place",
        call: Call::UpdateMetadataOptionsOnAStoppedInstance,
        terminal: true,
    },
    Row {
        case: "a database teardown, whose record leaves the control plane",
        call: Call::DeleteARelationalDatabase,
        terminal: false,
    },
];

// ---------------------------------------------------------------------------
// Driving the service
// ---------------------------------------------------------------------------

/// Create the instance `name` and wait until the clock has it running.
async fn running_instance(emulator: &Emulator, name: &str) {
    emulator
        .ok(
            "CreateInstances",
            json!({
                "instanceNames": [name],
                "availabilityZone": "us-east-1a",
                "blueprintId": "amazon_linux_2023",
                "bundleId": "micro_3_0",
            }),
        )
        .await;
    wait_for_state(emulator, name, "running").await;
}

/// Make `row`'s call, answering every operation-log entry it reported.
///
/// A call that answers `operation` (one record) and one that answers
/// `operations` (a list) are both reduced to a list here, so the table asserts
/// the same rule over both shapes.
async fn make_call(emulator: &Emulator, call: Call) -> Vec<Value> {
    let answered = match call {
        Call::RebootARunningInstance => {
            let name = "restarted";
            running_instance(emulator, name).await;
            emulator
                .ok("RebootInstance", json!({"instanceName": name}))
                .await
        }
        Call::SetAnInstancesAddressType => {
            let name = "retyped";
            running_instance(emulator, name).await;
            emulator
                .ok(
                    "SetIpAddressType",
                    json!({
                        "resourceType": "Instance",
                        "resourceName": name,
                        "ipAddressType": "ipv4",
                    }),
                )
                .await
        }
        Call::SetALoadBalancersAddressType => {
            let name = "retyped-lb";
            emulator
                .ok(
                    "CreateLoadBalancer",
                    json!({"loadBalancerName": name, "instancePort": 80}),
                )
                .await;
            emulator
                .ok(
                    "SetIpAddressType",
                    json!({
                        "resourceType": "LoadBalancer",
                        "resourceName": name,
                        "ipAddressType": "ipv4",
                    }),
                )
                .await
        }
        Call::SetADistributionsAddressType => {
            let origin = "cdn-origin";
            running_instance(emulator, origin).await;
            let name = "retyped-cdn";
            emulator
                .ok_at(
                    None,
                    Some(DISTRIBUTION_REGION),
                    "CreateDistribution",
                    json!({
                        "distributionName": name,
                        "bundleId": "small_1_0",
                        "origin": {"name": origin, "regionName": DISTRIBUTION_REGION,
                                   "protocolPolicy": "http-only"},
                        "defaultCacheBehavior": {"behavior": "cache"},
                        "ipAddressType": "ipv4",
                    }),
                )
                .await;
            emulator
                .ok_at(
                    None,
                    Some(DISTRIBUTION_REGION),
                    "SetIpAddressType",
                    json!({
                        "resourceType": "Distribution",
                        "resourceName": name,
                        "ipAddressType": "dualstack",
                    }),
                )
                .await
        }
        Call::UpdateMetadataOptionsOnARunningInstance => {
            let name = "metadata-running";
            running_instance(emulator, name).await;
            emulator
                .ok(
                    "UpdateInstanceMetadataOptions",
                    json!({"instanceName": name, "httpTokens": "required"}),
                )
                .await
        }
        Call::UpdateMetadataOptionsOnAStoppedInstance => {
            let name = "metadata-stopped";
            running_instance(emulator, name).await;
            emulator
                .ok("StopInstance", json!({"instanceName": name}))
                .await;
            wait_for_state(emulator, name, "stopped").await;
            emulator
                .ok(
                    "UpdateInstanceMetadataOptions",
                    json!({"instanceName": name, "httpTokens": "required"}),
                )
                .await
        }
        Call::DeleteARelationalDatabase => {
            let name = "torn-down-db";
            emulator
                .ok(
                    "CreateRelationalDatabase",
                    json!({
                        "relationalDatabaseName": name,
                        "relationalDatabaseBlueprintId": "mysql_8_4",
                        "relationalDatabaseBundleId": "micro_1_0",
                        "availabilityZone": "us-east-1a",
                        "masterDatabaseName": "appdata",
                        "masterUsername": "dbmaster",
                        "masterUserPassword": "Pw9#x!ZqPw9#x!Zq",
                    }),
                )
                .await;
            wait_for_database_state(emulator, name, "available").await;
            emulator
                .ok(
                    "DeleteRelationalDatabase",
                    json!({"relationalDatabaseName": name, "skipFinalSnapshot": true}),
                )
                .await
        }
    };
    if let Some(entries) = answered["operations"].as_array() {
        return entries.clone();
    }
    let operation = answered["operation"].clone();
    assert!(
        operation.is_object(),
        "a call answers either an operations list or one operation, got {answered:?}"
    );
    vec![operation]
}

/// The stored database `name`, once the clock has settled it into `state`.
///
/// The transition is owed by the clock, not by the poll: it arrives without
/// anyone asking more than once.
async fn wait_for_database_state(emulator: &Emulator, name: &str, state: &str) {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        let read = emulator
            .ok(
                "GetRelationalDatabase",
                json!({"relationalDatabaseName": name}),
            )
            .await["relationalDatabase"]
            .clone();
        if read["state"].as_str() == Some(state) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case waiting for the database {name} to reach {state}: the clock never settled \
             it, last read {read:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// The entry `id` names, as `GetOperation` reports it.
async fn operation(emulator: &Emulator, id: &str) -> Value {
    emulator
        .ok("GetOperation", json!({"operationId": id}))
        .await["operation"]
        .clone()
}

/// The entry `id` names, once the clock has settled it into its terminal status.
async fn wait_until_terminal(emulator: &Emulator, case: &str, id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    loop {
        let read = operation(emulator, id).await;
        if read["isTerminal"].as_bool() == Some(true) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the clock never settled the entry {id}, last read {read:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// The one entry of `entries` this call's own `operationType` names.
fn own_entry(case: &str, entries: &[Value], operation_type: &str) -> Value {
    let matching: Vec<&Value> = entries
        .iter()
        .filter(|entry| entry["operationType"].as_str() == Some(operation_type))
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "case {case}: expected exactly one {operation_type} entry, got {entries:?}"
    );
    matching[0].clone()
}

// ---------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------

/// RULE: the entry a call appends carries `Succeeded`/`isTerminal` true when the
/// call's whole effect is in the service's state as the response is written, and
/// `Started`/`isTerminal` false when the entry is the only report of work that
/// goes on after it — and the two members always agree with each other.
#[tokio::test]
async fn an_entrys_status_reports_the_work_the_call_handed_off() {
    for row in ROWS {
        let emulator = Emulator::new();
        let entries = make_call(&emulator, row.call).await;
        let entry = own_entry(row.case, &entries, row.call.operation_type());

        let want_status = if row.terminal { "Succeeded" } else { "Started" };
        assert_eq!(
            (entry["status"].as_str(), entry["isTerminal"].as_bool()),
            (Some(want_status), Some(row.terminal)),
            "case {}: expected a {want_status} entry with isTerminal {}, got {entry:?}",
            row.case,
            row.terminal
        );
        let id = entry["id"].as_str().unwrap_or_default().to_string();
        assert!(
            is_uuid_shaped(&id),
            "case {}: expected a uuid-shaped entry id, got {id:?}",
            row.case
        );

        // The log holds that same entry, with the same status: the answer and the
        // log are one record, not two.
        let read_back = operation(&emulator, &id).await;
        assert_eq!(
            (
                read_back["status"].as_str(),
                read_back["isTerminal"].as_bool(),
                read_back["id"].as_str(),
            ),
            (Some(want_status), Some(row.terminal), Some(id.as_str())),
            "case {}: GetOperation must report the entry the call answered, got {read_back:?}",
            row.case
        );
    }
}

/// RULE: a non-terminal entry is one the clock owes its terminal `Succeeded`
/// status, so it reaches it without anyone asking more than once; a terminal one
/// has nothing left to settle and still reads `Succeeded` after the clock has
/// moved on.
#[tokio::test]
async fn the_clock_settles_the_entries_that_are_owed_a_status_and_no_others() {
    for row in ROWS {
        let emulator = Emulator::new();
        let entries = make_call(&emulator, row.call).await;
        let entry = own_entry(row.case, &entries, row.call.operation_type());
        let id = entry["id"].as_str().unwrap_or_default().to_string();

        // Drive the clock on without waiting for it: a fresh instance is polled
        // until the clock has given it `running`, by which point anything owed to
        // the entry above has fallen due too.
        running_instance(&emulator, "clock-witness").await;

        let settled = wait_until_terminal(&emulator, row.case, &id).await;
        assert_eq!(
            (
                settled["status"].as_str(),
                settled["isTerminal"].as_bool(),
                settled["id"].as_str(),
                settled["operationType"].as_str(),
            ),
            (
                Some("Succeeded"),
                Some(true),
                Some(id.as_str()),
                Some(row.call.operation_type()),
            ),
            "case {}: expected the same entry reporting its terminal status, got {settled:?}",
            row.case
        );
        // A settle moves the status and nothing else: the identity members of the
        // entry the call answered are untouched.
        for member in ["resourceName", "resourceType", "createdAt", "location"] {
            assert_eq!(
                settled[member], entry[member],
                "case {}: a settle must leave {member} alone, expected {:?}, got {:?}",
                row.case, entry[member], settled[member]
            );
        }
    }
}
