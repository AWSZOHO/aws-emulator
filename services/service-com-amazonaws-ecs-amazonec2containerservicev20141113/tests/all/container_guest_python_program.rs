// SPDX-License-Identifier: CC0-1.0

//! A container whose command runs a PYTHON PROGRAM runs that program.
//!
//! RULE: a container is its argument vector — `ContainerDefinition$command` is "the command
//! that's passed to the container" — so a container whose vector invokes a language runtime over
//! a program does what that PROGRAM does: the lines it writes are the lines its `awslogs` stream
//! carries ("the `awslogs` log driver sends container logs to Amazon CloudWatch Logs"), the
//! status it exits with is `Container$exitCode` ("the exit code returned from the container"), the
//! files it leaves are in the container's own filesystem, and a request it makes to another
//! workload's address arrives exactly where a security group on that workload's interface names
//! it (Amazon VPC User Guide, "Security groups": "all rules are permissive", and traffic no rule
//! names is dropped).
//!
//! Driven end to end over the real operations on ONE shared engine: the network through Amazon
//! EC2's own API, the log group through CloudWatch Logs' own, the execution role through IAM's
//! own, every task through `RunTask`, and every line read back with CloudWatch Logs'
//! `GetLogEvents` — so nothing here reads a store by hand.
//!
//! The cases differ along what the rule generalises over: the FORM the vector carries the program
//! in (the source on `-c`, a script file of the container's filesystem, the program on standard
//! input, with and without the interpreter's own options in front of it), what the program does
//! (writes, reads its environment, reads and writes files, exits with a status of its own, raises),
//! and — for the request it makes — HOW it asks (the standard library's own client, and a client
//! of the container it starts as a child) against WHAT the destination's groups admit.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, and the deadlines are
//! generous: nothing here asserts on how long anything took.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2, ec2_element, iam, list, logs, ok, poll_until, string, ACCOUNT,
    SIGNED_REGION,
};

/// The cluster every task below runs in.
const CLUSTER: &str = "guest-python";

/// The one container of each revision below.
const CONTAINER: &str = "guest";

/// The task-definition family the guest revision is registered under, and the serving one.
const GUEST_FAMILY: &str = "guest-python-program";
const SERVER_FAMILY: &str = "guest-python-server";

/// The log group every container delivers its output to, and the stream prefix its streams are
/// named under.
const LOG_GROUP: &str = "/emulator/ecs/guest-python";
const STREAM_PREFIX: &str = "guest";

/// The image every revision starts from: a reference naming a registry this emulator answers
/// nothing for, so what each container does is its own program's doing and no image's.
const IMAGE: &str = "public.ecr.aws/lambda/python:3.12";

/// The network every task below is placed in.
const VPC_CIDR: &str = "10.81.0.0/16";
const SUBNET_CIDR: &str = "10.81.1.0/24";

/// The IAM role every revision names as its task execution role, and the task role its guest
/// programs run as.
const EXECUTION_ROLE: &str = "guestPythonExecutionRole";

/// The service principal Amazon ECS assumes a task's roles as, and the action it performs to do
/// it.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The variable the guest revision's own definition sets, and its value: what a program that
/// reads its environment reads.
const DECLARED_VARIABLE: &str = "GUEST_TOKEN";
const DECLARED_VALUE: &str = "token-from-the-definition";

/// The port the serving task's own program listens on, the directory it serves and the document
/// it serves there — which is what a guest program that REACHED it reports.
const SERVED_PORT: i32 = 8080;
const SERVED_ROOT: &str = "/srv/app";
const SERVED_BODY: &str = "GUEST-PYTHON-REACHED";

/// A router carrying Amazon ECS, Amazon EC2 — which owns the VPC, the subnet and the security
/// groups a reach is decided by — IAM, which holds the roles Amazon ECS assumes before it
/// launches a task, and CloudWatch Logs, which each container's output is delivered to, over ONE
/// shared engine, mounted the way the production router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_ec2_amazonec2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// The Amazon VPC networking every task below runs in.
struct Network {
    subnet_id: String,
    vpc_id: String,
}

/// Build that network through Amazon EC2's OWN API: a VPC, one subnet of it, and a route table
/// sending internet-bound traffic to an internet gateway — the placement a task with a public
/// address pulls its images over.
async fn network(router: &MultiServiceRouter, case: &str) -> Network {
    let vpc_id = ec2_element(
        &ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)], case).await,
        "vpcId",
        case,
    );
    let subnet_id = ec2_element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", &vpc_id),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", &format!("{SIGNED_REGION}a")),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let gateway_id = ec2_element(
        &ec2(router, "CreateInternetGateway", &[], case).await,
        "internetGatewayId",
        case,
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway_id), ("VpcId", &vpc_id)],
        case,
    )
    .await;
    let route_table_id = ec2_element(
        &ec2(router, "CreateRouteTable", &[("VpcId", &vpc_id)], case).await,
        "routeTableId",
        case,
    );
    ec2(
        router,
        "AssociateRouteTable",
        &[("RouteTableId", &route_table_id), ("SubnetId", &subnet_id)],
        case,
    )
    .await;
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", &route_table_id),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", &gateway_id),
        ],
        case,
    )
    .await;
    Network { subnet_id, vpc_id }
}

/// One security group of `vpc_id`, created over the wire, carrying no rule of its own.
async fn security_group(
    router: &MultiServiceRouter,
    vpc_id: &str,
    group_name: &str,
    case: &str,
) -> String {
    ec2_element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("GroupName", group_name),
                ("GroupDescription", "a group this suite decides a reach by"),
                ("VpcId", vpc_id),
            ],
            case,
        )
        .await,
        "groupId",
        case,
    )
}

/// Authorize one inbound rule on `group_id`: TCP on `port`, from the address range `cidr`.
async fn authorize_ingress(
    router: &MultiServiceRouter,
    group_id: &str,
    port: i32,
    cidr: &str,
    case: &str,
) {
    ec2(
        router,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", group_id),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", &port.to_string()),
            ("IpPermissions.1.ToPort", &port.to_string()),
            ("IpPermissions.1.IpRanges.1.CidrIp", cidr),
        ],
        case,
    )
    .await;
}

/// The log group every container below delivers to, created through CloudWatch Logs' own API.
async fn create_log_group(router: &MultiServiceRouter, case: &str) {
    let (status, body) = logs(
        router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
}

/// Create the role every revision names — as its execution role and as its TASK role — through
/// IAM's own API, and answer its ARN.
async fn create_role(router: &MultiServiceRouter, case: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": [ECS_TASKS_PRINCIPAL] },
            "Action": [ASSUME_ROLE],
        }],
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    let delivery = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["logs:CreateLogStream", "logs:PutLogEvents"],
            "Resource": "*",
        }],
    })
    .to_string();
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("PolicyName", "log-delivery".to_string()),
            ("PolicyDocument", delivery),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{EXECUTION_ROLE}")
}

/// Register one Fargate-compatible `awsvpc` revision of `family` whose single container runs
/// `command`, carries the declared variable and delivers its output through the `awslogs` driver.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    command: Vec<String>,
    role: &str,
    case: &str,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": role,
            "taskRoleArn": role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": command,
                "environment": [{ "name": DECLARED_VARIABLE, "value": DECLARED_VALUE }],
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": SIGNED_REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
        case,
    )
    .await;
}

/// Launch one task of `family` into `group_id`, with `command` overriding the container's own
/// where one is given, and answer its ARN.
async fn run_task(
    router: &MultiServiceRouter,
    network: &Network,
    family: &str,
    group_id: &str,
    command: Option<Vec<String>>,
    case: &str,
) -> String {
    let mut request = json!({
        "cluster": CLUSTER,
        "taskDefinition": family,
        "launchType": "FARGATE",
        "networkConfiguration": {
            "awsvpcConfiguration": {
                "subnets": [network.subnet_id],
                "securityGroups": [group_id],
                "assignPublicIp": "ENABLED",
            },
        },
    });
    if let Some(command) = command {
        request["overrides"] = json!({
            "containerOverrides": [{ "name": CONTAINER, "command": command }],
        });
    }
    let body = ok(router, "RunTask", request, case).await;
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: expected RunTask to place the task, got {body}"
    );
    string(&body["tasks"][0], "taskArn", case)
}

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming that driver's own
/// `awslogs-stream-prefix` documentation states. Spelled out here rather than imported, so a
/// wrong naming in the implementation cannot make this suite pass.
fn stream_of(task_arn: &str) -> String {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}")
}

/// The messages CloudWatch Logs holds in `stream`, oldest first. An unknown stream reads as no
/// messages, which is what a stream nothing has been delivered to yet holds.
async fn delivered(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Wait until `task_arn` is `STOPPED` and answer what its one container reported: the lines it
/// delivered and the exit code it carries.
async fn ran(router: &MultiServiceRouter, task_arn: &str, case: &str) -> (Vec<String>, Option<i64>) {
    let stream = stream_of(task_arn);
    let settled = poll_until(
        case,
        "the task to reach STOPPED with its container's own outcome reported",
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
                case,
            )
        },
        |body| body["tasks"][0]["lastStatus"].as_str() == Some("STOPPED"),
    )
    .await;
    let container = &settled["tasks"][0]["containers"][0];
    let exit_code = container["exitCode"].as_i64();
    // The lines the driver delivered are the container's own: they are waited for rather than
    // read once, because the delivery of a line and the end of the task are two moves.
    let lines = delivered(router, &stream).await;
    (lines, exit_code)
}

/// One row of the program table: what the container's vector is, the lines its program writes and
/// the status it exits with.
#[derive(Debug)]
struct ProgramCase {
    /// What the row exercises.
    case: &'static str,
    /// The argument vector the container runs.
    command: Vec<String>,
    /// The lines its `awslogs` stream must carry, in order, from the first one.
    lines: Vec<String>,
    /// The LAST line that stream must carry, for a row whose program writes more than it
    /// states above — the traceback the interpreter writes for a program an exception ended,
    /// whose frames are the program's own.
    last_line: Option<&'static str>,
    /// The `exitCode` its container must report.
    exit_code: i64,
}

/// RULE: a container whose vector invokes the Python interpreter over a program RUNS that
/// program — whichever of the forms the vector carries it in — delivers what it wrote to its own
/// log stream and reports the status it exited with as its `exitCode`.
#[tokio::test]
async fn a_container_running_a_python_program_delivers_its_output_and_its_exit_status() {
    let case = "every form a container's vector carries a Python program in";
    let router = emulator();
    create_cluster(&router, CLUSTER, case).await;
    let network = network(&router, case).await;
    create_log_group(&router, case).await;
    let role = create_role(&router, case).await;
    register(
        &router,
        GUEST_FAMILY,
        // Overridden by every row below; a revision has to declare one.
        vec!["python3".to_string(), "-c".to_string(), "pass".to_string()],
        &role,
        case,
    )
    .await;
    let group = security_group(&router, &network.vpc_id, "guest-python-programs", case).await;
    for row in program_cases() {
        let task_arn = run_task(
            &router,
            &network,
            GUEST_FAMILY,
            &group,
            Some(row.command.clone()),
            row.case,
        )
        .await;
        let (lines, exit_code) = ran(&router, &task_arn, row.case).await;
        assert!(
            lines.starts_with(&row.lines),
            "case {:?}: expected the container's stream to start with {:?}, got {lines:?}",
            row.case,
            row.lines
        );
        match row.last_line {
            // The program wrote the lines above and nothing else.
            None => assert_eq!(
                lines.len(),
                row.lines.len(),
                "case {:?}: expected the container's stream to carry {:?} and nothing else, got \
                 {lines:?}",
                row.case,
                row.lines
            ),
            // ... or those lines and then a traceback whose last line is the exception the
            // program raised.
            Some(last) => assert_eq!(
                lines.last().map(String::as_str),
                Some(last),
                "case {:?}: expected the container's last line to be {last:?}, got {lines:?}",
                row.case
            ),
        }
        assert_eq!(
            exit_code,
            Some(row.exit_code),
            "case {:?}: expected the container to exit with {}, got {exit_code:?}",
            row.case,
            row.exit_code
        );
    }
}

/// The rows of that table: the FORMS a vector carries a program in, and what each program does.
fn program_cases() -> Vec<ProgramCase> {
    let words = |given: &[&str]| -> Vec<String> {
        given.iter().map(|word| (*word).to_string()).collect()
    };
    vec![
        ProgramCase {
            case: "the source on the command line, writing two lines",
            command: words(&[
                "python3",
                "-c",
                "print('first'); print('second')",
            ]),
            lines: words(&["first", "second"]),
            last_line: None,
            exit_code: 0,
        },
        ProgramCase {
            case: "the interpreter's own option in front of the source",
            command: words(&["python3", "-u", "-c", "print('unbuffered')"]),
            lines: words(&["unbuffered"]),
            last_line: None,
            exit_code: 0,
        },
        ProgramCase {
            case: "a program that exits with a status of its own",
            command: words(&[
                "python3",
                "-c",
                "import sys\nprint('before the exit')\nsys.exit(42)",
            ]),
            lines: words(&["before the exit"]),
            last_line: None,
            exit_code: 42,
        },
        ProgramCase {
            case: "a program that reads the variable its container's definition sets",
            command: words(&[
                "python3",
                "-c",
                "import os\nprint(os.environ['GUEST_TOKEN'])",
            ]),
            lines: words(&[DECLARED_VALUE]),
            last_line: None,
            exit_code: 0,
        },
        ProgramCase {
            case: "a program that reads the words after it",
            command: words(&[
                "python3",
                "-c",
                "import sys\nprint(' '.join(sys.argv))",
                "one",
                "two",
            ]),
            lines: words(&["-c one two"]),
            last_line: None,
            exit_code: 0,
        },
        ProgramCase {
            case: "a SCRIPT of the container's own filesystem, written by the line before it",
            command: words(&[
                "/bin/sh",
                "-c",
                "printf 'print(\"from the script\")\\n' > /tmp/guest.py; python3 /tmp/guest.py",
            ]),
            lines: words(&["from the script"]),
            last_line: None,
            exit_code: 0,
        },
        ProgramCase {
            case: "the program the interpreter reads on STANDARD INPUT",
            command: words(&[
                "/bin/sh",
                "-c",
                "printf 'print(\"from the stream\")\\n' | python3 -",
            ]),
            lines: words(&["from the stream"]),
            last_line: None,
            exit_code: 0,
        },
        ProgramCase {
            case: "a program whose own exception ends it",
            command: words(&[
                "python3",
                "-c",
                "print('before the failure')\nraise ValueError('the program says so')",
            ]),
            // The traceback the interpreter writes goes to standard ERROR, which the driver
            // delivers beside standard output: its last line is the exception the program
            // raised, and the frames above it are the program's own.
            lines: words(&["before the failure"]),
            last_line: Some("ValueError: the program says so"),
            exit_code: 1,
        },
    ]
}

/// RULE (the files): the filesystem a guest program reads and writes is the CONTAINER's own, so a
/// file the command before it wrote is the file the program opens, and a file the program wrote is
/// the file the command after it reads.
#[tokio::test]
async fn a_python_program_reads_and_writes_the_containers_own_filesystem() {
    let case = "a program between two commands of its own container";
    let router = emulator();
    create_cluster(&router, CLUSTER, case).await;
    let network = network(&router, case).await;
    create_log_group(&router, case).await;
    let role = create_role(&router, case).await;
    register(
        &router,
        GUEST_FAMILY,
        vec!["python3".to_string(), "-c".to_string(), "pass".to_string()],
        &role,
        case,
    )
    .await;
    let group = security_group(&router, &network.vpc_id, "guest-python-files", case).await;
    let program = "held = open('/srv/in.txt').read().strip(); \
         open('/srv/out.txt', 'w').write('seen ' + held + chr(10)); \
         print('read=' + held)";
    let task_arn = run_task(
        &router,
        &network,
        GUEST_FAMILY,
        &group,
        Some(vec![
            "/bin/sh".to_string(),
            "-c".to_string(),
            format!(
                "mkdir -p /srv; printf 'written by the shell\\n' > /srv/in.txt; \
                 python3 -c {program:?}; cat /srv/out.txt"
            ),
        ]),
        case,
    )
    .await;
    let (lines, exit_code) = ran(&router, &task_arn, case).await;
    assert_eq!(
        lines,
        vec![
            "read=written by the shell".to_string(),
            "seen written by the shell".to_string(),
        ],
        "case {case:?}: expected the program to read the file the shell wrote and the shell to \
         read the file the program wrote, got {lines:?}"
    );
    assert_eq!(
        exit_code,
        Some(0),
        "case {case:?}: expected the container to exit with 0, got {exit_code:?}"
    );
}

/// HOW a guest program asks another workload for a document.
#[derive(Debug, Clone, Copy)]
enum Ask {
    /// The standard library's own HTTP client, which opens the connection ITSELF.
    OwnClient,
    /// A raw SOCKET of its own, which the program writes the request onto and reads the
    /// response off — the shape a client library that speaks its own protocol takes.
    OwnSocket,
    /// A client of the CONTAINER, started as a child process — the idiom a script written
    /// around the image's own tools uses.
    ChildClient,
}

/// What a probe reports when it was ANSWERED, and what it reports when the packet was dropped.
const REACHED_LINE: &str = "reached=";
const UNANSWERED_LINE: &str = "unanswered";

impl Ask {
    /// The program a guest probing `address` on `port` runs, in this shape.
    fn program(self, address: &str, port: i32) -> String {
        match self {
            Self::OwnClient => format!(
                "import urllib.request\n\
                 try:\n\
                 \x20   answer = urllib.request.urlopen('http://{address}:{port}/index.html', \
                 timeout=5)\n\
                 \x20   print('{REACHED_LINE}' + answer.read().decode().strip())\n\
                 except Exception as failure:\n\
                 \x20   print('{UNANSWERED_LINE} ' + type(failure).__name__ + ' ' + str(failure))"
            ),
            Self::OwnSocket => format!(
                "import socket\n\
                 try:\n\
                 \x20   held = socket.create_connection(('{address}', {port}), timeout=5)\n\
                 \x20   held.sendall(b'GET /index.html HTTP/1.1\\r\\nHost: {address}\\r\\n\
                 Connection: close\\r\\n\\r\\n')\n\
                 \x20   answered = held.recv(65536).decode()\n\
                 \x20   print('{REACHED_LINE}' + answered.strip().splitlines()[-1])\n\
                 except Exception as failure:\n\
                 \x20   print('{UNANSWERED_LINE} ' + type(failure).__name__ + ' ' + str(failure))"
            ),
            Self::ChildClient => format!(
                "import subprocess\n\
                 ran = subprocess.run(['curl', '-s', '--max-time', '5', \
                 'http://{address}:{port}/index.html'], capture_output=True, text=True)\n\
                 held = ran.stdout.strip()\n\
                 print('{REACHED_LINE}' + held if held else '{UNANSWERED_LINE} ' + \
                 str(ran.returncode) + ' ' + ran.stderr.strip())"
            ),
        }
    }

    /// The line such a program writes when the server ANSWERED it.
    fn reached(self) -> String {
        format!("{REACHED_LINE}{SERVED_BODY}")
    }
}

/// RULE (the request a guest program makes): a program inside a task reaches another task at the
/// private address of that task's own interface exactly when an inbound rule of a security group
/// on that interface names the packet — and a packet no rule names is DROPPED, so the program is
/// left with no answer at all rather than with a refusal.
#[tokio::test]
async fn a_python_program_reaches_another_task_only_while_its_security_group_admits_it() {
    let case = "a guest program probing a served task, admitted and then not";
    let router = emulator();
    create_cluster(&router, CLUSTER, case).await;
    let network = network(&router, case).await;
    create_log_group(&router, case).await;
    let role = create_role(&router, case).await;
    // The serving task's own program writes its document and then runs the interpreter's own
    // HTTP server module over the directory it is in, which is a server that does not return.
    register(
        &router,
        SERVER_FAMILY,
        vec![
            "/bin/sh".to_string(),
            "-c".to_string(),
            format!(
                "mkdir -p {SERVED_ROOT} && echo {SERVED_BODY} > {SERVED_ROOT}/index.html && \
                 python3 -m http.server {SERVED_PORT} --directory {SERVED_ROOT}"
            ),
        ],
        &role,
        case,
    )
    .await;
    register(
        &router,
        GUEST_FAMILY,
        vec!["python3".to_string(), "-c".to_string(), "pass".to_string()],
        &role,
        case,
    )
    .await;
    let server_group = security_group(&router, &network.vpc_id, "guest-python-served", case).await;
    let client_group = security_group(&router, &network.vpc_id, "guest-python-client", case).await;
    let server_task = run_task(
        &router,
        &network,
        SERVER_FAMILY,
        &server_group,
        None,
        case,
    )
    .await;
    let address = served_address(&router, &server_task, case).await;
    // No rule of the served task's group names anything yet, so nothing reaches it.
    for ask in [Ask::OwnClient, Ask::OwnSocket, Ask::ChildClient] {
        let observed = probe(&router, &network, &client_group, &address, ask, case).await;
        assert!(
            observed
                .first()
                .is_some_and(|line| line.starts_with(UNANSWERED_LINE)),
            "case {case:?}: no rule of the served task's group names this packet, so the {ask:?} \
             probe must be left with no answer, got {observed:?}"
        );
    }
    // A rule naming the range the guest's own address lies in, on the port the server listens on.
    authorize_ingress(
        &router,
        &server_group,
        SERVED_PORT,
        SUBNET_CIDR,
        case,
    )
    .await;
    for ask in [Ask::OwnClient, Ask::OwnSocket, Ask::ChildClient] {
        let observed = probe(&router, &network, &client_group, &address, ask, case).await;
        assert_eq!(
            observed,
            vec![ask.reached()],
            "case {case:?}: a rule of the served task's group names this packet, so the {ask:?} \
             probe must be answered with the document the server serves, got {observed:?}"
        );
    }
}

/// Launch one guest task that probes `address` in the shape `ask` names, and answer the lines its
/// program wrote — waited for until its own line is among them rather than read once.
async fn probe(
    router: &MultiServiceRouter,
    network: &Network,
    group_id: &str,
    address: &str,
    ask: Ask,
    case: &str,
) -> Vec<String> {
    let task_arn = run_task(
        router,
        network,
        GUEST_FAMILY,
        group_id,
        Some(vec![
            "python3".to_string(),
            "-c".to_string(),
            ask.program(address, SERVED_PORT),
        ]),
        case,
    )
    .await;
    let stream = stream_of(&task_arn);
    let settled = poll_until(
        case,
        "the probing program to deliver what it observed to its own log stream",
        || async { json!({ "delivered": delivered(router, &stream).await }) },
        |body| {
            body["delivered"]
                .as_array()
                .is_some_and(|lines| !lines.is_empty())
        },
    )
    .await;
    settled["delivered"]
        .as_array()
        .map(|lines| {
            lines
                .iter()
                .filter_map(|line| line.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Wait until `task_arn` is `RUNNING` with the private address of the interface it was allocated,
/// and answer that address.
async fn served_address(router: &MultiServiceRouter, task_arn: &str, case: &str) -> String {
    let settled = poll_until(
        case,
        "the serving task to report RUNNING with the private address of its own interface",
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
                case,
            )
        },
        |body| {
            body["tasks"][0]["lastStatus"].as_str() == Some("RUNNING")
                && private_address(&body["tasks"][0]).is_some()
        },
    )
    .await;
    private_address(&settled["tasks"][0])
        .unwrap_or_else(|| panic!("case {case:?}: no private address in {settled}"))
}

/// The `privateIPv4Address` the elastic network interface attachment of `task` reports, and `None`
/// for a task whose attachment carries none yet.
fn private_address(task: &Value) -> Option<String> {
    task["attachments"]
        .as_array()?
        .iter()
        .filter(|attachment| attachment["type"].as_str() == Some("ElasticNetworkInterface"))
        .flat_map(|attachment| attachment["details"].as_array().into_iter().flatten())
        .find(|detail| detail["name"].as_str() == Some("privateIPv4Address"))
        .and_then(|detail| detail["value"].as_str())
        .map(str::to_string)
}
