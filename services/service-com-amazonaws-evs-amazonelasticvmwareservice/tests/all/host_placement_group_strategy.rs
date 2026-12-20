// SPDX-License-Identifier: CC0-1.0

//! WHICH placement group a host may be launched into, over awsJson1_0 and ec2Query.
//!
//! THE RULE under test: a `placementGroupId` a host names is a placement group of the
//! account's own Amazon EC2 store whose STRATEGY is one the parameter takes — "You can use
//! the `placementGroupId` parameter to specify a cluster or partition placement group to
//! launch EC2 instances into" (`CreateEnvironmentHost` doc). The member's modelled
//! `^pg-[a-f0-9]{8}([a-f0-9]{9})?$` states the SHAPE of a placement group id; that sentence
//! states its DOMAIN, so a group the account really holds but that is of any other strategy
//! Amazon EC2 mints is refused with the operation's `ValidationException`, whose `fieldList`
//! names the member that named it, and nothing is stored and no instance launched.
//!
//! The table spans the strategies a group can HAVE: one row per member of the modelled
//! `PlacementStrategy` catalog, read from Amazon EC2's own generated catalog
//! (`smithy_query(query="shape", shape="PlacementStrategy")` on the Amazon EC2 model) rather
//! than written here, so a strategy added to it becomes a row of this test; plus a row for
//! an id the account holds no group under at all, the other half of the same precondition.
//!
//! Both services are mounted on ONE shared engine and every call goes over the wire a client
//! makes it on, so each group a row names is minted by Amazon EC2's own
//! `CreatePlacementGroup`, exactly as a caller would mint one, and the instances the
//! accepted hosts run are counted through Amazon EC2's own `DescribeInstances`.

use serde_json::{json, Value};
use service_com_amazonaws_ec2_amazonec2::ops::types::PLACEMENT_STRATEGY_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use crate::create_environment_validation::environment_count;
use crate::environment_lifecycle::{
    call, error_type, poll_environment_created, vlans_with_prefix, HOST_KEY_PAIR_NAME, REGION,
    SERVICE_ACCESS_SUBNET_CIDR, VPC_CIDR, ZONE,
};
use crate::vlan_subnet_propagation::{call_ec2, element, elements, emulator as evs_with_ec2};

/// The VLAN subnet prefix length every environment below is created with: a /24 leaves room
/// for every host a row adds.
const VLAN_PREFIX_LEN: u8 = 24;

/// The EC2 bare metal instance type every host below runs on.
const INSTANCE_TYPE: &str = "i4i.metal";

/// A VCF version Amazon EVS installs, so the environment takes hosts.
const INSTALLED_VERSION: &str = "VCF-5.2.1";

/// The placement group strategies the parameter TAKES: "a cluster or partition placement
/// group" (`CreateEnvironmentHost` doc). Written from that sentence, not read from the
/// crate, so this table judges the service rather than agreeing with it.
const TAKEN_STRATEGIES: [&str; 2] = ["cluster", "partition"];

/// A VPC and a subnet inside it, minted through Amazon EC2's own `CreateVpc` and
/// `CreateSubnet`, as `CreateEnvironment` requires.
async fn fresh_network(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let (status, xml) = call_ec2(router, REGION, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVpc expected HTTP 200, got {status} {xml}"
    );
    let vpc_id =
        element(&xml, "vpcId").unwrap_or_else(|| panic!("case {case:?}: no vpcId in {xml}"));
    let (status, xml) = call_ec2(
        router,
        REGION,
        "CreateSubnet",
        &[
            ("VpcId", &vpc_id),
            ("CidrBlock", SERVICE_ACCESS_SUBNET_CIDR),
            ("AvailabilityZone", ZONE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSubnet expected HTTP 200, got {status} {xml}"
    );
    let subnet_id =
        element(&xml, "subnetId").unwrap_or_else(|| panic!("case {case:?}: no subnetId in {xml}"));
    (vpc_id, subnet_id)
}

/// The SSH key pair every host below names, in the account's own Amazon EC2 key pair store.
async fn key_pair(router: &MultiServiceRouter, case: &str) {
    let (status, xml) = call_ec2(
        router,
        REGION,
        "CreateKeyPair",
        &[("KeyName", HOST_KEY_PAIR_NAME)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKeyPair expected HTTP 200, got {status} {xml}"
    );
}

/// A placement group of `strategy` the account really holds, minted by Amazon EC2's own
/// `CreatePlacementGroup`, and its `GroupId`.
async fn placement_group(router: &MultiServiceRouter, case: &str, strategy: &str) -> String {
    let group_name = format!("evs-{strategy}");
    let (status, xml) = call_ec2(
        router,
        REGION,
        "CreatePlacementGroup",
        &[("GroupName", group_name.as_str()), ("Strategy", strategy)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreatePlacementGroup {strategy:?} expected HTTP 200, got {status} {xml}"
    );
    element(&xml, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: no groupId for {strategy:?} in {xml}"))
}

/// Every instance id the account's own Amazon EC2 store reports, in order.
async fn instance_ids(router: &MultiServiceRouter) -> Vec<String> {
    let (status, xml) = call_ec2(router, REGION, "DescribeInstances", &[]).await;
    assert_eq!(
        status, 200,
        "DescribeInstances expected HTTP 200, got {status} {xml}"
    );
    let mut ids = elements(&xml, "instanceId");
    ids.sort();
    ids
}

/// Every host of the environment, as `ListEnvironmentHosts` reports them.
async fn listed_hosts(router: &MultiServiceRouter, case: &str, environment_id: &str) -> Vec<Value> {
    let (status, body) = call(
        router,
        "ListEnvironmentHosts",
        &json!({ "environmentId": environment_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListEnvironmentHosts expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );
    body["environmentHosts"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentHosts in {body}"))
        .clone()
}

/// An environment of the installed VCF version, past the deployment the clock owes it, so a
/// host can be added to it.
async fn deployed_environment(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (vpc_id, subnet_id) = fresh_network(router, case).await;
    let request = json!({
        "environmentName": name,
        "vpcId": vpc_id,
        "serviceAccessSubnetId": subnet_id,
        "vcfVersion": INSTALLED_VERSION,
        "termsAccepted": true,
        "initialVlans": vlans_with_prefix(VLAN_PREFIX_LEN),
    });
    let (status, body) = call(router, "CreateEnvironment", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateEnvironment expected HTTP 200, got {status} ({}) {body}",
        error_type(&body)
    );
    let environment_id = body["environment"]["environmentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {body}"))
        .to_string();
    poll_environment_created(router, case, &environment_id).await;
    environment_id
}

/// Assert one refusal of the domain rule: HTTP 400, a `ValidationException`, and one
/// `fieldList` entry per member that named a group the host cannot be placed in — each
/// stating the id the request gave, which is the only variable part of the clause.
fn assert_refusal(case: &str, status: u16, body: &Value, members: &[&str], group_id: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} ({}) {body}",
        error_type(body)
    );
    assert_eq!(
        error_type(body),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {body}"
    );
    let entries = body["fieldList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no fieldList in {body}"));
    let named: Vec<&str> = entries
        .iter()
        .filter_map(|entry| entry["name"].as_str())
        .collect();
    assert_eq!(
        named, members,
        "case {case:?}: expected one fieldList entry per member that named the group \
         ({members:?}), got {named:?} in {body}"
    );
    for entry in entries {
        let message = entry["message"].as_str().unwrap_or_default();
        assert!(
            message.contains(group_id),
            "case {case:?}: the clause must name the id the request gave ({group_id:?}), got \
             {message:?}"
        );
    }
}

/// One `HostInfoForCreate`, as a request names one.
fn host_request(host_name: &str, placement_group_id: &str) -> Value {
    json!({
        "hostName": host_name,
        "keyName": HOST_KEY_PAIR_NAME,
        "instanceType": INSTANCE_TYPE,
        "placementGroupId": placement_group_id,
    })
}

/// RULE: `CreateEnvironmentHost` places a host only in a placement group whose strategy the
/// `placementGroupId` parameter takes — a cluster or a partition placement group.
#[tokio::test]
async fn a_host_is_placed_only_in_a_placement_group_of_a_taken_strategy() {
    let case = "placement group strategies";
    let router = evs_with_ec2();
    key_pair(&router, case).await;
    let environment_id = deployed_environment(&router, case, "placement-group-strategy").await;

    // (the case, the id the host names, whether the request is served).
    let mut rows: Vec<(String, String, bool)> = Vec::new();
    for strategy in PLACEMENT_STRATEGY_VALUES {
        let group_id = placement_group(&router, case, strategy).await;
        rows.push((
            format!("a {strategy} placement group the account holds"),
            group_id,
            TAKEN_STRATEGIES.contains(strategy),
        ));
    }
    // The other half of the same precondition: an id of the member's long form that the
    // account holds no group under at all.
    rows.push((
        "a placement group id the account holds no group under".to_string(),
        "pg-0123456789abcdef0".to_string(),
        false,
    ));
    assert!(
        rows.iter().any(|(_, _, served)| *served) && rows.iter().any(|(_, _, served)| !*served),
        "the table must span both sides of the rule, got {rows:?}"
    );

    for (index, (case, group_id, served)) in rows.iter().enumerate() {
        let host_name = format!("esx-{index}");
        let host = host_request(&host_name, group_id);
        let instances_before = instance_ids(&router).await;
        let hosts_before = listed_hosts(&router, case, &environment_id).await.len();
        let (status, body) = call(
            &router,
            "CreateEnvironmentHost",
            &json!({ "environmentId": environment_id, "host": host }),
        )
        .await;

        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} ({}) {body}",
                error_type(&body)
            );
            assert_eq!(
                body["host"]["placementGroupId"],
                json!(group_id),
                "case {case:?}: CreateEnvironmentHost placementGroupId: expected {group_id:?}, \
                 got {}",
                body["host"]["placementGroupId"]
            );
            // The placement is really applied: the host reads back carrying it, and the
            // account runs one more EC2 instance for it.
            let listed = listed_hosts(&router, case, &environment_id).await;
            assert_eq!(
                listed.len(),
                hosts_before + 1,
                "case {case:?}: expected one more stored host, got {listed:?}"
            );
            let stored = listed
                .iter()
                .find(|stored| stored["hostName"] == json!(host_name))
                .unwrap_or_else(|| panic!("case {case:?}: {host_name} is not reported in {listed:?}"));
            assert_eq!(
                stored["placementGroupId"],
                json!(group_id),
                "case {case:?}: ListEnvironmentHosts placementGroupId: expected {group_id:?}, \
                 got {}",
                stored["placementGroupId"]
            );
            let instances_after = instance_ids(&router).await;
            assert_eq!(
                instances_after.len(),
                instances_before.len() + 1,
                "case {case:?}: expected one more EC2 instance, got {instances_after:?} after \
                 {instances_before:?}"
            );
        } else {
            assert_refusal(case, status, &body, &["host.placementGroupId"], group_id);
            let listed = listed_hosts(&router, case, &environment_id).await;
            assert_eq!(
                listed.len(),
                hosts_before,
                "case {case:?}: a refused request must store no host, got {listed:?}"
            );
            assert_eq!(
                instance_ids(&router).await,
                instances_before,
                "case {case:?}: a refused request must launch no instance"
            );
        }
    }
}

/// RULE (the same one, at the other create path): the `placementGroupId` of a
/// `CreateEnvironment` `hosts` entry is judged by the same domain, and the refusal names the
/// entry that named the group.
///
/// One row per member of the modelled `PlacementStrategy` catalog, each on its own store, so
/// a refused create can be shown to have created nothing at all.
#[tokio::test]
async fn an_environment_places_its_hosts_only_in_a_group_of_a_taken_strategy() {
    for strategy in PLACEMENT_STRATEGY_VALUES {
        let case = format!("hosts entries naming a {strategy} placement group");
        let case = case.as_str();
        let served = TAKEN_STRATEGIES.contains(strategy);
        let router = evs_with_ec2();
        key_pair(&router, case).await;
        let (vpc_id, subnet_id) = fresh_network(&router, case).await;
        let group_id = placement_group(&router, case, strategy).await;
        // Entries 0 and 2 name the group; the other two name no placement member at all, so
        // the request uses ONE placement mechanism either way
        // (`tests/all/create_environment_placement_mechanism_scope.rs` owns that rule).
        let hosts: Vec<Value> = (0..4)
            .map(|index| {
                let host_name = format!("esx-{index}");
                if index % 2 == 0 {
                    host_request(&host_name, &group_id)
                } else {
                    json!({
                        "hostName": host_name,
                        "keyName": HOST_KEY_PAIR_NAME,
                        "instanceType": INSTANCE_TYPE,
                    })
                }
            })
            .collect();
        let request = json!({
            "environmentName": "placement-group-strategy-hosts",
            "vpcId": vpc_id,
            "serviceAccessSubnetId": subnet_id,
            "vcfVersion": INSTALLED_VERSION,
            "termsAccepted": true,
            "initialVlans": vlans_with_prefix(VLAN_PREFIX_LEN),
            "hosts": Value::Array(hosts),
        });
        let (status, body) = call(&router, "CreateEnvironment", &request).await;

        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} ({}) {body}",
                error_type(&body)
            );
            let environment_id = body["environment"]["environmentId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {body}"))
                .to_string();
            poll_environment_created(&router, case, &environment_id).await;
            let listed = listed_hosts(&router, case, &environment_id).await;
            assert_eq!(
                listed.len(),
                4,
                "case {case:?}: expected the environment to hold four hosts, got {listed:?}"
            );
            for host in &listed {
                let expected = if host["hostName"] == json!("esx-0") || host["hostName"] == json!("esx-2")
                {
                    json!(group_id)
                } else {
                    Value::Null
                };
                assert_eq!(
                    host["placementGroupId"], expected,
                    "case {case:?}: host {}: placementGroupId: expected {expected}, got {}",
                    host["hostName"], host["placementGroupId"]
                );
            }
        } else {
            assert_refusal(
                case,
                status,
                &body,
                &["hosts[0].placementGroupId", "hosts[2].placementGroupId"],
                &group_id,
            );
            assert_eq!(
                environment_count(&router).await,
                0,
                "case {case:?}: a refused create must store no environment"
            );
        }
    }
}
