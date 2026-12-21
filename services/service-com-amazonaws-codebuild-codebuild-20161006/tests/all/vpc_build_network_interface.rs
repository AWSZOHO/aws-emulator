// SPDX-License-Identifier: CC0-1.0

//! The elastic network interface a build of a VPC-configured project RUNS ON.
//!
//! RULE under test: **a build of a project whose `vpcConfig` names subnets runs inside that
//! VPC on an elastic network interface of one of those subnets, so the build reports that
//! interface — `Build$networkInterface` with the subnet it sits in and the interface's own id —
//! and the interface is one Amazon EC2 itself holds in that subnet, carrying the security
//! groups the configuration names, until the build has finished and it is released. A build of
//! a project that carries no `vpcConfig` runs in no VPC and reports no interface at all.**
//!
//! The grounds. `Project$vpcConfig` "enables CodeBuild to access resources in an Amazon VPC",
//! `VpcConfig$subnets` is "a list of one or more subnet IDs in your Amazon VPC" and
//! `$securityGroupIds` "a list of one or more security groups IDs in your Amazon VPC"; the
//! record a build reports it through is `Build$networkInterface` ->
//! `NetworkInterface` — "Describes a network interface" — whose `subnetId` is "the ID of the
//! subnet" and whose `networkInterfaceId` is "the ID of the network interface". An interface is
//! an Amazon VPC resource, so the id the build reports has to be one Amazon EC2's own
//! `DescribeNetworkInterfaces` resolves; Amazon EC2's rule for what holds a security group is
//! `DeleteSecurityGroup`'s, so an interface that outlived its build would keep the groups the
//! project named undeletable.
//!
//! The rows differ along what the rule generalises over: how many subnets the configuration
//! names (one, two), how many security groups it names (one, two), and whether the project is
//! VPC-configured at all. The second test varies the COUNT of builds: two builds of one
//! VPC-configured project in flight at once each run on their own interface.
//!
//! Everything is driven through the real operations: the network is built with Amazon EC2's own
//! API, the build is started and read through CodeBuild's, and what is asserted about the
//! interface is what Amazon EC2 answers. Every wait is a poll for the CONDITION under a
//! generous deadline, never a sleep for a fixed time.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    create_project, poll_build_until, read_until_complete, source_taking, start_build, REGION,
};

/// The Amazon EC2 API version an `ec2Query` body carries.
const EC2_API_VERSION: &str = "2016-11-15";

/// The Availability Zone every subnet below is created in — one of [`REGION`]'s, so the
/// interfaces created in it belong to the Region the CodeBuild calls are signed for.
const ZONE: &str = "us-west-2a";

/// How long the commands of a build below state they take, which is how long the build is still
/// RUNNING when the suite looks at it: a build's commands are performed in process and spend
/// none of the host's clock, so the time a build takes is the time they state they take.
const COMMAND_SECONDS: u32 = 2;

/// One emulator carrying Amazon EC2 and CodeBuild over ONE shared engine — exactly as the
/// assembled emulator mounts them, because the interface a build runs on is Amazon VPC's record
/// and the build that reports it is CodeBuild's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// One value, percent-encoded for the form body an `ec2Query` call carries — a CIDR block
/// carries a `/`, which is not an unreserved character.
fn form_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// One `ec2Query` call, answered with the HTTP status and the XML body.
async fn ec2_answered(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDCODEBUILDTEST/20260101/{REGION}/ec2/\
                 aws4_request, SignedHeaders=host;x-amz-date, Signature=0f0f"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed ec2Query request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One `ec2Query` call that has to succeed, answered with its XML body.
async fn ec2(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, payload) = ec2_answered(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected EC2 {action} to answer 200, got {status} with {payload}"
    );
    payload
}

/// The text of the FIRST `<name>` element of an XML body, or `None` for a body carrying none.
fn xml_element(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].to_string())
}

/// EVERY `<name>` element of an XML body, in the order it carries them.
fn xml_elements(xml: &str, name: &str) -> Vec<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let from = start + open.len();
        let Some(end) = rest[from..].find(&close) else {
            break;
        };
        found.push(rest[from..from + end].to_string());
        rest = &rest[from + end + close.len()..];
    }
    found
}

/// The text of the FIRST `<name>` element, which must be there.
fn element(xml: &str, name: &str, case: &str) -> String {
    xml_element(xml, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {xml}"))
}

/// The network one row's build runs in, built through Amazon EC2's own API so every id the row
/// asserts against is one Amazon EC2 minted.
struct Network {
    /// The VPC the subnets belong to.
    vpc: String,
    /// The subnets the project's `vpcConfig` names, in that order.
    subnets: Vec<String>,
    /// The security groups it names.
    groups: Vec<String>,
}

/// Build that network: one VPC, `subnet_cidrs.len()` subnets of it and `groups` security
/// groups in it.
async fn seed_network(
    router: &MultiServiceRouter,
    case: &str,
    label: &str,
    vpc_cidr: &str,
    subnet_cidrs: &[&str],
    groups: usize,
) -> Network {
    let vpc = element(
        &ec2(router, case, "CreateVpc", &[("CidrBlock", vpc_cidr)]).await,
        "vpcId",
        case,
    );
    let mut subnets = Vec::new();
    for cidr in subnet_cidrs {
        subnets.push(element(
            &ec2(
                router,
                case,
                "CreateSubnet",
                &[
                    ("VpcId", vpc.as_str()),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", ZONE),
                ],
            )
            .await,
            "subnetId",
            case,
        ));
    }
    let mut created = Vec::new();
    for index in 0..groups {
        let name = format!("{label}-group-{index}");
        created.push(element(
            &ec2(
                router,
                case,
                "CreateSecurityGroup",
                &[
                    ("GroupName", name.as_str()),
                    ("GroupDescription", "the group the build runs in"),
                    ("VpcId", vpc.as_str()),
                ],
            )
            .await,
            "groupId",
            case,
        ));
    }
    Network {
        vpc,
        subnets,
        groups: created,
    }
}

/// What Amazon EC2 answers `DescribeNetworkInterfaces` for the one interface `id`: the XML of
/// the whole answer, which carries no interface at all once the interface is gone.
async fn described_interface(router: &MultiServiceRouter, case: &str, id: &str) -> String {
    ec2(
        router,
        case,
        "DescribeNetworkInterfaces",
        &[
            ("Filter.1.Name", "network-interface-id"),
            ("Filter.1.Value.1", id),
        ],
    )
    .await
}

/// Every interface Amazon EC2 holds in the subnet `subnet`, as that service reports its own
/// inventory.
async fn interfaces_in_subnet(router: &MultiServiceRouter, case: &str, subnet: &str) -> Vec<String> {
    let described = ec2(
        router,
        case,
        "DescribeNetworkInterfaces",
        &[("Filter.1.Name", "subnet-id"), ("Filter.1.Value.1", subnet)],
    )
    .await;
    xml_elements(&described, "networkInterfaceId")
}

/// The `networkInterface` a build reports, as the pair of its two members — `None` for a build
/// reporting none at all.
fn reported_interface(build: &Value) -> Option<(String, String)> {
    let interface = build.get("networkInterface")?;
    Some((
        interface["subnetId"].as_str()?.to_string(),
        interface["networkInterfaceId"].as_str()?.to_string(),
    ))
}

/// `CreateProject` members for a project whose commands state they take [`COMMAND_SECONDS`]
/// seconds, with `vpc_config` merged in when the row is VPC-configured.
fn project_members(vpc_config: Option<Value>) -> Value {
    let mut extra = json!({"source": source_taking(COMMAND_SECONDS)});
    if let (Value::Object(target), Some(configuration)) = (&mut extra, vpc_config) {
        target.insert("vpcConfig".to_string(), configuration);
    }
    extra
}

/// One row: the case, the network it runs in and whether its project is VPC-configured.
struct Row {
    case: &'static str,
    /// A label and the CIDR blocks the row's own VPC and subnets take, so no two rows share a
    /// network.
    label: &'static str,
    vpc_cidr: &'static str,
    subnet_cidrs: &'static [&'static str],
    /// How many security groups the configuration names.
    groups: usize,
    /// Whether the project carries a `vpcConfig` at all.
    vpc_configured: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a project whose vpcConfig names one subnet and one security group",
        label: "eni-one",
        vpc_cidr: "10.90.0.0/16",
        subnet_cidrs: &["10.90.1.0/24"],
        groups: 1,
        vpc_configured: true,
    },
    Row {
        case: "a project whose vpcConfig names two subnets and two security groups",
        label: "eni-two",
        vpc_cidr: "10.91.0.0/16",
        subnet_cidrs: &["10.91.1.0/24", "10.91.2.0/24"],
        groups: 2,
        vpc_configured: true,
    },
    Row {
        case: "a project that carries no vpcConfig",
        label: "eni-none",
        vpc_cidr: "10.92.0.0/16",
        subnet_cidrs: &["10.92.1.0/24"],
        groups: 1,
        vpc_configured: false,
    },
];

/// RULE: a build of a VPC-configured project reports the interface of one of its subnets that
/// it runs on, that interface is one Amazon EC2 holds in that subnet with the project's
/// security groups while the build runs, and it is released once the build has finished — and a
/// build of a project with no `vpcConfig` reports no interface at all.
#[tokio::test]
async fn a_vpc_build_runs_on_an_interface_of_one_of_its_subnets() {
    let router = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let network = seed_network(
            &router,
            case,
            row.label,
            row.vpc_cidr,
            row.subnet_cidrs,
            row.groups,
        )
        .await;
        let configuration = row.vpc_configured.then(|| {
            json!({
                "vpcId": network.vpc,
                "subnets": network.subnets,
                "securityGroupIds": network.groups,
            })
        });
        let project = format!("vpc-eni-proj-{index}");
        create_project(&router, &project, project_members(configuration)).await;
        let started = start_build(&router, json!({"projectName": project})).await;
        let id = started["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the start must report a build id"))
            .to_string();

        if !row.vpc_configured {
            // A build that runs in no VPC reports no interface, at every point of its life,
            // and leaves Amazon VPC holding none in the subnets nothing pointed it at.
            let settled = read_until_complete(&router, &id).await;
            assert!(
                settled.get("networkInterface").is_none(),
                "case {case:?}: expected no networkInterface on a build of a project with no \
                 vpcConfig, got {settled}"
            );
            for subnet in &network.subnets {
                let held = interfaces_in_subnet(&router, case, subnet).await;
                assert!(
                    held.is_empty(),
                    "case {case:?}: expected Amazon EC2 to hold no interface in {subnet}, got \
                     {held:?}"
                );
            }
            continue;
        }

        // WHILE the build runs: the interface it was provisioned with is on its record, in one
        // of the subnets the configuration names.
        let running = poll_build_until(
            &router,
            &id,
            case,
            "the running build to report the interface it runs on",
            |build| reported_interface(build).is_some(),
        )
        .await;
        let (subnet_id, interface_id) = reported_interface(&running).unwrap_or_else(|| {
            panic!("case {case:?}: the running build must report an interface, got {running}")
        });
        assert!(
            network.subnets.contains(&subnet_id),
            "case {case:?}: expected the interface to sit in one of {:?}, got {subnet_id:?}",
            network.subnets
        );

        // And Amazon EC2 RESOLVES that id, in that subnet, in the build's VPC, held by
        // CodeBuild and governed by the groups the configuration named.
        let described = described_interface(&router, case, &interface_id).await;
        assert_eq!(
            xml_element(&described, "subnetId"),
            Some(subnet_id.clone()),
            "case {case:?}: expected Amazon EC2 to hold {interface_id} in {subnet_id}, got \
             {described}"
        );
        assert_eq!(
            xml_element(&described, "vpcId"),
            Some(network.vpc.clone()),
            "case {case:?}: expected the interface in the project's VPC, got {described}"
        );
        // That the interface is HELD by CodeBuild — "in-use", and managed by AWS rather than by
        // the account — is asked of Amazon EC2 through its own filters, so the answer is that
        // service's reading of its record and not this suite's reading of an element.
        let held_by_the_service = ec2(
            &router,
            case,
            "DescribeNetworkInterfaces",
            &[
                ("Filter.1.Name", "network-interface-id"),
                ("Filter.1.Value.1", interface_id.as_str()),
                ("Filter.2.Name", "status"),
                ("Filter.2.Value.1", "in-use"),
                ("Filter.3.Name", "requester-managed"),
                ("Filter.3.Value.1", "true"),
            ],
        )
        .await;
        assert_eq!(
            xml_elements(&held_by_the_service, "networkInterfaceId"),
            vec![interface_id.clone()],
            "case {case:?}: expected the interface the build runs on to be in use and managed \
             by the service, got {held_by_the_service}"
        );
        let mut governed = xml_elements(&described, "groupId");
        governed.sort();
        let mut named = network.groups.clone();
        named.sort();
        assert_eq!(
            governed, named,
            "case {case:?}: expected the interface to carry the groups the configuration named, \
             got {described}"
        );
        let in_subnet = interfaces_in_subnet(&router, case, &subnet_id).await;
        assert_eq!(
            in_subnet,
            vec![interface_id.clone()],
            "case {case:?}: expected Amazon EC2's inventory of {subnet_id} to be the build's \
             one interface, got {in_subnet:?}"
        );

        // Once the build has FINISHED it still reports where it ran — the record of a finished
        // build is what a client auditing it reads …
        let settled = read_until_complete(&router, &id).await;
        assert_eq!(
            reported_interface(&settled),
            Some((subnet_id.clone(), interface_id.clone())),
            "case {case:?}: expected the finished build to go on reporting the interface it ran \
             on, got {settled}"
        );

        // … and the interface itself is gone: a client that polled the build until it reported
        // itself complete and then takes its network down finds the subnet holding nothing of
        // that build, which is the teardown order AWS documents for a VPC-connected project. No
        // further CodeBuild call is needed for it — the build that has ended runs nothing in the
        // VPC any more.
        let left_behind = interfaces_in_subnet(&router, case, &subnet_id).await;
        assert!(
            left_behind.is_empty(),
            "case {case:?}: expected the interface of the finished build to be released, \
             {subnet_id} still holds {left_behind:?}"
        );
        // And the security group the build ran under can be taken down, which is what an
        // interface outliving its build would prevent.
        for group in &network.groups {
            let (status, answered) =
                ec2_answered(&router, "DeleteSecurityGroup", &[("GroupId", group.as_str())]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the group {group} the finished build ran under to be \
                 deletable, got {status} with {answered}"
            );
        }
    }
}

/// RULE (the same one, over the COUNT of builds): two builds of one VPC-configured project that
/// are in flight at once each run on their OWN interface of the configured subnet — one build's
/// interface is never reported by another.
#[tokio::test]
async fn two_builds_in_flight_each_run_on_their_own_interface() {
    let case = "two builds of one VPC-configured project in flight at once";
    let router = emulator();
    let network = seed_network(
        &router,
        case,
        "eni-pair",
        "10.93.0.0/16",
        &["10.93.1.0/24"],
        1,
    )
    .await;
    let project = "vpc-eni-pair-proj";
    create_project(
        &router,
        project,
        project_members(Some(json!({
            "vpcId": network.vpc,
            "subnets": network.subnets,
            "securityGroupIds": network.groups,
        }))),
    )
    .await;

    let mut reported: Vec<(String, String)> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    for _ in 0..2 {
        let started = start_build(&router, json!({"projectName": project})).await;
        ids.push(
            started["id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the start must report a build id"))
                .to_string(),
        );
    }
    for id in &ids {
        let running = poll_build_until(
            &router,
            id,
            case,
            "the running build to report the interface it runs on",
            |build| reported_interface(build).is_some(),
        )
        .await;
        reported.push(reported_interface(&running).unwrap_or_else(|| {
            panic!("case {case:?}: the running build must report an interface, got {running}")
        }));
    }

    let subnet = network.subnets.first().cloned().unwrap_or_default();
    let interfaces: Vec<String> = reported
        .iter()
        .map(|(reported_subnet, interface)| {
            assert_eq!(
                reported_subnet, &subnet,
                "case {case:?}: expected both interfaces in {subnet}, got {reported_subnet}"
            );
            interface.clone()
        })
        .collect();
    assert_ne!(
        interfaces[0], interfaces[1],
        "case {case:?}: expected each build to run on its own interface, got {interfaces:?}"
    );

    // Amazon EC2 holds both of them, each with its own private address out of the subnet's
    // range: two builds inside one VPC are not one interface reported twice.
    let mut held = interfaces_in_subnet(&router, case, &subnet).await;
    held.sort();
    let mut expected = interfaces.clone();
    expected.sort();
    assert_eq!(
        held, expected,
        "case {case:?}: expected Amazon EC2 to hold both interfaces in {subnet}, got {held:?}"
    );
    let mut addresses: Vec<String> = Vec::new();
    for interface in &interfaces {
        let described = described_interface(&router, case, interface).await;
        addresses.push(element(&described, "privateIpAddress", case));
    }
    assert_ne!(
        addresses[0], addresses[1],
        "case {case:?}: expected each interface to hold its own address, got {addresses:?}"
    );
}
