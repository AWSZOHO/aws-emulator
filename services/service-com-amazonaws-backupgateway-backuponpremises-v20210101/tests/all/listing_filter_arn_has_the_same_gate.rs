// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE gate that decides whether an ARN a request names is in
//! scope for the request that carried it, driven through the member that only FILTERS a
//! listing: `ListVirtualMachines`'s `HypervisorArn`.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter` —
//! the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour, and the
//! region a request carries is the one its SigV4 credential scope names, exactly as a
//! client addressing a regional endpoint would.
//!
//! The rule under test: the scope of an ARN a request names — the Region whose records that
//! endpoint resolves, and the kind of resource the member that carried the ARN names — is a
//! fact of the REQUEST alone, so it is decided for every member that carries one of this
//! service's resource ARNs, whether that member names the resource the operation resolves
//! or only narrows a listing to it. An ARN failing either half identifies no resource at
//! that endpoint, so it is refused as the fault in the resource IDENTIFIER it is
//! (`ValidationException` at HTTP 400, `ErrorCode` `InvalidResourceARN`, and the fixed
//! sentence for the way the ARN failed) before any record is read, and never answered with
//! an empty page a client could not tell from a hypervisor whose inventory holds nothing.
//! Whether an in-scope ARN names a record this store HOLDS is a different question, and the
//! listing keeps its own answer to it: the model declares no `ResourceNotFoundException`
//! for it (`smithy_query(query="operation",operation="ListVirtualMachines")`), so an
//! in-scope ARN naming no hypervisor selects no machine and the listing is empty.
//!
//! The table below spans the class the rule generalises over: the ways an ARN can be out of
//! scope — four Regions differing in whether they hold records of their own, in continent
//! prefix, in sharing the owning Region's prefix and in being the Region an unsigned
//! request falls back to, plus three resource types the member does not name (one that
//! really names a gateway of this Region, one that really names a machine this very listing
//! reports, and one this service mints nothing under) — each crossed with the page controls
//! the request carries beside the filter, including a `NextToken` a served listing issued.
//!
//! The sibling `single_arn_scope_has_one_gate` crosses the same ways-out-of-scope with the
//! operations that RESOLVE an ARN, and `regional_single_resource_scope` holds the census of
//! those against the model; this suite is the filtering member's row of that same rule.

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
const OWNER_HOST: &str = "198.51.100.61";
const NEIGHBOUR_HOST: &str = "198.51.100.62";

/// The sentence this service states for an ARN whose REGION segment is not this endpoint's.
/// Written out rather than read off the crate, so what is asserted does not depend on the
/// code under test; the sibling suites that carry a cross-region row assert the same one.
const WRONG_REGION_MESSAGE: &str = "The resource does not belong to the region.";

/// The records one region holds, as that region's endpoint minted them.
#[derive(Debug, Clone)]
struct Seeded {
    gateway: String,
    hypervisor: String,
    /// The machines the hypervisor's inventory holds, in ARN order.
    machines: Vec<String>,
}

/// An ARN of this service naming `resource_type`/`id` in `region`, spelled out here rather
/// than built by the code under test.
fn arn_in(region: &str, resource_type: &str, id: &str) -> String {
    format!(
        "arn:aws:backup-gateway:{region}:{}:{resource_type}/{id}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// One way an ARN can be out of scope for the endpoint the request reached, the ARN it
/// names built from the records that endpoint really holds, and the sentence the gate
/// states for it.
struct Row {
    case: &'static str,
    /// The `HypervisorArn` the request carries: a record of the owning region with the ONE
    /// segment the rule reads moved out of scope, so a refusal cannot be about anything
    /// else.
    arn: fn(&Seeded) -> String,
    message: &'static str,
}

/// The ways an ARN can be out of scope. The Region rows differ in what that Region holds
/// and in how its name stands to the owning Region's; the resource-type rows differ in
/// whether the type is one this service mints at all and, where it is, in whether the ARN
/// really names a record the endpoint holds.
const ROWS: [Row; 7] = [
    Row {
        case: "another continent's region, holding records of its own",
        arn: |held| arn_in(NEIGHBOUR, "hypervisor", resource_id_of(&held.hypervisor)),
        message: WRONG_REGION_MESSAGE,
    },
    Row {
        case: "a region holding no record at all",
        arn: |held| {
            arn_in(
                "ap-southeast-2",
                "hypervisor",
                resource_id_of(&held.hypervisor),
            )
        },
        message: WRONG_REGION_MESSAGE,
    },
    Row {
        case: "the region beside the owner's, sharing its prefix",
        arn: |held| arn_in("us-west-1", "hypervisor", resource_id_of(&held.hypervisor)),
        message: WRONG_REGION_MESSAGE,
    },
    Row {
        case: "the region an unsigned request falls back to",
        arn: |held| arn_in("us-east-1", "hypervisor", resource_id_of(&held.hypervisor)),
        message: WRONG_REGION_MESSAGE,
    },
    Row {
        case: "an ARN that really names a gateway of this region",
        arn: |held| held.gateway.clone(),
        message: UNEXPECTED_TYPE_MESSAGE,
    },
    Row {
        case: "an ARN that really names a machine this listing reports",
        arn: |held| {
            held.machines
                .first()
                .cloned()
                .expect("the fixture must hold a machine")
        },
        message: UNEXPECTED_TYPE_MESSAGE,
    },
    Row {
        case: "a resource type this service mints nothing under",
        arn: |held| arn_in(OWNER, "appliance", resource_id_of(&held.hypervisor)),
        message: UNEXPECTED_TYPE_MESSAGE,
    },
];

/// The page controls a request carries beside the filter: the gate is about the ARN, so
/// none of them may change the answer.
const PAGE_CONTROLS: [(&str, Option<i64>); 3] = [
    ("no page controls", None),
    ("MaxResults 1", Some(1)),
    ("MaxResults 100", Some(100)),
];

/// `ListVirtualMachines` in `region`, with the members a case states and no others.
async fn list(
    router: &MultiServiceRouter,
    region: &str,
    filter: Option<&str>,
    max_results: Option<i64>,
    next_token: Option<&str>,
) -> Reply {
    let mut body = json!({});
    if let Some(arn) = filter {
        body["HypervisorArn"] = json!(arn);
    }
    if let Some(max) = max_results {
        body["MaxResults"] = json!(max);
    }
    if let Some(token) = next_token {
        body["NextToken"] = json!(token);
    }
    call_in_region(router, region, "ListVirtualMachines", &body).await
}

/// The machine ARNs a listing reply carries, in the order it carried them.
fn listed_arns(reply: &Reply) -> Vec<String> {
    reply
        .body
        .get("VirtualMachines")
        .and_then(Value::as_array)
        .map(|machines| {
            machines
                .iter()
                .map(|machine| {
                    machine
                        .get("ResourceArn")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Everything a refusal states, as one tuple so a case names what it compares.
fn refusal_of(reply: &Reply) -> (u16, Option<&str>, Option<&str>, String) {
    (
        reply.status,
        reply.code.as_deref(),
        reply.str_at("/ErrorCode"),
        message_of(reply),
    )
}

/// The one refusal this service states for an ARN that is out of scope for the request
/// carrying it.
fn out_of_scope_refusal(message: &str) -> (u16, Option<&str>, Option<&str>, String) {
    (
        400,
        Some("ValidationException"),
        Some("InvalidResourceARN"),
        message.to_string(),
    )
}

/// One region's records, minted over the wire: a gateway, a hypervisor, and `machines`
/// machines in that hypervisor's inventory.
///
/// A virtual machine is minted by no operation of this model — it reaches the service as
/// part of the inventory of the hypervisor it runs on, which `record_virtual_machine`
/// stands for — so the inventory is seeded through the store, in the hypervisor's own
/// region, exactly as a metadata sync records one.
async fn seed(
    engine: &Arc<engine::InMemoryEngine>,
    router: &MultiServiceRouter,
    region: &str,
    host: &str,
    machines: usize,
) -> Seeded {
    let activation_key = issued_activation_key_for(router, region).await;
    let created = call_in_region(
        router,
        region,
        "CreateGateway",
        &create_body(&format!("gw-{region}"), &activation_key, &BTreeMap::new()),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {region:?}: CreateGateway must answer 200, got {} {:?}",
        created.status, created.body
    );
    let gateway = created.gateway_arn().to_string();

    let imported = call_in_region(
        router,
        region,
        "ImportHypervisorConfiguration",
        &json!({ "Name": format!("hv-{region}"), "Host": host }),
    )
    .await;
    assert_eq!(
        imported.status, 200,
        "case {region:?}: ImportHypervisorConfiguration must answer 200, got {} {:?}",
        imported.status, imported.body
    );
    let hypervisor = imported
        .str_at("/HypervisorArn")
        .unwrap_or_else(|| panic!("case {region:?}: no HypervisorArn in {:?}", imported.body))
        .to_string();

    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let mut store = state.lock();
    let mut recorded: Vec<String> = (0..machines)
        .map(|index| {
            store
                .record_virtual_machine(
                    region,
                    &hypervisor,
                    VirtualMachineInventory {
                        name: format!("vm-{index}"),
                        host_name: format!("vm-{index}"),
                        path: format!("/Datacenter/vm/{index}"),
                        last_backup_date: None,
                        vmware_tags: Vec::new(),
                    },
                    SystemTime::now(),
                )
                .unwrap_or_else(|| {
                    panic!("case {region:?}: the store must record a machine, {index}")
                })
                .arn
        })
        .collect();
    drop(store);
    recorded.sort();

    Seeded {
        gateway,
        hypervisor,
        machines: recorded,
    }
}

/// The listing of a region, whole, as the body a later call has to still answer: what a
/// refused call must have left alone.
async fn whole_listing(router: &MultiServiceRouter, region: &str) -> Value {
    let reply = list(router, region, None, None, None).await;
    assert_eq!(
        reply.status, 200,
        "case {region:?}: the unfiltered listing must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body
}

/// The rule: an out-of-scope `HypervisorArn` is refused by the one identifier gate even
/// though the member only filters the listing — the same `ValidationException` /
/// `InvalidResourceARN` and the same sentence the operation that RESOLVES the very same
/// string answers — whatever page controls the request carries beside it, and with nothing
/// read into or out of the store.
#[tokio::test]
async fn an_out_of_scope_filter_arn_takes_the_one_identifier_refusal() {
    let engine = build_engine();
    let router = build_router(&engine);

    let owner = seed(&engine, &router, OWNER, OWNER_HOST, 2).await;
    let neighbour = seed(&engine, &router, NEIGHBOUR, NEIGHBOUR_HOST, 1).await;

    let owner_before = whole_listing(&router, OWNER).await;
    let neighbour_before = whole_listing(&router, NEIGHBOUR).await;

    // A token a SERVED listing of this endpoint issued, so the token row below presents one
    // this store really minted: the ARN gate is a fact of the request alone, so it is
    // answered ahead of a token, which is resolved against the records the store holds.
    let first_page = list(&router, OWNER, None, Some(1), None).await;
    let token = first_page.next_token().unwrap_or_else(|| {
        panic!(
            "a page with records left must carry a NextToken, got {:?}",
            first_page.body
        )
    });

    for row in &ROWS {
        let arn = (row.arn)(&owner);

        for (controls, max_results) in PAGE_CONTROLS {
            let label = format!("{} with {controls}", row.case);
            let refused = list(&router, OWNER, Some(&arn), max_results, None).await;
            assert_eq!(
                refusal_of(&refused),
                out_of_scope_refusal(row.message),
                "case {label:?}: an out-of-scope filter must be the one invalid-resource-ARN \
                 refusal, got {} {:?}",
                refused.status,
                refused.body
            );
        }

        let with_token = list(&router, OWNER, Some(&arn), Some(1), Some(&token)).await;
        assert_eq!(
            refusal_of(&with_token),
            out_of_scope_refusal(row.message),
            "case {:?} with a token this listing issued: the ARN is refused for its own scope, \
             got {} {:?}",
            row.case,
            with_token.status,
            with_token.body
        );

        // The operation that RESOLVES the very same string answers it the same way: one gate,
        // one condition, one answer — whichever member carried the ARN.
        let resolved = call_in_region(
            &router,
            OWNER,
            "GetHypervisor",
            &json!({ "HypervisorArn": arn }),
        )
        .await;
        assert_eq!(
            refusal_of(&resolved),
            out_of_scope_refusal(row.message),
            "case {:?}: GetHypervisor must refuse the same string the same way, got {} {:?}",
            row.case,
            resolved.status,
            resolved.body
        );
    }

    // Nothing was read into or out of the store: both regions' listings are the bodies they
    // were before the refusals.
    assert_eq!(
        whole_listing(&router, OWNER).await,
        owner_before,
        "the refusals must leave the owning region's listing as it was, expected \
         {owner_before:?}"
    );
    assert_eq!(
        whole_listing(&router, NEIGHBOUR).await,
        neighbour_before,
        "the refusals must leave the neighbour's listing as it was, expected \
         {neighbour_before:?}"
    );
    assert_eq!(
        neighbour.machines.len(),
        1,
        "the neighbour region must hold the one machine the fixture seeded for these cases to \
         mean anything, got {:?}",
        neighbour.machines
    );
}

/// The same gate, given a filter IN scope, reaches the store: the hypervisor's own machines
/// are reported at the endpoint that minted it, and an in-scope ARN this store holds no
/// hypervisor under lists nothing — a 200 with no token, which is the listing's own answer
/// to a question about the STORE and not about the identifier.
#[tokio::test]
async fn an_in_scope_filter_arn_still_reaches_the_store() {
    let engine = build_engine();
    let router = build_router(&engine);

    let owner = seed(&engine, &router, OWNER, OWNER_HOST, 2).await;
    let neighbour = seed(&engine, &router, NEIGHBOUR, NEIGHBOUR_HOST, 1).await;

    // (case, the endpoint the request is addressed to, the filter, the machines reported)
    let served: [(&str, &str, String, Vec<String>); 3] = [
        (
            "the owning endpoint's own hypervisor",
            OWNER,
            owner.hypervisor.clone(),
            owner.machines.clone(),
        ),
        (
            "the neighbour's hypervisor at the neighbour's endpoint",
            NEIGHBOUR,
            neighbour.hypervisor.clone(),
            neighbour.machines.clone(),
        ),
        (
            "an in-scope hypervisor ARN nothing imported",
            OWNER,
            arn_in(OWNER, "hypervisor", "hype-99999999"),
            Vec::new(),
        ),
    ];

    for (case, region, filter, expected) in &served {
        let reply = list(&router, region, Some(filter), None, None).await;
        assert_eq!(
            (reply.status, listed_arns(&reply), reply.next_token()),
            (200, expected.clone(), None),
            "case {case:?}: an in-scope filter must be served from the store, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}
