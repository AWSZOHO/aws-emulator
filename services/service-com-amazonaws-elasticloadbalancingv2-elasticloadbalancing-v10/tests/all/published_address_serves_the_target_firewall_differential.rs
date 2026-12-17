// SPDX-License-Identifier: CC0-1.0

//! The address a load balancer PUBLISHES, exercised the way a client exercises it: read
//! `DNSName` off the control plane, send traffic to exactly that value, and watch what the
//! answer there does when the account's own records change under the load balancer.
//!
//! The rule under test: **a member that publishes where a client reaches a resource's data
//! plane carries an address this emulator SERVES — one a client opens a connection to exactly
//! as it stands — and the traffic a client sends there is answered by that resource's own data
//! plane out of the records it reads. For a load balancer that member is
//! `LoadBalancer$DNSName`, "the public DNS name of the load balancer": a client that is handed
//! it and sends a request to it is answered by the load balancer's listener, which forwards to
//! the registered target over a connection the target's own security groups decide — so
//! revoking the one inbound rule admitting the load balancer takes the target to `unhealthy`
//! and the client's request to the load balancer's own `504`, and authorizing that rule again
//! brings both back, every phase observable through the published value and nothing else.**
//!
//! The grounds. `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! (`smithy_query(query="shape",shape="LoadBalancer",model_path="services/\
//! service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/\
//! com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`) — the ONE address a
//! client is handed for the load balancer, and what a client does with it is OPEN A CONNECTION.
//! A value no client of this emulator can reach is therefore the one thing that member must
//! never be: a name in the zone Elastic Load Balancing publishes its own names in resolves
//! nowhere near this process, and a name of this emulator's own is resolved by nothing on the
//! machine a client runs on, so a client handed either reaches nothing and every effect the
//! data plane has is unobservable. A security group "controls the traffic that is allowed to
//! reach and leave the resources that it is associated with", and its inbound rules "control
//! the incoming traffic that's allowed to reach the instance" (Amazon VPC User Guide, "Security
//! groups"), which is what decides the connection the load balancer opens to its target — a
//! firewall admitting nothing DROPS that connection, so it is neither answered nor refused and
//! the connection timeout ends it: `HTTP 504` for the client, and `Target.Timeout` for the
//! checks of the same registration (`TargetHealthReasonEnum`).
//!
//! What this suite adds beside its siblings: `target_security_group_health_check.rs` reads the
//! verdict the firewall decides through `DescribeTargetHealth` alone, and
//! `alb_target_security_group_forwarding.rs` reads the answer a `forward` gives through the
//! router — neither sends one byte to the address the control plane PUBLISHED. Here the whole
//! differential is driven over a real connection to that published value, which is the path the
//! recorded client takes: control plane, published address, real socket, instance target, and
//! back.
//!
//! The rows differ along what the rule generalises over: the phase the account's records are in
//! (the rule admitting the load balancer in place, revoked, authorized again) crossed with the
//! document the client asks for (the root document and another document of the same root, so
//! the answer is the target's own rather than one path's).
//!
//! Everything is driven through the two services' own APIs: EC2 is mounted beside this one on
//! the suite's own engine, so the VPC, the subnets, the security group, its one inbound rule
//! and the instance with the web server its user data installed are EC2's own records, and the
//! load balancer, its listener and the registration are written through this service's
//! operations. The data-plane requests carry no AWS credential, exactly as a client of the
//! published `DNSName` sends them.

use std::time::{Duration, Instant};

use base64::Engine as _;
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_lambda_target_published_address::exchange;
use crate::load_balancer_dns_name_form::is_reachable_authority;
use crate::provisioning_loop::{action, call, first_text, health_block, members, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2, reported};

/// How long a step waits for a clock-owed move — the instance's to `running`, the load
/// balancer's to `active`, the verdict the group's own health-check cadence reaches — and how
/// often it looks. Generous on purpose, many times the cadence below: the deadline is only here
/// so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(25);

/// The health-check cadence and thresholds the target group is created with: a verdict takes a
/// threshold of consecutive checks, each one interval after the last, so this suite asks for the
/// shortest interval `HealthCheckIntervalSeconds` admits ("the range is 5-300") and the fewest
/// consecutive checks either threshold may ask for ("the range is 2-10").
const INTERVAL_SECONDS: &str = "5";
const THRESHOLD: &str = "2";

/// An AMI id the launch names; nothing here asserts anything about the image.
const AMI: &str = "ami-0123456789abcdef0";

/// The network this suite runs in: one VPC and two subnets of it in different zones, which is
/// what an Application Load Balancer is placed across. The zones belong to the Region every
/// request of this crate's suites is signed for.
const VPC_CIDR: &str = "10.93.0.0/16";
const SUBNETS: [(&str, &str); 2] = [
    ("10.93.1.0/24", "us-west-2a"),
    ("10.93.2.0/24", "us-west-2b"),
];

/// The private address the instance is launched at.
const SERVING_ADDRESS: &str = "10.93.1.40";

/// The port the target group receives traffic on, which is also the port its health check
/// connects to and the port the instance's own server listens on.
const TRAFFIC_PORT: i32 = 80;

/// The marker the instance's own user-data program writes into both documents it serves, so a
/// body anything else produced fails an assertion.
const MARKER: &str = "from-the-target-5e81";

/// The `TargetHealth$State` and `TargetHealth$Reason` each phase settles on: a reachable target
/// reports the state with no reason beside it, and one whose checks the firewall discards
/// reports the reason a check nothing answered is worded with for this family.
const HEALTHY: (&str, &str) = ("healthy", "");
const UNHEALTHY: (&str, &str) = ("unhealthy", "Target.Timeout");

/// The statuses a client is answered with at the published address: the target's own for a
/// connection the firewall admits, and the load balancer's own `HTTP 504: Gateway Timeout` for
/// one it discards — "the load balancer failed to establish a connection to the target before
/// the connection timeout expired".
const SERVED_STATUS: u16 = 200;
const UNREACHABLE_STATUS: u16 = 504;

/// The user data of the instance: it installs the Apache package of the Amazon Linux family,
/// starts its unit and writes the marker into the root document of the directory that package
/// serves and into a second document beside it.
fn serving_user_data() -> String {
    format!(
        "#!/bin/bash\n\
         yum update -y\n\
         yum install -y httpd\n\
         systemctl enable httpd\n\
         systemctl start httpd\n\
         echo \"{MARKER}\" > /var/www/html/index.html\n\
         echo \"{MARKER}\" > /var/www/html/serve\n"
    )
}

/// The account's network, as the two services read it.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    /// The group the load balancer is associated with, which is the source the target's own
    /// inbound rule names.
    load_balancer_group: String,
    /// The group governing the instance, whose one inbound rule this suite revokes and
    /// authorizes again.
    target_group: String,
}

/// Create one security group of `vpc` and answer its `GroupId`.
async fn security_group(router: &MultiServiceRouter, vpc: &str, name: &str) -> String {
    let created = ec2_ok(
        router,
        "setup",
        "CreateSecurityGroup",
        &[
            p("VpcId", vpc),
            p("GroupName", name),
            p("GroupDescription", "a group of this suite"),
        ],
    )
    .await;
    reported("setup", &created, "groupId")
}

/// Create the network through EC2's own API: the VPC with the internet gateway an
/// internet-facing load balancer needs, its two subnets, and the two security groups.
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
    let load_balancer_group = security_group(router, &vpc, "pubfw-alb").await;
    let target_group = security_group(router, &vpc, "pubfw-target").await;
    Network {
        vpc,
        subnets,
        load_balancer_group,
        target_group,
    }
}

/// The form fields of the ONE inbound rule under test: the traffic port, from the security
/// group the load balancer is associated with. One shape for both calls, since "to revoke a
/// rule, the values that you specify must match exactly".
fn rule_fields(network: &Network) -> Vec<(String, String)> {
    vec![
        p("GroupId", &network.target_group),
        p("IpPermissions.1.IpProtocol", "tcp"),
        p("IpPermissions.1.FromPort", &TRAFFIC_PORT.to_string()),
        p("IpPermissions.1.ToPort", &TRAFFIC_PORT.to_string()),
        p(
            "IpPermissions.1.Groups.1.GroupId",
            &network.load_balancer_group,
        ),
    ]
}

/// Launch the instance: in the group governing the targets, at its own address, running the
/// server its user data installs. Answers its instance id.
async fn run_instance(router: &MultiServiceRouter, case: &str, network: &Network) -> String {
    let launched = ec2_ok(
        router,
        case,
        "RunInstances",
        &[
            p("ImageId", AMI),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", &network.subnets[0]),
            p("SecurityGroupId.1", &network.target_group),
            p("PrivateIpAddress", SERVING_ADDRESS),
            p(
                "UserData",
                &base64::engine::general_purpose::STANDARD.encode(serving_user_data()),
            ),
        ],
    )
    .await;
    reported(case, &launched, "instanceId")
}

/// Look at the instance until EC2 reports it `running` — the move the launch owes, which is
/// also when its guest comes up and runs its user data.
async fn running(router: &MultiServiceRouter, case: &str, instance: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = ec2_ok(
            router,
            case,
            "DescribeInstances",
            &[p("InstanceId.1", instance)],
        )
        .await;
        let is_running = described.contains("<name>running</name>");
        if is_running || Instant::now() >= deadline {
            assert!(
                is_running,
                "case {case:?}: expected EC2 to report {instance} running, got {described}"
            );
            return;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// Create the target group the instance is registered with, health-checking the root document
/// its server holds, and answer its ARN.
async fn target_group(router: &MultiServiceRouter, case: &str, network: &Network) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", "pubfw-tg"));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", &network.vpc));
    form.push(p("HealthCheckProtocol", "HTTP"));
    form.push(p("HealthCheckPath", "/"));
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

/// Register `id` with the target group `arn` names.
async fn register(router: &MultiServiceRouter, case: &str, arn: &str, id: &str) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Targets.member.1.Id", id));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// Create the Application Load Balancer across the network's subnets, in the network's own
/// security group, with an HTTP listener on the traffic port forwarding to `tg_arn`. Answers
/// its ARN and the value it published as its `DNSName`.
async fn load_balancer(
    router: &MultiServiceRouter,
    case: &str,
    network: &Network,
    tg_arn: &str,
) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", "pubfw-lb"));
    for (index, subnet) in network.subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    form.push(p("SecurityGroups.member.1", &network.load_balancer_group));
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
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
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

/// Look at the load balancer until it reports `State.Code` `active`, and answer the `DNSName`
/// that read reports — the value a client takes off `DescribeLoadBalancers` rather than off the
/// create, which is the same value.
async fn active(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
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
            return reply
                .text("DNSName")
                .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", reply.body));
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// `(state, reason)` for every registration the target group `arn` reports.
async fn health(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<(String, String)> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .map(|description| {
            // The health's own element, because the administrative override beside it carries
            // members of the same names.
            let health = health_block(description);
            (
                first_text(&health, "State").unwrap_or_default(),
                first_text(&health, "Reason").unwrap_or_default(),
            )
        })
        .collect()
}

/// Look at the target group until every registration reports `wanted`, and answer what they
/// reported then — waiting for the CONDITION the checks reach rather than for a span.
async fn health_reaching(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    wanted: &str,
) -> Vec<(String, String)> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let found = health(router, case, arn).await;
        let settled = !found.is_empty() && found.iter().all(|(state, _)| state == wanted);
        if settled || Instant::now() >= deadline {
            assert!(
                settled,
                "case {case:?}: expected every registration to report {wanted:?}, got {found:?}"
            );
            return found;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// What the account's records are made to say before a phase is read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    /// Nothing: the rule authorized at setup still stands.
    None,
    /// `RevokeSecurityGroupIngress` of that one rule.
    Revoke,
    /// `AuthorizeSecurityGroupIngress` of the very same rule.
    Authorize,
}

/// One phase: the change made to the account's records, the health every registration settles
/// on, and what a client at the published address is then answered.
struct Phase {
    case: &'static str,
    change: Change,
    health: (&'static str, &'static str),
    status: u16,
    serves_its_document: bool,
}

/// The phases, in the order the recorded client drives them.
const PHASES: [Phase; 3] = [
    Phase {
        case: "while the inbound rule admitting the load balancer stands",
        change: Change::None,
        health: HEALTHY,
        status: SERVED_STATUS,
        serves_its_document: true,
    },
    Phase {
        case: "after that rule is revoked",
        change: Change::Revoke,
        health: UNHEALTHY,
        status: UNREACHABLE_STATUS,
        serves_its_document: false,
    },
    Phase {
        case: "after the same rule is authorized again",
        change: Change::Authorize,
        health: HEALTHY,
        status: SERVED_STATUS,
        serves_its_document: true,
    },
];

/// The documents a client asks the published address for: the root document the target's server
/// holds, and another document of the same root — so what answers is the target's own server
/// rather than one path.
const REQUESTED: [&str; 2] = ["/", "/serve"];

/// RULE: `DNSName` carries an address this emulator serves, and the traffic a client sends to
/// exactly that value is answered by the load balancer's own data plane — so revoking the one
/// inbound rule that admits the load balancer to its target, and authorizing it again, is
/// observable both in the target's health and in what the published address answers.
#[tokio::test]
async fn the_published_address_serves_the_targets_firewall_differential() {
    let case = "an instance target whose admitting rule is revoked and authorized again";
    let router = emulator_with_ec2();
    let network = seed_network(&router).await;
    // The rule that admits the load balancer to the target on the traffic port, in place
    // before anything is launched.
    ec2_ok(
        &router,
        case,
        "AuthorizeSecurityGroupIngress",
        &rule_fields(&network),
    )
    .await;
    let instance = run_instance(&router, case, &network).await;
    let group = target_group(&router, case, &network).await;
    register(&router, case, &group, &instance).await;
    let (arn, created_dns_name) = load_balancer(&router, case, &network, &group).await;
    running(&router, case, &instance).await;
    let dns_name = active(&router, case, &arn).await;

    // The one value a client is handed: the same on the create and on the read, and an address
    // a client opens a connection to as it stands.
    assert_eq!(
        dns_name, created_dns_name,
        "case {case:?}: the create published {created_dns_name:?} and the read {dns_name:?}"
    );
    assert!(
        is_reachable_authority(&dns_name),
        "case {case:?}: expected DNSName to be an address a client can dial, got {dns_name:?}"
    );

    for phase in &PHASES {
        match phase.change {
            Change::None => {}
            Change::Revoke => {
                ec2_ok(
                    &router,
                    phase.case,
                    "RevokeSecurityGroupIngress",
                    &rule_fields(&network),
                )
                .await;
            }
            Change::Authorize => {
                ec2_ok(
                    &router,
                    phase.case,
                    "AuthorizeSecurityGroupIngress",
                    &rule_fields(&network),
                )
                .await;
            }
        }
        let found = health_reaching(&router, phase.case, &group, phase.health.0).await;
        for (state, reason) in &found {
            assert_eq!(
                (state.as_str(), reason.as_str()),
                phase.health,
                "case {:?}: expected {}/{}, got {state}/{reason}",
                phase.case,
                phase.health.0,
                phase.health.1
            );
        }
        for requested in REQUESTED {
            let answered = exchange(phase.case, &dns_name, requested).await;
            assert_eq!(
                answered.status, phase.status,
                "case {:?} asking for {requested}: expected the status {}, got {} in {}",
                phase.case, phase.status, answered.status, answered.raw
            );
            let serves_marker = answered.raw.contains(MARKER);
            assert_eq!(
                serves_marker, phase.serves_its_document,
                "case {:?} asking for {requested}: expected the target's own document \
                 {}, got {}",
                phase.case, phase.serves_its_document, answered.raw
            );
        }
    }
}
