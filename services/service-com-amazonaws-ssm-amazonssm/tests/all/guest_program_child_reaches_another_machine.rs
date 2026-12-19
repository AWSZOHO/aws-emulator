// SPDX-License-Identifier: CC0-1.0

//! What a program running inside one node's guest observes of the ACCOUNT'S OWN NETWORK when it
//! starts the machine's HTTP client as a child of its own, driven end to end with Systems
//! Manager, Amazon EC2 and IAM on one engine.
//!
//! RULE under test: A CHILD A PROGRAM OF A GUEST STARTS REACHES THE MACHINE'S OWN PROGRAMS, so
//! the HTTP client it starts is the very client a line of the script around it reaches — the
//! same records of what is listening and the same network between the two machines decide the
//! answer. The client then reports, as its own documented exit statuses, the document and the
//! server's response code where the request was served, and a REFUSED connection (7) where the
//! packets arrived and nothing was listening; `%{http_code}` writes `000` for a transfer that
//! was never answered.
//!
//! This is the universal shape of an in-guest probe of a deployment: the script hands the
//! guest's interpreter a program, the program runs the client against the machine next to it,
//! and the client reads back one JSON line for the caller of `GetCommandInvocation` to parse. A
//! guest whose programs cannot reach the machine's own client observes nothing of its network at
//! all — the program ends on the error the language raises for a program that is not there, and
//! no verdict about the network is produced.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, and the instances, their security group
//! and their addresses over EC2's `ec2Query` wire. The nodes are the managed nodes the launched
//! instances became (`tests/all/ec2_instance_managed_nodes.rs`), and the send and the read are
//! the shared ones the sibling guest suites drive
//! (`tests/all/run_command_in_the_guest.rs`).
//!
//! The rows of the one program differ along what the rule generalises over: WHERE the server is
//! (another machine of the account, the machine the program itself runs on) and WHAT is
//! listening at the address (a server of that machine, a port nothing of it listens on).

use serde_json::Value;

use super::ec2_instance_managed_nodes::{
    elements, launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION,
    SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The markers the SERVER machine's own commands write into the documents it serves, so a body
/// that came off THAT machine's storage can be told from anything else: one for the document
/// its web-server PACKAGE serves, one for the document its INTERPRETER's own server module
/// serves.
const MARKER: &str = "served-by-the-other-machine-7f12";
const MODULE_MARKER: &str = "served-by-the-module-of-the-other-machine-7f12";

/// The document root the Amazon Linux family's web server package serves out of, and the one
/// the interpreter's own server module is pointed at.
const DOCUMENT_ROOT: &str = "/var/www/html";
const MODULE_ROOT: &str = "/srv/www";

/// The port that server listens on, the one the interpreter's module is started on, and one
/// nothing of either machine listens on.
const SERVED_PORT: u16 = 80;
const MODULE_PORT: u16 = 8080;
const CLOSED_PORT: u16 = 8081;

/// The statuses the client exits with, as the workspace's one reading of that client exports
/// them from its documented exit codes.
const FETCHED: i64 = 0;
const REFUSED: i64 = ::service_common::instance_metadata_service::COULD_NOT_CONNECT as i64;

/// The network the two machines are launched into, and the Availability Zone its subnet is in.
const VPC_CIDR: &str = "10.74.0.0/16";
const SUBNET_CIDR: &str = "10.74.1.0/24";
const AVAILABILITY_ZONE: &str = "us-west-2a";

/// The instance type both machines are, so what the rows differ in is the network rather than
/// the hardware.
const INSTANCE_TYPE: &str = "t3.micro";

/// What `%{http_code}` writes for a transfer that was answered, and for one that was never
/// answered at all.
const SERVED_CODE: &str = "200";
const NO_STATUS: &str = "000";

/// The program the probing guest runs: it starts the machine's own HTTP client as a CHILD of
/// itself, once per row, and prints ONE JSON line carrying what each probe came to — the status
/// the client exited with, the response code it wrote, and the document it saved on the
/// machine's own storage. The third row's address is the one every machine reaches its own
/// loopback interface by.
const PROBE: &str = r#"import json, subprocess, sys

PEER = sys.argv[1]


def probe(name, url):
    saved = "/tmp/body-" + name
    done = subprocess.run(
        ["curl", "-s", "-m", "8", "-o", saved, "-w", "%{http_code}", url],
        capture_output=True,
        text=True,
    )
    try:
        with open(saved) as stream:
            body = stream.read()
    except OSError:
        body = ""
    return {"rc": done.returncode, "code": done.stdout.strip(), "body": body.strip()}


print(json.dumps({
    "served": probe("served", "http://" + PEER + ":80/index.html"),
    "module": probe("module", "http://" + PEER + ":8080/index.html"),
    "closed": probe("closed", "http://" + PEER + ":8081/index.html"),
    "loopback": probe("loopback", "http://127.0.0.1:80/index.html"),
}))
"#;

/// One row of that line: which probe it is, and what the client must have reported for it.
struct ProbeCase {
    /// The member of the printed line the row is about.
    member: &'static str,
    /// What the row is about, for the assertion.
    case: &'static str,
    /// The status the client must exit with.
    status: i64,
    /// What `%{http_code}` must say.
    code: &'static str,
    /// The document the server machine's own command wrote, where the probe must bring one
    /// back, and the empty text for a probe nothing answered.
    body: &'static str,
}

/// The rows the rule is asserted over.
const ROWS: &[ProbeCase] = &[
    ProbeCase {
        member: "served",
        case: "a server of another machine of the account",
        status: FETCHED,
        code: SERVED_CODE,
        body: MARKER,
    },
    ProbeCase {
        member: "module",
        case: "the server the other machine's own interpreter module is",
        status: FETCHED,
        code: SERVED_CODE,
        body: MODULE_MARKER,
    },
    ProbeCase {
        member: "closed",
        case: "a port nothing of that machine is listening on",
        status: REFUSED,
        code: NO_STATUS,
        body: "",
    },
    ProbeCase {
        member: "loopback",
        case: "a port nothing of the probing machine itself is listening on",
        status: REFUSED,
        code: NO_STATUS,
        body: "",
    },
];

/// The network the two machines are in: a VPC of [`VPC_CIDR`] with one subnet, reached by an
/// internet gateway the way a client builds the network of a node it manages. Answers the
/// subnet.
async fn network(emulator: &Emulator, case: &str) -> String {
    let body = emulator
        .ec2(case, "CreateVpc", &[("CidrBlock", VPC_CIDR)])
        .await;
    let vpc = elements(&body, "vpcId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must mint a VPC: {body}"));
    let body = emulator
        .ec2(
            case,
            "CreateSubnet",
            &[
                ("VpcId", &vpc),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", AVAILABILITY_ZONE),
            ],
        )
        .await;
    let subnet = elements(&body, "subnetId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet must mint a subnet: {body}"));
    // The gateway the agent of each node reaches this emulator's endpoints over, and the
    // default route through it — the network a managed node is documented to be launched in.
    let body = emulator.ec2(case, "CreateInternetGateway", &[]).await;
    let gateway = elements(&body, "internetGatewayId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the gateway must be minted: {body}"));
    emulator
        .ec2(
            case,
            "AttachInternetGateway",
            &[("VpcId", &vpc), ("InternetGatewayId", &gateway)],
        )
        .await;
    let body = emulator
        .ec2(
            case,
            "DescribeRouteTables",
            &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", &vpc)],
        )
        .await;
    let table = elements(&body, "routeTableId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the VPC must have a route table: {body}"));
    emulator
        .ec2(
            case,
            "CreateRoute",
            &[
                ("RouteTableId", &table),
                ("DestinationCidrBlock", "0.0.0.0/0"),
                ("GatewayId", &gateway),
            ],
        )
        .await;
    subnet
}

/// Launch one instance into `subnet` that becomes a managed node, and answer its id, its
/// private address and the security group its interface is in — all three as the launch
/// reports them.
async fn node(
    emulator: &Emulator,
    case: &str,
    image: &str,
    profile: &str,
    subnet: &str,
) -> (String, String, String) {
    let body = emulator
        .ec2(
            case,
            "RunInstances",
            &[
                ("ImageId", image),
                ("InstanceType", INSTANCE_TYPE),
                ("MinCount", "1"),
                ("MaxCount", "1"),
                ("SubnetId", subnet),
                ("IamInstanceProfile.Name", profile),
            ],
        )
        .await;
    let instance = elements(&body, "instanceId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must mint an instance: {body}"));
    let address = elements(&body, "privateIpAddress")
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the launch must report the instance's own address: {body}")
        });
    let group = elements(&body, "groupId")
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the launch must report the interface's group: {body}")
        });
    emulator.launched_ago(&instance, launched_long_enough_ago());
    (instance, address, group)
}

/// Admit TCP `port` on `group` from everywhere, so what each row is about is WHAT IS LISTENING
/// rather than which rule the group holds.
async fn admit(emulator: &Emulator, case: &str, group: &str, port: u16) {
    emulator
        .ec2(
            case,
            "AuthorizeSecurityGroupIngress",
            &[
                ("GroupId", group),
                ("IpPermissions.1.IpProtocol", "tcp"),
                ("IpPermissions.1.FromPort", &port.to_string()),
                ("IpPermissions.1.ToPort", &port.to_string()),
                ("IpPermissions.1.IpRanges.1.CidrIp", "0.0.0.0/0"),
            ],
        )
        .await;
}

/// Run `commands` in the guest of `instance` and answer what the invocation reported.
async fn ran(emulator: &Emulator, case: &str, instance: &str, commands: &[&str]) -> Value {
    let command_id = send(emulator, case, instance, commands).await;
    finish_due(emulator, &command_id);
    let answered = finished(emulator, case, &command_id, instance).await;
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64(),
        ),
        (Some("Success"), Some(0)),
        "case {case:?}: the guest must perform the script, got {answered}"
    );
    answered
}

/// RULE: a child of a guest program reaches the machine's own HTTP client, so what that client
/// answers about the account's own network — a document served by the machine next to it, and a
/// refused connection to a port nothing is listening on — is what the program reports.
#[tokio::test]
async fn a_guest_programs_child_probes_the_machine_next_to_it() {
    let case = "an in-guest probe of the machine next to it";
    let emulator = Emulator::new();
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(
            case,
            "guest-child-network-role",
            &Grant::Attached(SSM_CORE_POLICY_ARN),
        )
        .await;
    let subnet = network(&emulator, case).await;
    let server = node(&emulator, case, &image, &profile, &subnet).await;
    let client = node(&emulator, case, &image, &profile, &subnet).await;
    let (server, server_address, server_group) = server;
    let (client, _client_address, client_group) = client;
    let reported = emulator.nodes(case, REGION).await;
    for instance in [&server, &client] {
        assert!(
            reported.contains_key(instance),
            "case {case:?}: the launched instance {instance} must become a managed node first, \
             got {:?}",
            reported.keys().collect::<Vec<_>>()
        );
    }

    // Both launches may well be in ONE group (the VPC's own default group is what a launch
    // naming none is put in), so a group is admitted once however many machines are in it.
    let mut groups = vec![server_group];
    if !groups.contains(&client_group) {
        groups.push(client_group);
    }
    for group in &groups {
        for port in [SERVED_PORT, MODULE_PORT, CLOSED_PORT] {
            admit(&emulator, case, group, port).await;
        }
    }

    // The SERVER machine's own command brings its web server up and writes the document it
    // serves out of its own storage — and starts its INTERPRETER's own server module over a
    // second document, which is the other way a machine of this family is given something to
    // serve.
    ran(
        &emulator,
        case,
        &server,
        &[
            "yum install -y httpd",
            "systemctl start httpd",
            &format!("echo \"{MARKER}\" > {DOCUMENT_ROOT}/index.html"),
            &format!("mkdir -p {MODULE_ROOT}"),
            &format!("echo \"{MODULE_MARKER}\" > {MODULE_ROOT}/index.html"),
            &format!(
                "python3 -m http.server {MODULE_PORT} --directory {MODULE_ROOT} \
                 > /tmp/module.log 2>&1 &"
            ),
        ],
    )
    .await;

    // ... and the CLIENT machine's own program probes it through a child of its own.
    let program = format!("python3 - {server_address} <<'PROBEEOF'\n{PROBE}PROBEEOF");
    let lines: Vec<&str> = program.lines().collect();
    let answered = ran(&emulator, case, &client, &lines).await;
    let printed: Value = answered["StandardOutputContent"]
        .as_str()
        .and_then(|text| serde_json::from_str(text.trim()).ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the one line the program prints, got {answered}")
        });

    for row in ROWS {
        let got = &printed[row.member];
        assert_eq!(
            (got["rc"].as_i64(), got["code"].as_str()),
            (Some(row.status), Some(row.code)),
            "case {:?}: expected the client to exit {} writing {}, got {got}",
            row.case,
            row.status,
            row.code
        );
        let body = got["body"].as_str().unwrap_or_default();
        assert_eq!(
            body, row.body,
            "case {:?}: expected the document the server machine's own command wrote, got {got}",
            row.case
        );
    }
}
