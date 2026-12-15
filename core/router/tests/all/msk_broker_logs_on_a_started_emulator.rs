// SPDX-License-Identifier: CC0-1.0

//! An Amazon MSK provisioned cluster brought up on the emulator a customer STARTS, with its
//! `LoggingInfo.BrokerLogs` wired to a CloudWatch Logs group and an Amazon S3 prefix, dialled
//! from a Lambda function attached to its own VPC.
//!
//! RULE under test: a cluster a client creates becomes usable inside the budget a client has
//! for a bring-up — it reports `ACTIVE`, echoes the `LoggingInfo` it was created with,
//! publishes a bootstrap address its brokers really answer the Apache Kafka wire protocol at,
//! and delivers the lines its brokers write to EXACTLY the destinations its own `BrokerLogs`
//! enables and names (the group as log events, the bucket as a non-empty gzip object under the
//! declared prefix) and to nothing else, so a group `LoggingInfo` does not name stays empty.
//!
//! Why this suite drives the STARTED binary rather than the in-process router: every leg above
//! is already pinned in process (`msk_broker_logs_reach_the_declared_destinations`,
//! `msk_bootstrap_reached_from_an_in_vpc_function`), and what a client actually has is the
//! emulator it started — one process, its front door verifying a SigV4 signature over TLS, its
//! per-resource listeners opened inside it, and a function's handler run by that same process.
//! A bring-up that settles in process and stalls there is a bring-up no client can use, so the
//! whole chain is driven here the way a client drives it.
//!
//! Four services have to agree for it to hold, over the one engine `core/router/src/lib.rs`
//! mounts them on: EC2 owns the VPC the cluster and the function sit in, Amazon MSK opens the
//! brokers and declares the destinations, CloudWatch Logs holds the group the events are read
//! out of, and Amazon S3 holds the object a reader fetches — plus Lambda, which runs the
//! handler that dials the published address from inside that VPC.
//!
//! Every wait LOOKS AGAIN until its condition holds, on a generous deadline; nothing here
//! sleeps for a fixed span or asserts on elapsed time.
//!
//! WHAT THE PROBE'S `socket` IS, since this suite's handler is caller-submitted code that opens
//! one. Nothing of it reaches the host. The interpreter a function's handler runs in registers no
//! host socket extension at all — `_socket`, `_ssl` and `select` are absent from the native modules
//! it is built with, and a name absent from that list is dropped from the module table before any
//! guest code runs
//! (`services/service-com-amazonaws-lambda-awsgirapiservice/src/state/execution/python.rs`). What
//! `import socket` finds is the module the RUNTIME supplies on the import path
//! (`.../src/state/execution/guest_socket.rs`), whose connect is not a host connect: the only
//! addresses it can open a connection to are the data planes this emulator itself opened inside
//! this process, recorded under the address the owning service published
//! (`services/common/src/dialable_data_planes.rs`) — the broker socket Amazon MSK opened for this
//! cluster, here — plus the DNS of the function's own VPC and this emulator's own API endpoint.
//! A connection it opens is a pipe whose other end that plane's own handler serves, so no host port
//! is dialled and no name of this machine's is resolved; an address no plane of this emulator
//! answers at is refused exactly as a host refuses one, which is why `event["broker"]` naming
//! anything but a published pair would fail rather than reach it. The run is bounded by the
//! function's own `Timeout` and `MemorySize` and by the per-run connection and call bounds that
//! module states, and the handler writes nothing to any filesystem and starts no process.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started, REGION};
// The in-VPC function's own `Timeout` and `MemorySize` are the sibling in-VPC suite's, which holds
// them `pub(crate)` for exactly this reason: both are generous, because what is under test is what
// the handler can reach and never how fast an interpreter gets through one run.
use crate::msk_bootstrap_reached_from_an_in_vpc_function::{FUNCTION_MEMORY, FUNCTION_TIMEOUT};
use crate::msk_broker_logs_reach_the_declared_destinations::is_broker_log_line;
use crate::query_wire::{element, elements, form_encode};

/// The EC2 API version an ec2Query form body names.
const EC2_API_VERSION: &str = "2016-11-15";

/// The network the cluster's brokers and the probe function both sit in. The zones are
/// [`REGION`]'s own, since a subnet is created in a zone of the Region the call is signed for.
const VPC_CIDR: &str = "10.63.0.0/16";
const SUBNETS: [(&str, &str); 2] = [("10.63.1.0/24", "a"), ("10.63.2.0/24", "b")];
const SECURITY_GROUP: &str = "started-msk-logs-group";

/// The port Amazon MSK's brokers answer a client in the clear on, which is what the security
/// group admits among its own members — the rule a client writes for an MSK data plane.
const PLAINTEXT_PORT: &str = "9092";

/// The cluster, the Apache Kafka version and the broker type: a version Amazon MSK still takes
/// for a new cluster, since the create has to be admitted.
const CLUSTER: &str = "started-msk-logs-cluster";
const KAFKA_VERSION: &str = "3.9.x";
const INSTANCE_TYPE: &str = "kafka.t3.small";

/// The topic each published address is given, how many partitions it asks for — each
/// partition's log is one more line the broker writes — and how many records one batch carries.
const TOPIC: &str = "started-broker-log-topic";
const PARTITIONS: i64 = 3;
/// How many records one produced batch carries, as the number the broker's answer is read
/// against.
const RECORDS: i64 = 20;

/// The destinations the cluster declares: the group its broker logs are wired to, a second
/// group of the same age that `LoggingInfo` never names, and the bucket and prefix the log
/// files are delivered under.
const WIRED_GROUP: &str = "/aws/vendedlogs/msk/started-wired";
const UNWIRED_GROUP: &str = "/aws/vendedlogs/msk/started-unwired";
const BUCKET: &str = "started-msk-broker-logs";
const PREFIX: &str = "broker-logs";

/// The stack that carries the probe, and the function it declares.
const STACK: &str = "started-msk-logs-probe";
const FUNCTION: &str = "started-msk-logs-probe-fn";

/// The first two bytes of a gzip stream (RFC 1952's identification fields), which is what a
/// delivered log file IS, and the smallest member one can be: the ten-octet header and the
/// eight-octet trailer RFC 1952 ends it with, so a body no longer than this carries no content at
/// all.
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
const GZIP_MEMBER_OVERHEAD: usize = 18;

/// The api keys the probe asks the broker to advertise, as the Apache Kafka protocol numbers
/// them: `Produce` (0), `Metadata` (3), `CreateTopics` (19) and `DescribeConfigs` (32) — the
/// APIs a client needs to administer topics on a cluster and produce to them.
const REQUIRED_API_KEYS: [i64; 4] = [0, 3, 19, 32];

/// How long a wait for work the emulator's clock owes is given before the suite fails, and how
/// often it looks again. Generous rather than tight: a leg whose work is done spends none of it.
const DEADLINE: Duration = Duration::from_secs(90);
/// See [`DEADLINE`].
const LOOK: Duration = Duration::from_millis(100);

/// How many times an assertion that something stays EMPTY looks, with [`LOOK`] between looks.
const QUIET_LOOKS: usize = 10;

/// The handler the probe function runs: pure standard library, so what it reports is what the
/// broker really answered on the wire at the address the control plane published. The `socket` it
/// imports is the runtime's own, confined as this module's header states.
const PROBE_HANDLER: &str = r#"
import socket

# The api keys this handler frames, as the Apache Kafka protocol numbers them.
API_VERSIONS = 18
METADATA = 3
CREATE_TOPICS = 19
PRODUCE = 0

# The generator polynomial of the Castagnoli CRC a v2 record batch carries, reflected.
CRC32C_POLY = 0x82F63B78

# The "unset" producer identity a non-transactional, non-idempotent batch carries: -1 as each
# field's own width.
UNSET_64 = (-1).to_bytes(8, "big", signed=True)
UNSET_32 = (-1).to_bytes(4, "big", signed=True)
UNSET_16 = (-1).to_bytes(2, "big", signed=True)

# What the handler asks the broker to wait, and the timestamp its records carry: the request's
# own values, not a reading of any clock.
CREATE_TIMEOUT_MS = 5000
PRODUCE_TIMESTAMP = 1767225600000

# The client this handler identifies itself to the broker as.
CLIENT_ID = b"started-msk-probe"

# How long the handler waits on its own connection. Generous: what is under test is which
# address it reaches, never how fast a host answers.
WAIT = 60


def _request_header(api_key, api_version, correlation):
    return (
        api_key.to_bytes(2, "big")
        + api_version.to_bytes(2, "big")
        + correlation.to_bytes(4, "big")
        + len(CLIENT_ID).to_bytes(2, "big")
        + CLIENT_ID
    )


def _read_exact(stream, count):
    taken = b""
    while len(taken) < count:
        chunk = stream.recv(count - len(taken))
        if not chunk:
            raise OSError("the broker closed the connection")
        taken += chunk
    return taken


def _call(stream, api_key, api_version, correlation, body=b""):
    frame = _request_header(api_key, api_version, correlation) + body
    stream.sendall(len(frame).to_bytes(4, "big") + frame)
    length = int.from_bytes(_read_exact(stream, 4), "big")
    return _read_exact(stream, length)


def _string(value):
    raw = value.encode("utf-8")
    return len(raw).to_bytes(2, "big") + raw


def _signed(data, at, width):
    return (int.from_bytes(data[at : at + width], "big", signed=True), at + width)


def _read_string(data, at):
    length = int.from_bytes(data[at : at + 2], "big", signed=True)
    if length < 0:
        return (None, at + 2)
    return (data[at + 2 : at + 2 + length].decode("utf-8"), at + 2 + length)


def _api_versions(stream, correlation):
    reply = _call(stream, API_VERSIONS, 0, correlation)
    count = int.from_bytes(reply[6:10], "big", signed=True)
    keys = [
        int.from_bytes(reply[10 + index * 6 : 12 + index * 6], "big", signed=True)
        for index in range(count)
    ]
    return {
        "correlation": int.from_bytes(reply[0:4], "big"),
        "error_code": int.from_bytes(reply[4:6], "big", signed=True),
        "api_keys": keys,
    }


def _create_topics(stream, correlation, topic, partitions, replication):
    body = (
        (1).to_bytes(4, "big")
        + _string(topic)
        + partitions.to_bytes(4, "big")
        + replication.to_bytes(2, "big")
        + (0).to_bytes(4, "big")  # no partition assignment of its own
        + (0).to_bytes(4, "big")  # no configuration of its own
        + CREATE_TIMEOUT_MS.to_bytes(4, "big")
        + b"\x00"  # ValidateOnly false: really create it
    )
    reply = _call(stream, CREATE_TOPICS, 1, correlation, body)
    at = 4
    results, at = _signed(reply, at, 4)
    name, at = _read_string(reply, at)
    error_code, at = _signed(reply, at, 2)
    message, at = _read_string(reply, at)
    return {
        "results": results,
        "name": name,
        "error_code": error_code,
        "error_message": message,
    }


def _metadata(stream, correlation, topic):
    # One named topic, which version 1 asks for as a one-entry topic array.
    reply = _call(stream, METADATA, 1, correlation, (1).to_bytes(4, "big") + _string(topic))
    at = 4
    count, at = _signed(reply, at, 4)
    brokers = []
    for _ in range(count):
        node, at = _signed(reply, at, 4)
        host, at = _read_string(reply, at)
        port, at = _signed(reply, at, 4)
        _rack, at = _read_string(reply, at)
        brokers.append({"node": node, "host": host, "port": port})
    return {"brokers": brokers}


def _crc32c(data):
    """The Castagnoli CRC an Apache Kafka v2 record batch states over itself.

    Written out here because this handler is an inline, dependency-free deployment package and
    the Python standard library carries no CRC32C; Rust code in this tree takes the crate
    instead."""
    crc = 0xFFFFFFFF
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (CRC32C_POLY & -(crc & 1))
    return crc ^ 0xFFFFFFFF


def _varint(value):
    """One zig-zag varint, as the record format writes a signed number."""
    encoded = (value << 1) ^ (value >> 63)
    out = b""
    while True:
        chunk = encoded & 0x7F
        encoded >>= 7
        if encoded:
            out += bytes([chunk | 0x80])
        else:
            return out + bytes([chunk])


def _record(offset_delta, value):
    body = (
        b"\x00"  # attributes
        + _varint(0)  # the batch's own timestamp
        + _varint(offset_delta)
        + _varint(-1)  # no key
        + _varint(len(value))
        + value
        + _varint(0)  # no headers
    )
    return _varint(len(body)) + body


def _record_batch(values, timestamp):
    records = b"".join(_record(index, value) for index, value in enumerate(values))
    stated = (
        (0).to_bytes(2, "big")  # attributes: no compression, create time
        + (len(values) - 1).to_bytes(4, "big")
        + timestamp.to_bytes(8, "big")
        + timestamp.to_bytes(8, "big")
        + UNSET_64
        + UNSET_16
        + UNSET_32
        + len(values).to_bytes(4, "big")
        + records
    )
    after_length = (
        (0).to_bytes(4, "big")  # partition leader epoch
        + b"\x02"  # magic: the v2 record batch
        + _crc32c(stated).to_bytes(4, "big")
        + stated
    )
    return (0).to_bytes(8, "big") + len(after_length).to_bytes(4, "big") + after_length


def _produce(stream, correlation, topic, values):
    batch = _record_batch(values, PRODUCE_TIMESTAMP)
    body = (
        (-1).to_bytes(2, "big", signed=True)  # no transactional id
        + (1).to_bytes(2, "big")  # acks: the leader
        + CREATE_TIMEOUT_MS.to_bytes(4, "big")
        + (1).to_bytes(4, "big")
        + _string(topic)
        + (1).to_bytes(4, "big")
        + (0).to_bytes(4, "big")  # partition 0
        + len(batch).to_bytes(4, "big")
        + batch
    )
    reply = _call(stream, PRODUCE, 3, correlation, body)
    at = 4
    topics, at = _signed(reply, at, 4)
    name, at = _read_string(reply, at)
    partitions, at = _signed(reply, at, 4)
    index, at = _signed(reply, at, 4)
    error_code, at = _signed(reply, at, 2)
    base_offset, at = _signed(reply, at, 8)
    return {
        "topics": topics,
        "name": name,
        "partitions": partitions,
        "index": index,
        "error_code": error_code,
        "base_offset": base_offset,
    }


def handler(event, context):
    host, _, port = event["broker"].rpartition(":")
    opened = socket.create_connection((host, int(port)), WAIT)
    try:
        opened.settimeout(WAIT)
        report = {"api_versions": _api_versions(opened, 11)}
        topic = event.get("topic")
        if topic:
            report["create_topics"] = _create_topics(
                opened, 12, topic, event["partitions"], event["replication"]
            )
            report["metadata"] = _metadata(opened, 13, topic)
            values = [
                ("record-%d" % ordinal).encode("utf-8") for ordinal in range(event["records"])
            ]
            report["produced"] = _produce(opened, 14, topic, values)
            report["produced_again"] = _produce(opened, 15, topic, values)
        return report
    finally:
        opened.close()
"#;

/// One EC2 call over its ec2Query wire.
fn ec2(emulator: &Started, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = emulator.form_call("ec2", EC2_API_VERSION, action, params);
    assert_eq!(
        status, 200,
        "setup: EC2 {action} must succeed, got {status} with {body}"
    );
    body
}

/// One CloudWatch Logs call over its awsJson wire, as its status and parsed body.
fn logs(emulator: &Started, action: &str, body: &Value) -> (u16, Value) {
    let (status, answered) = emulator.call(
        "logs",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &format!("Logs_20140328.{action}")),
        ],
        body.to_string().into_bytes(),
    );
    (status, parsed(&answered))
}

/// One Amazon MSK call over its restJson wire, as its status and parsed body.
fn kafka(emulator: &Started, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
    let (status, answered) = emulator.call(
        "kafka",
        method,
        path,
        &[("content-type", "application/json")],
        body.map(|body| body.to_string().into_bytes())
            .unwrap_or_default(),
    );
    (status, parsed(&answered))
}

/// A JSON body as a value, or the text itself when it is not JSON at all.
fn parsed(body: &str) -> Value {
    serde_json::from_str(body).unwrap_or_else(|_| Value::String(body.to_string()))
}

/// The `LoggingInfo` the cluster is created with and must echo back: the wired group and the
/// bucket prefix enabled, and the delivery stream explicitly off.
fn logging_info() -> Value {
    json!({
        "brokerLogs": {
            "cloudWatchLogs": { "enabled": true, "logGroup": WIRED_GROUP },
            "s3": { "enabled": true, "bucket": BUCKET, "prefix": PREFIX },
            "firehose": { "enabled": false },
        },
    })
}

/// The stack the suite deploys: the execution role, and the probe function ATTACHED to the
/// cluster's own VPC. The inline source is archived into the deployment package by
/// CloudFormation, which is how a function whose handler is written here comes to exist.
fn stack_template(subnets: &[String], group: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "ExecRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "probe-grants",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": [
                                    "logs:CreateLogGroup",
                                    "logs:CreateLogStream",
                                    "logs:PutLogEvents",
                                    "ec2:CreateNetworkInterface",
                                    "ec2:DescribeNetworkInterfaces",
                                    "ec2:DeleteNetworkInterface",
                                ],
                                "Resource": "*",
                            }],
                        },
                    }],
                },
            },
            "Probe": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": FUNCTION,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": ["ExecRole", "Arn"] },
                    "Timeout": FUNCTION_TIMEOUT,
                    "MemorySize": FUNCTION_MEMORY,
                    "VpcConfig": { "SubnetIds": subnets, "SecurityGroupIds": [group] },
                    "Code": { "ZipFile": PROBE_HANDLER },
                },
            },
        },
        "Outputs": { "FunctionName": { "Value": { "Ref": "Probe" } } },
    })
    .to_string()
}

/// The VPC, its two subnets and the self-referencing security group the cluster and the probe
/// share — the network a client stands an MSK data plane up in.
fn given_network(emulator: &Started) -> (Vec<String>, String) {
    let vpc = element(&ec2(emulator, "CreateVpc", &[("CidrBlock", VPC_CIDR)]), "vpcId");
    let mut subnets = Vec::new();
    for (cidr, zone) in SUBNETS {
        let zone = format!("{REGION}{zone}");
        subnets.push(element(
            &ec2(
                emulator,
                "CreateSubnet",
                &[
                    ("VpcId", vpc.as_str()),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", zone.as_str()),
                ],
            ),
            "subnetId",
        ));
    }
    let group = element(
        &ec2(
            emulator,
            "CreateSecurityGroup",
            &[
                ("VpcId", vpc.as_str()),
                ("GroupName", SECURITY_GROUP),
                ("GroupDescription", "the group of the cluster and its clients"),
            ],
        ),
        "groupId",
    );
    // The rule a client writes for an MSK data plane: the group admits the brokers' own port
    // among its own members.
    ec2(
        emulator,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", group.as_str()),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", PLAINTEXT_PORT),
            ("IpPermissions.1.ToPort", PLAINTEXT_PORT),
            ("IpPermissions.1.Groups.1.GroupId", group.as_str()),
        ],
    );
    (subnets, group)
}

/// Wait until Lambda reports the probe function `Active`.
fn until_function_active(emulator: &Started) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, configuration) = emulator.call(
            "lambda",
            "GET",
            &format!("/2015-03-31/functions/{FUNCTION}/configuration"),
            &[("content-type", "application/json")],
            Vec::new(),
        );
        assert_eq!(
            status, 200,
            "setup: GetFunctionConfiguration must succeed, got {status} with {configuration}"
        );
        let configuration = parsed(&configuration);
        if configuration["State"].as_str() == Some("Active") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: Lambda must report {FUNCTION:?} Active, last reported {configuration}; the \
             log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK);
    }
}

/// Invoke the probe against `authority` and answer the report its handler returned: what the
/// broker answered to the APIs the client asked for, the topic it created, the metadata it
/// reported and the records it appended.
fn probe(emulator: &Started, authority: &str, topic: &str, replication: usize) -> Value {
    let (status, payload) = emulator.call(
        "lambda",
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/invocations"),
        &[("content-type", "application/json")],
        json!({
            "broker": authority,
            "topic": topic,
            "partitions": PARTITIONS,
            "replication": replication,
            "records": RECORDS,
        })
        .to_string()
        .into_bytes(),
    );
    assert_eq!(
        status, 200,
        "the invocation must be served, got {status} with {payload}"
    );
    parsed(&payload)
}

/// Poll `DescribeClusterV2` until the cluster reports `ACTIVE`, and answer that answer.
fn until_active(emulator: &Started, cluster_arn: &str) -> Value {
    let path = format!("/api/v2/clusters/{}", form_encode(cluster_arn));
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, described) = kafka(emulator, "GET", &path, None);
        assert_eq!(
            status, 200,
            "DescribeClusterV2 must succeed, got {status} {described}"
        );
        if described.pointer("/clusterInfo/state").and_then(Value::as_str) == Some("ACTIVE") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "the cluster must reach ACTIVE, last reported {described}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK);
    }
}

/// Poll `GetBootstrapBrokers` until it publishes a plaintext bootstrap string, and answer the
/// `host:port` pairs it carries.
fn until_published(emulator: &Started, cluster_arn: &str) -> Vec<String> {
    let path = format!(
        "/v1/clusters/{}/bootstrap-brokers",
        form_encode(cluster_arn)
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, published) = kafka(emulator, "GET", &path, None);
        assert_eq!(
            status, 200,
            "GetBootstrapBrokers must succeed, got {status} {published}"
        );
        let string = published
            .get("bootstrapBrokerString")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !string.is_empty() {
            return string.split(',').map(|pair| pair.trim().to_string()).collect();
        }
        assert!(
            Instant::now() < deadline,
            "the cluster must publish a plaintext bootstrap string, last reported {published}; \
             the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK);
    }
}

/// Every event `FilterLogEvents` reports for `group`, as (stream, message) pairs.
fn events_in(emulator: &Started, group: &str) -> Vec<(String, String)> {
    let (status, answered) = logs(emulator, "FilterLogEvents", &json!({ "logGroupName": group }));
    assert_eq!(
        status, 200,
        "FilterLogEvents({group:?}) must succeed, got {status} {answered}"
    );
    answered
        .get("events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|event| {
            (
                event
                    .get("logStreamName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// Poll until `group` holds events, and answer them.
fn until_events(emulator: &Started, group: &str) -> Vec<(String, String)> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let events = events_in(emulator, group);
        if !events.is_empty() {
            return events;
        }
        assert!(
            Instant::now() < deadline,
            "the wired group {group:?} must receive the brokers' log lines; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK);
    }
}

/// Every key the bucket holds under the delivered prefix.
fn keys_in(emulator: &Started, bucket: &str) -> Vec<String> {
    let (status, body) = emulator.s3("GET", &format!("/{bucket}?list-type=2"), "");
    assert_eq!(
        status, 200,
        "ListObjectsV2({bucket:?}) must succeed, got {status} with {body}"
    );
    elements(&body, "Key")
}

/// Poll until the bucket holds a delivered object, and answer the keys.
fn until_objects(emulator: &Started, bucket: &str) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let keys = keys_in(emulator, bucket);
        if !keys.is_empty() {
            return keys;
        }
        assert!(
            Instant::now() < deadline,
            "the bucket {bucket:?} must receive a delivered log file; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK);
    }
}

#[test]
fn a_started_emulators_msk_cluster_delivers_its_broker_logs_where_it_was_told() {
    let emulator = Started::start();
    let case = "an MSK cluster wired to CloudWatch Logs and S3 on a started emulator";

    // The destinations first, the way a client has them in place before the create: two groups
    // of the same age, one of which `LoggingInfo` will never name, and the bucket.
    for group in [WIRED_GROUP, UNWIRED_GROUP] {
        let (status, answered) = logs(&emulator, "CreateLogGroup", &json!({ "logGroupName": group }));
        assert_eq!(
            status, 200,
            "setup: CreateLogGroup({group:?}) must succeed, got {status} {answered}"
        );
    }
    let (status, answered) = emulator.s3("PUT", &format!("/{BUCKET}"), "");
    assert_eq!(
        status, 200,
        "setup: CreateBucket({BUCKET:?}) must succeed, got {status} with {answered}"
    );

    // The network, then the cluster in it.
    let (subnets, group) = given_network(&emulator);
    let (status, created) = kafka(
        &emulator,
        "POST",
        "/v1/clusters",
        Some(&json!({
            "clusterName": CLUSTER,
            "kafkaVersion": KAFKA_VERSION,
            "numberOfBrokerNodes": subnets.len(),
            "brokerNodeGroupInfo": {
                "instanceType": INSTANCE_TYPE,
                "clientSubnets": subnets,
                "securityGroups": [group],
            },
            // The recorded shape: clients reach these brokers in the clear, unauthenticated.
            "encryptionInfo": {
                "encryptionInTransit": { "clientBroker": "PLAINTEXT", "inCluster": true },
            },
            "clientAuthentication": { "unauthenticated": { "enabled": true } },
            "loggingInfo": logging_info(),
        })),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCluster must be accepted, got {status} {created}"
    );
    let cluster_arn = created
        .get("clusterArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the create must report a clusterArn, got {created}"))
        .to_string();

    // The probe is deployed while the cluster settles, as a client that stands both up does.
    let outputs = deployed(&emulator, case, STACK, &stack_template(&subnets, &group));
    assert_eq!(
        output(&outputs, case, "FunctionName"),
        FUNCTION,
        "setup: the stack must publish the probe function's name"
    );
    until_function_active(&emulator);

    // The cluster reaches ACTIVE and echoes exactly the LoggingInfo it was created with: the
    // destinations a reader sees are the ones the delivery uses.
    let described = until_active(&emulator, &cluster_arn);
    assert_eq!(
        described
            .pointer("/clusterInfo/provisioned/loggingInfo")
            .cloned(),
        Some(logging_info()),
        "case {case:?}: DescribeClusterV2 must report the declared LoggingInfo, got {described}"
    );

    // And it publishes an address its brokers really answer at, from inside its own VPC — where
    // the whole data plane a client of broker logs drives is driven: the APIs the broker
    // advertises, the topic it creates, the metadata it reports and the records it appends.
    let pairs = until_published(&emulator, &cluster_arn);
    for (index, authority) in pairs.iter().enumerate() {
        let (host, port) = authority
            .rsplit_once(':')
            .unwrap_or_else(|| panic!("case {case:?}: {authority:?} is no host:port pair"));
        assert!(
            !host.is_empty() && port.parse::<u16>().is_ok_and(|port| port > 0),
            "case {case:?}: every published pair must be a well-formed host:port, got \
             {authority:?}"
        );
        // Each pair gets a topic of its own, so every published address really administers
        // and appends rather than one of them finding the other's work already done.
        let topic = format!("{TOPIC}-{index}");
        let report = probe(&emulator, authority, &topic, subnets.len());
        let answered = |pointer: &str| report.pointer(pointer).and_then(Value::as_i64);
        assert_eq!(
            answered("/api_versions/error_code"),
            Some(0),
            "case {case:?}: the broker at {authority} must answer ApiVersions with no error, got \
             {report}; the log:\n{}",
            emulator.log()
        );
        assert_eq!(
            answered("/api_versions/correlation"),
            Some(11),
            "case {case:?}: the answer must carry the request's own correlation id, got {report}"
        );
        let advertised: Vec<i64> = report
            .pointer("/api_versions/api_keys")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(Value::as_i64)
            .collect();
        for key in REQUIRED_API_KEYS {
            assert!(
                advertised.contains(&key),
                "case {case:?}: the broker must advertise api key {key}, got {advertised:?}"
            );
        }
        // The topic is created over the wire, which is how a client of this cluster creates
        // one: the broker answers its own name with no error.
        assert_eq!(
            answered("/create_topics/error_code"),
            Some(0),
            "case {case:?}: CreateTopics on {authority} must be answered with no error, got \
             {report}; the log:\n{}",
            emulator.log()
        );
        assert_eq!(
            report
                .pointer("/create_topics/name")
                .and_then(Value::as_str),
            Some(topic.as_str()),
            "case {case:?}: the answer must name the topic the request asked for, got {report}"
        );
        // The brokers it reports are the cluster's own, at the address this access method is
        // published at — what a client that re-resolves the cluster from its metadata reads.
        let reported: Vec<String> = report
            .pointer("/metadata/brokers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|broker| {
                format!(
                    "{}:{}",
                    broker.get("host").and_then(Value::as_str).unwrap_or_default(),
                    broker.get("port").and_then(Value::as_i64).unwrap_or_default()
                )
            })
            .collect();
        assert!(
            !reported.is_empty() && reported.iter().all(|address| pairs.contains(address)),
            "case {case:?}: every broker the metadata reports must sit at a published address \
             {pairs:?}, got {report}"
        );
        // And the records really land: the first batch starts the partition's log and the
        // second one is appended behind it, so the offsets the broker answers with are the log
        // it is keeping rather than a number made up per request.
        assert_eq!(
            answered("/produced/error_code"),
            Some(0),
            "case {case:?}: Produce on {authority} must be answered with no error, got {report}; \
             the log:\n{}",
            emulator.log()
        );
        assert_eq!(
            answered("/produced/base_offset"),
            Some(0),
            "case {case:?}: the first batch must start the partition's log, got {report}"
        );
        assert_eq!(
            answered("/produced_again/base_offset"),
            Some(RECORDS),
            "case {case:?}: the second batch must be appended behind the first, got {report}"
        );
    }

    // THE GROUP LEG: the wired group holds the brokers' own lines.
    let events = until_events(&emulator, WIRED_GROUP);
    for (stream, message) in &events {
        assert!(
            is_broker_log_line(message),
            "case {case:?}: every delivered event must be an Apache Kafka broker log line, got \
             {message:?}"
        );
        assert!(
            stream.starts_with(CLUSTER) && stream.contains("broker-"),
            "case {case:?}: a broker's lines go in a stream naming its cluster and itself, got \
             {stream:?}"
        );
    }

    // THE BUCKET LEG: a non-empty gzip log file under the declared prefix.
    let keys = until_objects(&emulator, BUCKET);
    for key in &keys {
        assert!(
            key.starts_with(PREFIX),
            "case {case:?}: a delivered object sits under {PREFIX:?}, got {key:?}"
        );
    }
    let (status, body) = emulator.call_bytes_in_region(
        REGION,
        "s3",
        "GET",
        &format!("/{BUCKET}/{}", keys[0]),
        &[],
        Vec::new(),
    );
    assert_eq!(
        status,
        200,
        "case {case:?}: the delivered object {:?} must be readable, got {status}",
        keys[0]
    );
    assert_eq!(
        body.get(..2),
        Some(GZIP_MAGIC.as_slice()),
        "case {case:?}: a delivered log file is a gzip stream, got {} bytes",
        body.len()
    );
    assert!(
        body.len() > GZIP_MEMBER_OVERHEAD,
        "case {case:?}: a delivered log file carries the lines it delivered, so it is longer than \
         a bare gzip member, got {} bytes",
        body.len()
    );

    // And the group the cluster was never wired to receives nothing at all.
    for _ in 0..QUIET_LOOKS {
        let quiet = events_in(&emulator, UNWIRED_GROUP);
        assert!(
            quiet.is_empty(),
            "case {case:?}: the group {UNWIRED_GROUP:?} LoggingInfo never names must stay empty, \
             got {quiet:?}"
        );
        std::thread::sleep(LOOK);
    }
}
