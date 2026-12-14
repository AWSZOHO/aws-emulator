// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE gate that decides whether a single ARN is in scope for the
//! request that carried it.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter` —
//! the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour, and the
//! region a request carries is the one its SigV4 credential scope names, exactly as a
//! client addressing a regional endpoint would.
//!
//! The rule under test: the scope of an ARN a request names — the Region whose records that
//! endpoint resolves, and the kind of resource the member that carried the ARN names — is
//! decided in ONE place for the whole service, BEFORE any store lookup, so every operation
//! that resolves a single ARN refuses an out-of-scope one identically (`ValidationException`
//! at HTTP 400, `ErrorCode` `InvalidResourceARN`, and the fixed sentence for the way the
//! ARN failed) and writes nothing. The operations that link two resources are no exception:
//! each ARN member they carry goes through the same gate as the ARN of a one-member
//! operation, so neither the answer nor the amount of state touched can differ between
//! them.
//!
//! The table below spans the class the rule generalises over: the operations whose single
//! ARN is scoped by the shared gate alone (`GetGateway`, `GetHypervisor`,
//! `DisassociateGatewayFromServer`, `GetVirtualMachine` — between them naming each of the
//! three kinds of resource this service mints) crossed with both ARN members of the
//! two-ended `AssociateGatewayToServer`,
//! each crossed with the ways an ARN can be out of scope — four Regions differing in whether
//! they hold records of their own, in continent prefix, in sharing the owning Region's prefix
//! and in being the Region an unsigned request falls back to, plus EVERY resource type the
//! member does not name, so each of the three classifications the gate makes is presented to
//! every member that does not name it.
//!
//! Those four operations are a NAMED SUBSET and not this service's census of the operations
//! that resolve a single ARN: that census is `regional_single_resource_scope`'s `cases()`,
//! which spans every input member the model declares to carry one of this service's resource
//! ARNs and is checked against the model there, so it is the one table a new single-ARN
//! operation has to be added to. What every one of them answers an out-of-scope ARN,
//! operation by operation and kind by kind, is `region_scope_is_an_arn_validation_fault`'s.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{service_state, VirtualMachineInventory};

use crate::gateway_lifecycle::{
    build_engine, build_router, call_in_region, create_body, issued_activation_key_for, Reply,
    REGION,
};
use crate::gateway_server_association::{message_of, resource_id_of, UNEXPECTED_TYPE_MESSAGE};

/// The region every call below is signed for, and the one that minted the records under
/// test: the one the sibling suites sign for.
const OWNER: &str = REGION;

/// A second region the fixture seeds records in, so an out-of-region row is never about a
/// region that holds nothing at all.
const NEIGHBOUR: &str = "eu-central-1";

/// The `Host` each region's hypervisor is configured for — inside the modelled
/// `@length(min: 3, max: 128)` (`smithy_query(query="shape",shape="Host")`). One host per
/// region, so a host configures a hypervisor in exactly one of them.
const OWNER_HOST: &str = "198.51.100.81";
const NEIGHBOUR_HOST: &str = "198.51.100.82";

/// The sentence this service states for an ARN whose REGION segment is not this endpoint's.
/// Written out rather than read off the crate, so what is asserted does not depend on the
/// code under test; the sibling suites that carry a cross-region row assert the same one.
const WRONG_REGION_MESSAGE: &str = "The resource does not belong to the region.";

/// The records one region holds, as that region's endpoint minted them.
#[derive(Debug, Clone)]
struct Arns {
    gateway: String,
    hypervisor: String,
    machine: String,
}

/// The resource-type segment of the ARN the member under test carries, and the segments that
/// make an ARN name ANOTHER kind — every type this service mints
/// (`crate::state::MintedResource`, which declares one for the gateway, one for the
/// hypervisor and one for the virtual machine), as they appear in a minted ARN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Gateway,
    Hypervisor,
    VirtualMachine,
}

impl Kind {
    /// Every kind this service mints an ARN for, written out here rather than read off the
    /// crate so the table does not depend on the code under test.
    const EVERY: [Kind; 3] = [Kind::Gateway, Kind::Hypervisor, Kind::VirtualMachine];

    /// The resource-type segment of an ARN of this kind, as a minted ARN spells it
    /// (`crate::state::GATEWAY_RESOURCE_TYPE`, `HYPERVISOR_RESOURCE_TYPE` and
    /// `VIRTUAL_MACHINE_RESOURCE_TYPE`).
    fn segment(self) -> &'static str {
        match self {
            Kind::Gateway => "gateway",
            Kind::Hypervisor => "hypervisor",
            Kind::VirtualMachine => "vm",
        }
    }

    /// Every kind the member under test does NOT name, one wrong-resource-type row each: the
    /// gate classifies an ARN into all three, so a member that names one of them has to
    /// refuse an ARN of either other kind identically.
    fn others(self) -> impl Iterator<Item = Kind> {
        Self::EVERY.into_iter().filter(move |kind| *kind != self)
    }
}

/// One operation and the ARN member of it under test.
struct Case {
    operation: &'static str,
    /// The input member the ARN under test is carried in, for the assertion text.
    member: &'static str,
    /// The kind of resource that member names.
    kind: Kind,
    /// The request body naming `arn` in `member`, with every other member naming a record
    /// the owning region really holds — so the only thing left for the service to decide is
    /// whether `arn` is in scope at all.
    body: fn(&Arns, &str) -> Value,
}

/// One operation per kind of resource this service mints whose single ARN the shared gate
/// alone scopes, plus BOTH ARN members of the one operation that resolves two: the rule is
/// about the member that carried the ARN, not about how many a request carries.
///
/// A named subset of this service's single-ARN operations, not a census of them — the census
/// is `regional_single_resource_scope`'s `cases()`, checked against the model there.
const CASES: [Case; 6] = [
    Case {
        operation: "GetGateway",
        member: "GatewayArn",
        kind: Kind::Gateway,
        body: |_, arn| json!({ "GatewayArn": arn }),
    },
    Case {
        operation: "DisassociateGatewayFromServer",
        member: "GatewayArn",
        kind: Kind::Gateway,
        body: |_, arn| json!({ "GatewayArn": arn }),
    },
    Case {
        operation: "GetHypervisor",
        member: "HypervisorArn",
        kind: Kind::Hypervisor,
        body: |_, arn| json!({ "HypervisorArn": arn }),
    },
    Case {
        operation: "AssociateGatewayToServer",
        member: "GatewayArn",
        kind: Kind::Gateway,
        body: |held, arn| json!({ "GatewayArn": arn, "ServerArn": held.hypervisor }),
    },
    Case {
        operation: "AssociateGatewayToServer",
        member: "ServerArn",
        kind: Kind::Hypervisor,
        body: |held, arn| json!({ "GatewayArn": held.gateway, "ServerArn": arn }),
    },
    Case {
        operation: "GetVirtualMachine",
        member: "ResourceArn",
        kind: Kind::VirtualMachine,
        body: |_, arn| json!({ "ResourceArn": arn }),
    },
];

/// How one row puts the ARN out of scope for the request.
#[derive(Debug, Clone, Copy)]
enum OutOfScope {
    /// Another Region's segment: the ARN is well-formed and names the kind the member does,
    /// but not at the endpoint the request reached.
    Region(&'static str),
    /// A resource type the member that carried the ARN does not name — one row per other
    /// kind this service mints, so no classification the gate makes is left unpresented.
    Kind(Kind),
}

/// The Regions an ARN can be out of scope by, and why each is a row: they differ in what that
/// Region holds and in how its name stands to the owning Region's.
const OUT_OF_SCOPE_REGIONS: [(&str, &str); 4] = [
    (
        "another continent's region, holding records of its own",
        NEIGHBOUR,
    ),
    ("a region holding no record at all", "ap-southeast-2"),
    (
        "the region beside the owner's, sharing its prefix",
        "us-west-1",
    ),
    (
        "the region an unsigned request falls back to",
        "us-east-1",
    ),
];

/// Every way the ARN `case`'s member carries can be out of scope: each Region that did not
/// mint the record, and each resource type this service mints that the member does not name.
fn out_of_scope_rows(case: &Case) -> Vec<(String, OutOfScope)> {
    let regions = OUT_OF_SCOPE_REGIONS
        .into_iter()
        .map(|(row, region)| (row.to_string(), OutOfScope::Region(region)));
    let kinds = case.kind.others().map(|kind| {
        (
            format!(
                "a resource type the member does not name ({})",
                kind.segment()
            ),
            OutOfScope::Kind(kind),
        )
    });
    regions.chain(kinds).collect()
}

/// An ARN of this service naming `resource_type`/`id` in `region`, spelled out here rather
/// than built by the code under test.
fn arn_in(region: &str, resource_type: &str, id: &str) -> String {
    format!(
        "arn:aws:backup-gateway:{region}:{}:{resource_type}/{id}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The ARN one row names: the record the owning region really holds, with the ONE segment
/// the rule reads moved out of scope — so a refusal cannot be about anything else.
fn out_of_scope_arn(case: &Case, held: &Arns, scope: OutOfScope) -> String {
    let own = match case.kind {
        Kind::Gateway => &held.gateway,
        Kind::Hypervisor => &held.hypervisor,
        Kind::VirtualMachine => &held.machine,
    };
    let id = resource_id_of(own);
    match scope {
        OutOfScope::Region(region) => arn_in(region, case.kind.segment(), id),
        OutOfScope::Kind(kind) => arn_in(OWNER, kind.segment(), id),
    }
}

/// The sentence the gate states for the way `scope` put the ARN out of scope.
fn expected_message(scope: OutOfScope) -> &'static str {
    match scope {
        OutOfScope::Region(_) => WRONG_REGION_MESSAGE,
        OutOfScope::Kind(_) => UNEXPECTED_TYPE_MESSAGE,
    }
}

/// One call that must be SERVED, and its reply.
async fn served(router: &MultiServiceRouter, region: &str, operation: &str, body: &Value) -> Reply {
    let reply = call_in_region(router, region, operation, body).await;
    assert_eq!(
        reply.status, 200,
        "case {region:?}/{operation}: must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
}

/// One region's records: a gateway and a hypervisor, each minted by the endpoint of that
/// region over the wire, plus one virtual machine of that hypervisor's inventory, so every
/// ARN below is one this service really holds — one per kind of resource it mints.
async fn seed_region(
    engine: &Arc<engine::InMemoryEngine>,
    router: &MultiServiceRouter,
    region: &str,
    host: &str,
) -> Arns {
    let activation_key = issued_activation_key_for(router, region).await;
    let created = served(
        router,
        region,
        "CreateGateway",
        &create_body(&format!("gw-{region}"), &activation_key, &BTreeMap::new()),
    )
    .await;
    let gateway = created.gateway_arn().to_string();

    let imported = served(
        router,
        region,
        "ImportHypervisorConfiguration",
        &json!({ "Name": format!("hv-{region}"), "Host": host }),
    )
    .await;
    let hypervisor = imported
        .str_at("/HypervisorArn")
        .unwrap_or_else(|| panic!("no HypervisorArn in {:?}", imported.body))
        .to_string();

    // No operation of this model mints a virtual machine: a machine reaches the service as
    // part of the inventory of the hypervisor it runs on, in that hypervisor's own region,
    // which is the channel `record_virtual_machine` stands for (the sibling
    // `regional_single_resource_scope` seeds one the same way).
    let machine = {
        let state = service_state(&**engine).expect("the in-memory engine must expose this state");
        let mut store = state.lock();
        store
            .record_virtual_machine(
                region,
                &hypervisor,
                VirtualMachineInventory {
                    name: format!("vm-{region}"),
                    host_name: format!("vm-{region}"),
                    path: "/Datacenter/vm/0".to_string(),
                    last_backup_date: None,
                    vmware_tags: Vec::new(),
                },
                SystemTime::now(),
            )
            .unwrap_or_else(|| {
                panic!("the store must record a machine on the hypervisor imported in {region}")
            })
            .arn
    };

    Arns {
        gateway,
        hypervisor,
        machine,
    }
}

/// The server ARN the STORE holds the gateway's association under, read out of the store
/// rather than off the wire: this is what a refused call must have left alone.
fn persisted_server_arn(engine: &Arc<engine::InMemoryEngine>, gateway_arn: &str) -> Option<String> {
    service_state(&**engine)
        .expect("the in-memory engine must expose this state")
        .lock()
        .gateway(gateway_arn)
        .unwrap_or_else(|| panic!("no gateway stored under {gateway_arn}"))
        .hypervisor_arn
        .clone()
}

/// The virtual-machine inventory the STORE holds, read out of the store rather than off the
/// wire: the count, so nothing was added or removed, and each record under test, so a
/// refused call left the machine it named exactly as it found it.
fn persisted_machines(engine: &Arc<engine::InMemoryEngine>, arns: [&str; 2]) -> (usize, Vec<String>) {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let store = state.lock();
    (
        store.virtual_machine_count(),
        arns.iter()
            .map(|arn| format!("{:?}", store.virtual_machine(arn)))
            .collect(),
    )
}

/// The rule: one gate decides the Region/kind scope of every single ARN a request names,
/// before anything is read or written — so each operation that resolves one ARN and each
/// ARN member of the operation that resolves two answer an out-of-scope ARN with the same
/// `ValidationException`/`InvalidResourceARN` and the sentence for the way it failed, and
/// nothing is written; and the very same operations, given ARNs in scope, reach the store
/// and persist what they are asked to.
#[tokio::test]
async fn one_gate_decides_the_scope_of_every_single_arn_a_request_names() {
    let engine = build_engine();
    let router = build_router(&engine);

    let owner = seed_region(&engine, &router, OWNER, OWNER_HOST).await;
    let neighbour = seed_region(&engine, &router, NEIGHBOUR, NEIGHBOUR_HOST).await;
    let machines = [owner.machine.as_str(), neighbour.machine.as_str()];
    let seeded_machines = persisted_machines(&engine, machines);

    for case in &CASES {
        for (row, scope) in out_of_scope_rows(case) {
            let arn = out_of_scope_arn(case, &owner, scope);
            let label = format!("{}/{} on {row}", case.operation, case.member);

            let refused =
                call_in_region(&router, OWNER, case.operation, &(case.body)(&owner, &arn)).await;
            assert_eq!(
                (
                    refused.status,
                    refused.code.as_deref(),
                    refused.str_at("/ErrorCode"),
                    message_of(&refused).as_str(),
                ),
                (
                    400,
                    Some("ValidationException"),
                    Some("InvalidResourceARN"),
                    expected_message(scope),
                ),
                "case {label:?}: an out-of-scope ARN must be the one invalid-resource-ARN \
                 refusal, got {} {:?}",
                refused.status,
                refused.body
            );

            // Nothing was written: the gate answers before the store is reached, so neither
            // the record the other member named nor any record of the region the ARN
            // pointed at moved.
            for (region, gateway) in [(OWNER, &owner.gateway), (NEIGHBOUR, &neighbour.gateway)] {
                assert_eq!(
                    persisted_server_arn(&engine, gateway),
                    None,
                    "case {label:?}: the gateway of {region} must still be associated with no \
                     server, got {:?}",
                    persisted_server_arn(&engine, gateway)
                );
            }
            assert_eq!(
                persisted_machines(&engine, machines),
                seeded_machines,
                "case {label:?}: the virtual-machine inventory must be untouched, got {:?}",
                persisted_machines(&engine, machines)
            );
        }
    }

    // The same operations, given ARNs IN scope, reach the store: the refusals above are
    // about the scope of the ARN and not about the operation.
    let associated = served(
        &router,
        OWNER,
        "AssociateGatewayToServer",
        &json!({ "GatewayArn": owner.gateway, "ServerArn": owner.hypervisor }),
    )
    .await;
    assert_eq!(
        associated.str_at("/GatewayArn"),
        Some(owner.gateway.as_str()),
        "the association must answer the gateway's own ARN, got {:?}",
        associated.body
    );
    assert_eq!(
        persisted_server_arn(&engine, &owner.gateway).as_deref(),
        Some(owner.hypervisor.as_str()),
        "the association must be persisted on the gateway record, got {:?}",
        persisted_server_arn(&engine, &owner.gateway)
    );

    // And it round-trips through the reads whose ARNs go through the very same gate — one
    // per kind of resource this service mints, so each classification the gate makes is
    // driven in scope as well as out of it.
    let read = served(
        &router,
        OWNER,
        "GetGateway",
        &json!({ "GatewayArn": owner.gateway }),
    )
    .await;
    assert_eq!(
        read.str_at("/Gateway/HypervisorId"),
        Some(resource_id_of(&owner.hypervisor)),
        "GetGateway must report the associated server's HypervisorId, got {:?}",
        read.body
    );
    let machine_read = served(
        &router,
        OWNER,
        "GetVirtualMachine",
        &json!({ "ResourceArn": owner.machine }),
    )
    .await;
    assert_eq!(
        machine_read.str_at("/VirtualMachine/ResourceArn"),
        Some(owner.machine.as_str()),
        "GetVirtualMachine must resolve the machine of its own region, got {:?}",
        machine_read.body
    );

    // The neighbour's records are untouched by every call above, and its own endpoint still
    // resolves them: one gate scoped the refusals, it did not narrow what the other region
    // holds.
    assert_eq!(
        persisted_server_arn(&engine, &neighbour.gateway),
        None,
        "the neighbour's gateway must still be associated with no server, got {:?}",
        persisted_server_arn(&engine, &neighbour.gateway)
    );
    let neighbour_read = served(
        &router,
        NEIGHBOUR,
        "GetHypervisor",
        &json!({ "HypervisorArn": neighbour.hypervisor }),
    )
    .await;
    assert_eq!(
        neighbour_read.str_at("/Hypervisor/HypervisorArn"),
        Some(neighbour.hypervisor.as_str()),
        "the neighbour's own endpoint must still resolve its hypervisor, got {:?}",
        neighbour_read.body
    );
}
