// SPDX-License-Identifier: CC0-1.0

//! WHEN an Application Load Balancer sends a request to a target group's UNHEALTHY targets
//! beside the healthy ones it holds — the requirement the group's own attribute collection
//! states.
//!
//! RULE: **a `forward` sends the request to the registrations the target group HOLDS: to the
//! ones whose reported health admits traffic while the group holds as many of those as its own
//! `target_group_health.unhealthy_state_routing.*` collection requires, and to every target it
//! holds — the ones its checks rejected included — while it holds fewer.** The two members
//! state that requirement, each over the group's own registrations:
//! `target_group_health.unhealthy_state_routing.minimum_healthy_targets.count` is "[t]he minimum
//! number of targets that must be healthy. If the number of healthy targets is below this value,
//! send traffic to all targets, including unhealthy targets", defaulting to one, and
//! `...minimum_healthy_targets.percentage` is the same requirement as a SHARE of them, "`off` or
//! an integer from 1 to 100", defaulting to `off`. Both are read through the group's own
//! collection, so what the load balancer performs is what `DescribeTargetGroupAttributes`
//! reports: the value a caller wrote, else the value the attribute defaults to.
//!
//! A group whose targets are ALL unhealthy is the case the default requirement of one names, and
//! that case — with the load balancer's own `503` for a group holding no target at all, and the
//! `unhealthy`/`Target.ResponseCodeMismatch` verdict a rejected answer earns — is pinned by
//! [`crate::alb_fail_open_and_response_code_mismatch`]. What this suite varies is the
//! REQUIREMENT: the rows differ along which member states it and the value it is stated at (none
//! written at all, the count written at its own default and above it, the share written `off`,
//! a share the group meets and one it does not), each over ONE deployment holding one target
//! whose checks pass and one whose checks are rejected — so what changes between rows is only
//! what the group asks for.
//!
//! WHICH target answered is read off the answer's own body: each instance's guest serves a
//! document of its own, so a client reading the load balancer's answer tells the two apart
//! without asking either service. Everything is created through the two services' own APIs — EC2
//! is mounted beside this one on the suite's own engine, so the network, the security group and
//! the instances are the records EC2's own readers answer with, and each instance's web server
//! is the one its own user data installed and started. The requests to the load balancer carry
//! no AWS credential, exactly as a client of the published `DNSName` sends them.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use base64::Engine as _;
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::send;
use crate::provisioning_loop::{action, call, first_text, health_block, members, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2, reported};

/// How long a leg waits for a clock-owed move — an instance's to `running`, a load balancer's to
/// `active`, a registration's to the verdict its checks reach — and how often it looks.
/// Generous on purpose: the deadline is only here so a failure is a failure rather than a hang,
/// and every wait looks for its CONDITION.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// An AMI id the launches name; nothing here asserts anything about the image.
const AMI: &str = "ami-0123456789abcdef0";

/// The network the rows run in: one VPC and two subnets of it in different zones, which is what
/// an Application Load Balancer is placed across.
const VPC_CIDR: &str = "10.71.0.0/16";
const SUBNETS: [(&str, &str); 2] = [("10.71.1.0/24", "us-west-2a"), ("10.71.2.0/24", "us-west-2b")];

/// The two addresses the instances are launched at, which are the targets every row's group
/// holds, and the port their servers listen on.
const PASSING_ADDRESS: &str = "10.71.1.10";
const REJECTED_ADDRESS: &str = "10.71.1.11";
const TRAFFIC_PORT: i32 = 80;

/// The document each instance's own program writes at its root, so the body of an answer names
/// which target produced it.
const PASSING_MARKER: &str = "answered-by-the-checked-target";
const REJECTED_MARKER: &str = "answered-by-the-rejected-target";

/// The path the health checks request, which only one of the two instances holds a document at —
/// so one target's checks pass and the other's are answered with the status its root has nothing
/// at.
const CHECKED_PATH: &str = "/health.txt";

/// The path the client requests, which both instances hold a document at: what the load balancer
/// answers is the target's own, whichever of them it sent the request to.
const SERVED_PATH: &str = "/";

/// The status a static server answers a document it holds with, which is what a client reading
/// either target gets.
const SERVED_STATUS: u16 = 200;

/// The `TargetHealth$State` values this suite waits for.
const HEALTHY: &str = "healthy";
const UNHEALTHY: &str = "unhealthy";

/// The health-check cadence every group below is created with: a verdict takes a run of
/// consecutive checks, so a suite that waits for one asks for the shortest interval
/// `HealthCheckIntervalSeconds` admits ("the range is 5-300") and the fewest checks a threshold
/// may ask for ("the range is 2-10").
const INTERVAL_SECONDS: &str = "5";
const THRESHOLD: &str = "2";

/// The two members that state how many healthy targets a group must hold before the load
/// balancer routes to those alone.
const MINIMUM_HEALTHY_COUNT: &str =
    "target_group_health.unhealthy_state_routing.minimum_healthy_targets.count";
const MINIMUM_HEALTHY_PERCENTAGE: &str =
    "target_group_health.unhealthy_state_routing.minimum_healthy_targets.percentage";

/// How many requests a row sends through its listener: enough that a group routing ACROSS two
/// registrations reaches each of them, whichever of them the rotation starts at.
const REQUESTS: usize = 6;

/// The user data of one instance: it installs the Apache package of the Amazon Linux family,
/// starts its unit, and writes `documents` into the directory that package serves.
fn serving_user_data(documents: &[(&str, &str)]) -> String {
    let mut script = "#!/bin/bash\n\
                      yum install -y httpd\n\
                      systemctl enable httpd\n\
                      systemctl start httpd\n"
        .to_string();
    for (file, marker) in documents {
        script.push_str(&format!("echo {marker} > /var/www/html/{file}\n"));
    }
    script
}

/// The account's network, as the two services read it.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    /// The one group the load balancers are associated with and both instances are governed by,
    /// whose inbound rule admits the traffic port from every address — so no row here is
    /// answered by the firewall.
    security_group: String,
}

/// Create that network through EC2's own API.
async fn seed_network(router: &MultiServiceRouter) -> Network {
    let created = ec2_ok(router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
    let gateway = ec2_ok(router, "setup", "CreateInternetGateway", &[]).await;
    let gateway = reported("setup", &gateway, "internetGatewayId");
    ec2_ok(
        router,
        "setup",
        "AttachInternetGateway",
        &[p("InternetGatewayId", &gateway), p("VpcId", &vpc)],
    )
    .await;
    let mut subnets: Vec<String> = Vec::new();
    for (cidr, zone) in SUBNETS {
        let created = ec2_ok(
            router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", cidr),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(reported("setup", &created, "subnetId"));
    }
    let created = ec2_ok(
        router,
        "setup",
        "CreateSecurityGroup",
        &[
            p("VpcId", &vpc),
            p("GroupName", "minimum-healthy-group"),
            p("GroupDescription", "a group of this suite"),
        ],
    )
    .await;
    let security_group = reported("setup", &created, "groupId");
    ec2_ok(
        router,
        "setup",
        "AuthorizeSecurityGroupIngress",
        &[
            p("GroupId", &security_group),
            p("IpPermissions.1.IpProtocol", "tcp"),
            p("IpPermissions.1.FromPort", &TRAFFIC_PORT.to_string()),
            p("IpPermissions.1.ToPort", &TRAFFIC_PORT.to_string()),
            p("IpPermissions.1.IpRanges.1.CidrIp", "0.0.0.0/0"),
        ],
    )
    .await;
    Network {
        vpc,
        subnets,
        security_group,
    }
}

/// Launch one instance at `address` serving `documents`, and answer its id.
async fn run_instance(
    router: &MultiServiceRouter,
    network: &Network,
    address: &str,
    documents: &[(&str, &str)],
) -> String {
    let launched = ec2_ok(
        router,
        "setup",
        "RunInstances",
        &[
            p("ImageId", AMI),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", &network.subnets[0]),
            p("SecurityGroupId.1", &network.security_group),
            p("PrivateIpAddress", address),
            p(
                "UserData",
                &base64::engine::general_purpose::STANDARD.encode(serving_user_data(documents)),
            ),
        ],
    )
    .await;
    reported("setup", &launched, "instanceId")
}

/// Look at `instance` until EC2 reports it `running` — the move the launch owes, which is also
/// when its guest comes up and runs its user data.
async fn running(router: &MultiServiceRouter, instance: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = ec2_ok(
            router,
            "setup",
            "DescribeInstances",
            &[p("InstanceId.1", instance)],
        )
        .await;
        let is_running = described.contains("<name>running</name>");
        if is_running || Instant::now() >= deadline {
            assert!(
                is_running,
                "setup: expected EC2 to report {instance} running, got {described}"
            );
            return;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// Create this row's `ip` target group, checking [`CHECKED_PATH`], and answer its ARN.
async fn target_group(router: &MultiServiceRouter, case: &str, name: &str, vpc: &str) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("TargetType", "ip"));
    form.push(p("VpcId", vpc));
    form.push(p("HealthCheckProtocol", "HTTP"));
    form.push(p("HealthCheckPath", CHECKED_PATH));
    form.push(p("HealthCheckIntervalSeconds", INTERVAL_SECONDS));
    form.push(p("HealthyThresholdCount", THRESHOLD));
    form.push(p("UnhealthyThresholdCount", THRESHOLD));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateTargetGroup, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TargetGroupArn in {}", reply.body))
}

/// Write `attributes` on the target group `arn` names, through the service's own API.
async fn write_attributes(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    attributes: &[(&str, &str)],
) {
    if attributes.is_empty() {
        return;
    }
    let mut form = action("ModifyTargetGroupAttributes");
    form.push(p("TargetGroupArn", arn));
    for (index, (key, value)) in attributes.iter().enumerate() {
        form.push(p(&format!("Attributes.member.{}.Key", index + 1), key));
        form.push(p(&format!("Attributes.member.{}.Value", index + 1), value));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ModifyTargetGroupAttributes, got {} body {}",
        reply.status, reply.body
    );
}

/// Register both addresses with the target group `arn` names.
async fn register_both(router: &MultiServiceRouter, case: &str, arn: &str) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
    for (index, address) in [PASSING_ADDRESS, REJECTED_ADDRESS].iter().enumerate() {
        form.push(p(
            &format!("Targets.member.{}.Id", index + 1),
            address,
        ));
        form.push(p(
            &format!("Targets.member.{}.Port", index + 1),
            &TRAFFIC_PORT.to_string(),
        ));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// Create an Application Load Balancer across the network's subnets whose HTTP listener on
/// `port` forwards to `tg_arn`, and answer its ARN and the name it published.
async fn load_balancer(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    network: &Network,
    port: i32,
    tg_arn: &str,
) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    for (index, subnet) in network.subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    form.push(p("SecurityGroups.member.1", &network.security_group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateLoadBalancer, got {} body {}",
        reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", reply.body));
    let dns_name = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", reply.body));
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", &arn));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &port.to_string()));
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", tg_arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateListener, got {} body {}",
        reply.status, reply.body
    );
    (arn, dns_name)
}

/// Look at the load balancer until it reports `State.Code` `active`, which is when its listeners
/// serve traffic on the name it published.
async fn active(router: &MultiServiceRouter, case: &str, arn: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut form = action("DescribeLoadBalancers");
        form.push(p("LoadBalancerArns.member.1", arn));
        let reply = call(router, &form).await;
        let code = first_text(&reply.body, "Code").unwrap_or_default();
        if code == "active" || Instant::now() >= deadline {
            assert_eq!(
                code, "active",
                "case {case:?}: expected the load balancer to reach active, got {code:?} in {}",
                reply.body
            );
            return;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// What `DescribeTargetHealth` reports for the group `arn` names: the state of each
/// registration, by the address it names.
async fn reported_states(router: &MultiServiceRouter, arn: &str) -> Vec<(String, String)> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", arn));
    let reply = call(router, &form).await;
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .map(|description| {
            // The health's own element, because the override beside it carries members of the
            // same names ([`health_block`]).
            let state = first_text(&health_block(description), "State").unwrap_or_default();
            let id = first_text(description, "Id").unwrap_or_default();
            (id, state)
        })
        .collect()
}

/// Look at the target group until its checks have decided both registrations: the one holding
/// the checked document `healthy`, and the one that answers it with the status its root has
/// nothing at `unhealthy`.
async fn health_settled(router: &MultiServiceRouter, case: &str, arn: &str) {
    let wanted: Vec<(String, String)> = vec![
        (PASSING_ADDRESS.to_string(), HEALTHY.to_string()),
        (REJECTED_ADDRESS.to_string(), UNHEALTHY.to_string()),
    ];
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut reported = reported_states(router, arn).await;
        reported.sort();
        let settled = reported == wanted;
        if settled || Instant::now() >= deadline {
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected the checks to settle at {wanted:?}, got {reported:?}"
            );
            return;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// One row: the requirement the group's collection states, and whether the load balancer then
/// sends requests to the registration its checks rejected as well.
struct Row {
    case: &'static str,
    /// What this row's resources are named after, and the listener port it is reached on.
    slug: &'static str,
    port: i32,
    /// The collection the row writes, empty for a group left at the values the attributes
    /// default to.
    attributes: &'static [(&'static str, &'static str)],
    /// Whether the group holds FEWER healthy registrations than this requirement asks for, which
    /// is when the rejected one is sent requests too.
    below_the_requirement: bool,
}

/// The rows: the member that states the requirement and the value it is stated at.
const ROWS: [Row; 6] = [
    Row {
        case: "no requirement written at all",
        slug: "unasked",
        port: 8180,
        attributes: &[],
        below_the_requirement: false,
    },
    Row {
        case: "the count written at the value it defaults to",
        slug: "count-one",
        port: 8181,
        attributes: &[(MINIMUM_HEALTHY_COUNT, "1")],
        below_the_requirement: false,
    },
    Row {
        case: "a count of more healthy targets than the group holds",
        slug: "count-two",
        port: 8182,
        attributes: &[(MINIMUM_HEALTHY_COUNT, "2")],
        below_the_requirement: true,
    },
    Row {
        case: "the share written off",
        slug: "share-off",
        port: 8183,
        attributes: &[(MINIMUM_HEALTHY_PERCENTAGE, "off")],
        below_the_requirement: false,
    },
    Row {
        case: "a share of the registrations the healthy one makes up",
        slug: "share-half",
        port: 8184,
        attributes: &[(MINIMUM_HEALTHY_PERCENTAGE, "50")],
        below_the_requirement: false,
    },
    Row {
        case: "a share larger than the healthy registration's own",
        slug: "share-most",
        port: 8185,
        attributes: &[(MINIMUM_HEALTHY_PERCENTAGE, "75")],
        below_the_requirement: true,
    },
];

/// RULE: a `forward` is sent to the registrations whose health admits traffic while the group
/// holds as many of them as its own collection requires, and across every target it holds — the
/// rejected one included — while it holds fewer.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_group_below_its_minimum_healthy_targets_is_sent_requests_across_all_of_them() {
    let router = emulator_with_ec2();
    let network = seed_network(&router).await;
    let passing = run_instance(
        &router,
        &network,
        PASSING_ADDRESS,
        &[
            ("index.html", PASSING_MARKER),
            ("health.txt", PASSING_MARKER),
        ],
    )
    .await;
    let rejected = run_instance(
        &router,
        &network,
        REJECTED_ADDRESS,
        &[("index.html", REJECTED_MARKER)],
    )
    .await;
    running(&router, &passing).await;
    running(&router, &rejected).await;

    // Every row is stood up first, so their checks run over the same span rather than one row
    // waiting out the next row's.
    let mut deployed: Vec<(&Row, String, String)> = Vec::new();
    for row in &ROWS {
        let arn = target_group(
            &router,
            row.case,
            &format!("minhealthy-{}-tg", row.slug),
            &network.vpc,
        )
        .await;
        write_attributes(&router, row.case, &arn, row.attributes).await;
        register_both(&router, row.case, &arn).await;
        let (lb_arn, dns_name) = load_balancer(
            &router,
            row.case,
            &format!("minhealthy-{}-lb", row.slug),
            &network,
            row.port,
            &arn,
        )
        .await;
        active(&router, row.case, &lb_arn).await;
        deployed.push((row, arn, dns_name));
    }

    for (row, arn, dns_name) in &deployed {
        health_settled(&router, row.case, arn).await;
        let mut answered: BTreeSet<String> = BTreeSet::new();
        for request in 0..REQUESTS {
            let reply = send(&router, "GET", dns_name, SERVED_PATH, &[]).await;
            assert_eq!(
                reply.status, SERVED_STATUS,
                "case {:?}: expected request {request} answered by a target of the group with \
                 {SERVED_STATUS}, got {} body {:?}",
                row.case, reply.status, reply.body
            );
            let marker = if reply.body.contains(PASSING_MARKER) {
                PASSING_MARKER
            } else if reply.body.contains(REJECTED_MARKER) {
                REJECTED_MARKER
            } else {
                panic!(
                    "case {:?}: request {request} was answered by neither target, got {:?}",
                    row.case, reply.body
                )
            };
            answered.insert(marker.to_string());
        }
        let expected: BTreeSet<String> = if row.below_the_requirement {
            // Below what the group requires, the load balancer sends traffic to ALL of its
            // targets, so both answer over the rotation.
            [PASSING_MARKER, REJECTED_MARKER]
                .iter()
                .map(|marker| (*marker).to_string())
                .collect()
        } else {
            // At or above it, the healthy registration is the only one sent requests.
            [PASSING_MARKER]
                .iter()
                .map(|marker| (*marker).to_string())
                .collect()
        };
        assert_eq!(
            answered, expected,
            "case {:?}: expected {REQUESTS} requests answered by {expected:?}, got {answered:?}",
            row.case
        );

        // And the routing is a READ of the registrations' health: the requests it sent changed
        // neither verdict, so a client polling the group sees what the checks found.
        health_settled(&router, row.case, arn).await;
    }
}
