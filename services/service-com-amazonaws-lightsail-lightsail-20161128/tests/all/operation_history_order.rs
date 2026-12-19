// SPDX-License-Identifier: CC0-1.0

//! The ORDER and the membership of the two operation-history readers,
//! `GetOperationsForResource` and `GetOperations`, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed.
//!
//! The rule under test: an operation history is read back MOST RECENT FIRST, and
//! it holds every record the account's calls recorded — including BOTH records a
//! call that acts on two resources writes, each naming its own resource and
//! detailing the counterpart. So the history a reader answers is exactly the
//! records the mutating calls answered, in reverse: a client reading the first
//! element finds the operation it just issued, and reading on walks back in time.
//!
//! The sibling `operations_log` and `operations_for_resource` suites pin the rest
//! of the two readers (paging, the empty answer, the refused token); this one
//! pins the order and the membership of what they report, over a table of call
//! sequences.

use serde_json::{json, Value};

// The harness and the instance-state poll this test target already exposes: a
// sibling suite drives the service through the same front door rather than
// standing up a second one.
use crate::instance_lifecycle::{wait_for_state, Emulator};
// The same readers the two reader suites take a mutating answer apart with.
use crate::operations_for_resource::{answered_entries, ids};

/// The resources the rows build, each named once so a row's expected history can
/// name them too.
const INSTANCE: &str = "history-instance";
/// See [`INSTANCE`].
const LOAD_BALANCER: &str = "history-load-balancer";
/// See [`INSTANCE`].
const CERTIFICATE: &str = "history-certificate";
/// See [`INSTANCE`].
const STATIC_IP: &str = "history-static-ip";

/// The zone every instance in this suite is created in, and so the Region every
/// request is made in (the harness signs no credential scope, so the default
/// Region is the one the load balancer and the instance share).
const ZONE: &str = "us-east-1a";

/// A Linux/Unix blueprint and the smallest plan: neither selects anything about
/// the history.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "nano_3_0";

/// The port the row's load balancer sends traffic to on its instances.
const INSTANCE_PORT: i64 = 80;

/// The domain the row's certificate is requested for.
const CERTIFICATE_DOMAIN: &str = "history.example.com";

/// `Operation$operationDetails` as an entry reports it when the call it records
/// acted with no second party: the empty string, never an absent member.
const NO_DETAILS: &str = "";

/// One call a row makes.
#[derive(Debug, Clone, Copy)]
enum Step {
    /// Create the row's instance.
    CreateInstance,
    /// Wait for the instance to be running — not a call that records anything,
    /// but what an attach needs before it is allowed.
    WaitUntilRunning,
    /// Replace the instance's firewall rules with none.
    PutPorts,
    /// Reboot the instance.
    RebootInstance,
    /// Create the row's load balancer.
    CreateLoadBalancer,
    /// Attach the row's instance to its load balancer: one call, two resources.
    Attach,
    /// Detach it again: one call, two resources.
    Detach,
    /// Request the row's TLS certificate for its load balancer: one call, two
    /// resources.
    CreateCertificate,
    /// Delete that certificate: one call, two resources.
    DeleteCertificate,
    /// Reserve the row's static IP.
    AllocateStaticIp,
    /// Release it again.
    ReleaseStaticIp,
}

/// One case: the calls an account makes, and the history they must leave behind.
///
/// The rows differ along everything the rule generalises over: how many calls
/// were made, whether a call acts on ONE resource or on two (so whether it
/// records one entry or a pair), the KINDS of resource the entries name, and
/// which of the resources involved the history is read back by.
struct Row {
    case: &'static str,
    steps: &'static [Step],
    /// The `(operationType, resourceName, operationDetails)` of every entry the
    /// account-wide history must report, MOST RECENT FIRST.
    history: &'static [(&'static str, &'static str, &'static str)],
    /// The resources whose own history is read back as well; each must report
    /// exactly the account history's entries that name it, in the same order.
    resources: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "an instance created, its firewall replaced and then rebooted",
        steps: &[Step::CreateInstance, Step::PutPorts, Step::RebootInstance],
        history: &[
            ("RebootInstance", INSTANCE, NO_DETAILS),
            ("PutInstancePublicPorts", INSTANCE, NO_DETAILS),
            ("CreateInstance", INSTANCE, NO_DETAILS),
        ],
        resources: &[INSTANCE],
    },
    Row {
        case: "an instance attached to a load balancer and then detached",
        steps: &[
            Step::CreateInstance,
            Step::WaitUntilRunning,
            Step::CreateLoadBalancer,
            Step::Attach,
            Step::Detach,
        ],
        history: &[
            ("DetachInstancesFromLoadBalancer", INSTANCE, LOAD_BALANCER),
            ("DetachInstancesFromLoadBalancer", LOAD_BALANCER, INSTANCE),
            ("AttachInstancesToLoadBalancer", INSTANCE, LOAD_BALANCER),
            ("AttachInstancesToLoadBalancer", LOAD_BALANCER, INSTANCE),
            ("CreateLoadBalancer", LOAD_BALANCER, NO_DETAILS),
            ("CreateInstance", INSTANCE, NO_DETAILS),
        ],
        resources: &[LOAD_BALANCER, INSTANCE],
    },
    Row {
        case: "a load balancer's TLS certificate requested and then deleted",
        steps: &[
            Step::CreateLoadBalancer,
            Step::CreateCertificate,
            Step::DeleteCertificate,
        ],
        history: &[
            (
                "DeleteLoadBalancerTlsCertificate",
                LOAD_BALANCER,
                NO_DETAILS,
            ),
            ("DeleteLoadBalancerTlsCertificate", CERTIFICATE, NO_DETAILS),
            ("CreateLoadBalancerTlsCertificate", LOAD_BALANCER, CERTIFICATE),
            ("CreateLoadBalancerTlsCertificate", CERTIFICATE, LOAD_BALANCER),
            ("CreateLoadBalancer", LOAD_BALANCER, NO_DETAILS),
        ],
        resources: &[LOAD_BALANCER, CERTIFICATE],
    },
    Row {
        case: "a static IP reserved and then released",
        steps: &[Step::AllocateStaticIp, Step::ReleaseStaticIp],
        history: &[
            ("ReleaseStaticIp", STATIC_IP, NO_DETAILS),
            ("AllocateStaticIp", STATIC_IP, NO_DETAILS),
        ],
        resources: &[STATIC_IP],
    },
];

/// Make `step`, answering the operation-log entries it recorded — none for the
/// wait, which records nothing because it calls no mutating operation.
async fn drive(emulator: &Emulator, case: &str, step: Step) -> Vec<Value> {
    let answered = match step {
        Step::CreateInstance => {
            emulator
                .ok(
                    "CreateInstances",
                    json!({
                        "instanceNames": [INSTANCE],
                        "availabilityZone": ZONE,
                        "blueprintId": BLUEPRINT,
                        "bundleId": BUNDLE,
                    }),
                )
                .await
        }
        Step::WaitUntilRunning => {
            wait_for_state(emulator, INSTANCE, "running").await;
            return Vec::new();
        }
        Step::PutPorts => {
            emulator
                .ok(
                    "PutInstancePublicPorts",
                    json!({"instanceName": INSTANCE, "portInfos": []}),
                )
                .await
        }
        Step::RebootInstance => {
            emulator
                .ok("RebootInstance", json!({"instanceName": INSTANCE}))
                .await
        }
        Step::CreateLoadBalancer => {
            emulator
                .ok(
                    "CreateLoadBalancer",
                    json!({"loadBalancerName": LOAD_BALANCER, "instancePort": INSTANCE_PORT}),
                )
                .await
        }
        Step::Attach => {
            emulator
                .ok(
                    "AttachInstancesToLoadBalancer",
                    json!({"loadBalancerName": LOAD_BALANCER, "instanceNames": [INSTANCE]}),
                )
                .await
        }
        Step::Detach => {
            emulator
                .ok(
                    "DetachInstancesFromLoadBalancer",
                    json!({"loadBalancerName": LOAD_BALANCER, "instanceNames": [INSTANCE]}),
                )
                .await
        }
        Step::CreateCertificate => {
            emulator
                .ok(
                    "CreateLoadBalancerTlsCertificate",
                    json!({
                        "loadBalancerName": LOAD_BALANCER,
                        "certificateName": CERTIFICATE,
                        "certificateDomainName": CERTIFICATE_DOMAIN,
                    }),
                )
                .await
        }
        Step::DeleteCertificate => {
            emulator
                .ok(
                    "DeleteLoadBalancerTlsCertificate",
                    json!({
                        "loadBalancerName": LOAD_BALANCER,
                        "certificateName": CERTIFICATE,
                        "force": true,
                    }),
                )
                .await
        }
        Step::AllocateStaticIp => {
            emulator
                .ok("AllocateStaticIp", json!({"staticIpName": STATIC_IP}))
                .await
        }
        Step::ReleaseStaticIp => {
            emulator
                .ok("ReleaseStaticIp", json!({"staticIpName": STATIC_IP}))
                .await
        }
    };
    answered_entries(case, &answered)
}

/// Every entry an operation-history read reports, walking every page: the
/// account's whole history when `resource_name` is absent, and one resource's
/// when it names one.
async fn history(emulator: &Emulator, case: &str, resource_name: Option<&str>) -> Vec<Value> {
    let (operation, base) = match resource_name {
        Some(name) => ("GetOperationsForResource", json!({"resourceName": name})),
        None => ("GetOperations", json!({})),
    };
    let mut entries: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = base.clone();
        if let Some(token) = &token {
            request["pageToken"] = json!(token);
        }
        let body = emulator.ok(operation, request).await;
        let page = body["operations"].as_array().cloned().unwrap_or_else(|| {
            panic!("case {case}: expected an operations array from {operation}, got {body:?}")
        });
        entries.extend(page);
        match body["nextPageToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return entries,
        }
        assert!(
            entries.len() < 1_000,
            "case {case}: the walk over {operation} did not terminate after {} entries",
            entries.len()
        );
    }
}

/// The `(operationType, resourceName, operationDetails)` of every entry of
/// `entries`, in the order they are reported.
fn reported(entries: &[Value]) -> Vec<(String, String, String)> {
    entries
        .iter()
        .map(|entry| {
            let member = |name: &str| {
                entry[name]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("every operation-log entry reports {name}, got {entry:?}")
                    })
                    .to_string()
            };
            (
                member("operationType"),
                member("resourceName"),
                member("operationDetails"),
            )
        })
        .collect()
}

/// RULE: an operation history is read back most recent first and holds every
/// record the calls recorded — both halves of a pair included — so it is exactly
/// the records the mutating calls answered, in reverse.
#[tokio::test]
async fn every_history_reports_the_records_most_recent_first() {
    for row in ROWS {
        let case = row.case;
        // The history is the ACCOUNT's, so a row that pins exactly which entries
        // it holds has to be the only account in its emulator.
        let emulator = Emulator::new();

        let mut minted: Vec<Value> = Vec::new();
        for step in row.steps {
            minted.extend(drive(&emulator, case, *step).await);
        }

        let account = history(&emulator, case, None).await;
        assert_eq!(
            reported(&account),
            row.history
                .iter()
                .map(|(operation_type, resource_name, details)| (
                    (*operation_type).to_string(),
                    (*resource_name).to_string(),
                    (*details).to_string()
                ))
                .collect::<Vec<(String, String, String)>>(),
            "case {case}: expected the account history most recent first, got {account:?}"
        );

        // The same statement about the ids: the history is the records the
        // mutating calls answered, in reverse — nothing added, nothing lost.
        let mut backwards = ids(&minted);
        backwards.reverse();
        assert_eq!(
            ids(&account),
            backwards,
            "case {case}: expected exactly the answered records in reverse, got {account:?}"
        );

        // What a client that reads the first element is after: the record of the
        // call it has just made.
        assert_eq!(
            account.first().map(|entry| entry["id"].clone()),
            minted.last().map(|entry| entry["id"].clone()),
            "case {case}: expected the history led by the last record the calls answered, got \
             {account:?}"
        );

        // Each resource's own history is the account's, narrowed to the entries
        // that name it, in the same order.
        for name in row.resources {
            let per_resource = history(&emulator, case, Some(name)).await;
            let expected: Vec<Value> = account
                .iter()
                .filter(|entry| entry["resourceName"].as_str() == Some(*name))
                .cloned()
                .collect();
            assert!(
                !expected.is_empty(),
                "case {case}: expected the account history to hold an entry naming {name}"
            );
            assert_eq!(
                ids(&per_resource),
                ids(&expected),
                "case {case}: expected {name}'s own history to report its entries most recent \
                 first, got {per_resource:?}"
            );
        }
    }
}
