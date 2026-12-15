// SPDX-License-Identifier: CC0-1.0

//! What a `Vlan` reports about the Amazon EC2 subnet behind it, over the window
//! `DeleteEnvironment` opens between accepting a deletion and settling it.
//!
//! The rule under test, one level above the example: a record this service keeps for
//! REPORTING names a resource of another service's store only while that store still
//! holds it. `Vlan$subnetId` is "The unique ID of the VLAN subnet" and
//! `Vlan$availabilityZone` is "The availability zone of the VLAN" — the zone of that same
//! subnet, which is a fact of the subnet and of nothing else (`smithy_query(query="shape",
//! shape="Vlan")`) — while "Environment deletion also deletes the associated Amazon EVS
//! VLAN subnets" (`DeleteEnvironment` doc, `smithy_query(query="operation",
//! operation="DeleteEnvironment")`), and that release happens on the call that ACCEPTS
//! the deletion, whereas the VLAN records stay `DELETING` until the clock settles them.
//! So from that call on, a page of the environment's VLANs reports what each VLAN IS —
//! its 802.1Q tag, its CIDR block, its traffic type, whether it is public, its state and
//! its stamps — and names neither a `subnet-` id the account no longer holds nor a zone
//! read off a subnet that is gone, exactly as a deleted host stops naming the elastic
//! network interfaces and the address it no longer holds
//! (`tests/all/deleted_host_reporting.rs`).
//!
//! The rows differ along what the rule generalises over: how the page is asked — the
//! whole listing at once, a single VLAN at a time, a few at a time, and with a page bound
//! above the listing — since what the record names cannot depend on how the listing is
//! cut into pages. Every row judges all ten VLANs of an environment, and judges each
//! against the OTHER store: before the deletion every reported `subnetId` is one the
//! account's own Amazon EC2 store holds, and after it none is reported at all.
//!
//! The harness (`emulator`, `call_in_region`, `create_settled`, `settle`) is the one
//! `environment_lifecycle` owns, so every test drives the service the way a client does:
//! `POST /` with `X-Amz-Target: AmazonElasticVMwareService.<Operation>`.

use serde_json::{json, Value};

use crate::deleted_environment_lists::subnets_in_ec2;
use crate::environment_lifecycle::{
    call_in_region, create_settled, emulator, error_type, settle, Emulator, REGION,
};

/// The number of VLAN subnets an environment is built with: `InitialVlans` declares ten
/// members (`smithy_query(query="shape", shape="InitialVlans")`).
const VLAN_COUNT: usize = 10;

/// Every VLAN of `environment`, read through `ListEnvironmentVlans` and followed across
/// pages until the listing is exhausted.
///
/// `page_size` is the `maxResults` each request carries, or `None` for a request that
/// names none: the rule under test is about what a record NAMES, so the page the caller
/// asked for is only how the listing is cut up.
async fn listed_vlans(
    router: &Emulator,
    case: &str,
    environment: &str,
    page_size: Option<i64>,
) -> Vec<Value> {
    let mut vlans: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({ "environmentId": environment });
        if let Some(page_size) = page_size {
            request["maxResults"] = json!(page_size);
        }
        if let Some(token) = &next_token {
            request["nextToken"] = json!(token);
        }
        let (status, body) =
            call_in_region(router, REGION, "ListEnvironmentVlans", &request).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: ListEnvironmentVlans expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
        let page = body["environmentVlans"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no environmentVlans in {body}"))
            .clone();
        vlans.extend(page);
        assert!(
            vlans.len() <= VLAN_COUNT,
            "case {case:?}: the listing holds {VLAN_COUNT} VLANs, got {} across its pages",
            vlans.len()
        );
        match body["nextToken"].as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => return vlans,
        }
    }
}

/// The traffic type and 802.1Q tag of each reported VLAN, in the order the page reported
/// them — what says the same ten VLANs are being reported before and after the deletion.
fn functions_and_tags(vlans: &[Value]) -> Vec<(String, i64)> {
    vlans
        .iter()
        .map(|vlan| {
            (
                vlan["functionName"].as_str().unwrap_or("<none>").to_string(),
                vlan["vlanId"].as_i64().unwrap_or_default(),
            )
        })
        .collect()
}

/// Accept the deletion of `environment` and leave the move to `DELETED` the clock owes it
/// OUTSTANDING: the window this suite is about.
async fn accept_deletion(router: &Emulator, case: &str, environment: &str) {
    let (status, body) = call_in_region(
        router,
        REGION,
        "DeleteEnvironment",
        &json!({ "environmentId": environment }),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: DeleteEnvironment expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );
    assert_eq!(
        body["environment"]["environmentState"],
        json!("DELETING"),
        "case {case:?}: the accepted deletion leaves the environment DELETING, got {}",
        body["environment"]["environmentState"]
    );
}

#[tokio::test]
async fn no_vlan_page_names_a_subnet_the_accepted_deletion_released() {
    let router = emulator();

    // Each row is one way of asking for the page; the rule is about what each record
    // names, so it holds however the listing is cut into pages. `maxResults` is bound to
    // 1..=100 by the model (`smithy_query(query="operation",
    // operation="ListEnvironmentVlans")`), so both of its bounds are among the rows.
    let rows: [(&str, Option<i64>); 4] = [
        ("no maxResults: the whole listing in one page", None),
        ("maxResults 1: one VLAN per page", Some(1)),
        ("maxResults 3: a few VLANs per page", Some(3)),
        ("maxResults 100: a bound above the listing", Some(100)),
    ];

    for (case, page_size) in rows {
        let environment = create_settled(&router, None).await;

        // Before the deletion: every VLAN names the subnet this service provisioned for
        // it, that subnet is one the account's own Amazon EC2 store holds, and the zone
        // read off it is reported with it.
        let before = listed_vlans(&router, case, &environment, page_size).await;
        assert_eq!(
            before.len(),
            VLAN_COUNT,
            "case {case:?}: before the deletion the listing reports {VLAN_COUNT} VLANs, got \
             {}",
            before.len()
        );
        let held = subnets_in_ec2(&router);
        let mut provisioned: Vec<String> = Vec::new();
        for vlan in &before {
            let function = vlan["functionName"].as_str().unwrap_or("<none>");
            let subnet_id = vlan["subnetId"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: the {function} VLAN must name its subnet, got {vlan}")
            });
            assert!(
                held.iter().any(|subnet| subnet == subnet_id),
                "case {case:?}: the {function} VLAN names {subnet_id}, which Amazon EC2 must \
                 hold, got {held:?}"
            );
            assert!(
                vlan["availabilityZone"].as_str().is_some(),
                "case {case:?}: the {function} VLAN must report the zone of {subnet_id}, got \
                 {vlan}"
            );
            provisioned.push(subnet_id.to_string());
        }

        accept_deletion(&router, case, &environment).await;

        // The accepting call released every one of those subnets from the other store...
        let left = subnets_in_ec2(&router);
        for subnet_id in &provisioned {
            assert!(
                !left.iter().any(|subnet| subnet == subnet_id),
                "case {case:?}: the accepted deletion must release {subnet_id} from Amazon \
                 EC2, got {left:?}"
            );
        }

        // ...so for the whole window the deletion is not yet due in, the page names none
        // of them, while it goes on reporting what each VLAN itself is.
        let during = listed_vlans(&router, case, &environment, page_size).await;
        assert_eq!(
            during.len(),
            VLAN_COUNT,
            "case {case:?}: the deleting environment still reports {VLAN_COUNT} VLANs, got {}",
            during.len()
        );
        assert_eq!(
            functions_and_tags(&during),
            functions_and_tags(&before),
            "case {case:?}: the same ten VLANs must be reported, got {during:?}"
        );
        for vlan in &during {
            let function = vlan["functionName"].as_str().unwrap_or("<none>");
            assert_eq!(
                vlan["vlanState"],
                json!("DELETING"),
                "case {case:?}: the {function} VLAN goes with the environment, got {}",
                vlan["vlanState"]
            );
            assert_eq!(
                vlan["subnetId"],
                Value::Null,
                "case {case:?}: the {function} VLAN must name no subnet the deletion \
                 released, got {vlan}"
            );
            assert_eq!(
                vlan["availabilityZone"],
                Value::Null,
                "case {case:?}: the {function} VLAN must report no zone of a subnet that is \
                 gone, got {vlan}"
            );
            // What the VLAN IS is still reported: the deletion took its subnet, not the
            // record of the VLAN.
            assert!(
                vlan["vlanId"].as_i64().is_some() && vlan["cidr"].as_str().is_some(),
                "case {case:?}: the {function} VLAN must still report its tag and block, got \
                 {vlan}"
            );
            assert!(
                vlan["isPublic"].as_bool().is_some(),
                "case {case:?}: the {function} VLAN must still report whether it is public, \
                 got {vlan}"
            );
        }

        // And the deletion the clock owed comes due, so the next row starts from a store
        // holding nothing in flight.
        settle(&router);
    }
}

#[tokio::test]
async fn reading_the_window_leaves_both_stores_as_the_deletion_left_them() {
    // A list is a read: repeating it inside the window answers the same page, and neither
    // store moves under it — the released subnets stay released and the VLANs stay
    // DELETING, naming no subnet.
    let router = emulator();
    let environment = create_settled(&router, Some("vlan-subnet-window-read-only")).await;
    let case = "repeated reads in the deleting window";

    let before = listed_vlans(&router, case, &environment, None).await;
    let provisioned: Vec<String> = before
        .iter()
        .filter_map(|vlan| vlan["subnetId"].as_str().map(str::to_string))
        .collect();
    assert_eq!(
        provisioned.len(),
        VLAN_COUNT,
        "case {case:?}: before the deletion every VLAN names its subnet, got {provisioned:?}"
    );

    accept_deletion(&router, case, &environment).await;

    let first = listed_vlans(&router, case, &environment, None).await;
    for attempt in 1..3 {
        let again = listed_vlans(&router, case, &environment, None).await;
        assert_eq!(
            again, first,
            "case {case:?}: read {attempt} must answer the page the first read did, got \
             {again:?}"
        );
        let left = subnets_in_ec2(&router);
        for subnet_id in &provisioned {
            assert!(
                !left.iter().any(|subnet| subnet == subnet_id),
                "case {case:?}: read {attempt} must leave {subnet_id} released from Amazon \
                 EC2, got {left:?}"
            );
        }
    }
    for vlan in &first {
        let function = vlan["functionName"].as_str().unwrap_or("<none>");
        assert_eq!(
            vlan["subnetId"],
            Value::Null,
            "case {case:?}: the {function} VLAN must name no released subnet, got {vlan}"
        );
    }
}
