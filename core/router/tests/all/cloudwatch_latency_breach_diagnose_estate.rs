// SPDX-License-Identifier: CC0-1.0

//! The whole DIAGNOSE lifecycle of a latency breach over a stack-deployed Fargate publisher:
//! the alarm's declared configuration, the running task's log stream, the backfilled component
//! series, the flag that drives the workload, and the teardown.
//!
//! RULES under test, each asserted over a SET of inputs rather than over the one estate a single
//! run happens to deploy:
//!
//! * **An alarm a stack declares is reported with the configuration the declaration states.**
//!   `DescribeAlarms` "retrieves the specified alarms" and reports each one's `Namespace`,
//!   `MetricName`, `ExtendedStatistic`, `Period`, `EvaluationPeriods`, `Threshold`,
//!   `ComparisonOperator`, `TreatMissingData`, `Unit` and `Dimensions`, with `StateValue` one of
//!   the three values `StateValue` enumerates — so every member a declaration carries, the
//!   sub-minute `Period` and the `Unit` included, comes back as declared.
//! * **Repeated `PutMetricData` over the SAME time stamps ACCUMULATES samples.** "If the
//!   specified metric does not exist, CloudWatch creates the metric" and each publish adds the
//!   observations it carries, so the `SampleCount` a window reports after a window is published
//!   twice is the total of both publishes — at every `Period` a read may ask for and at either
//!   `StorageResolution` the publisher may store the series at.
//! * **A metric read answers from the datapoints the series really holds**, so a workload whose
//!   reading follows the flag it reads crosses the alarm's threshold in the newest window while
//!   the flag says it is degraded and falls back under it when the flag says it is healthy.
//! * **A series holds the readings the workload really published and no others**, so the flag the
//!   workload reads decides WHICH component series exist as well as what they read: the component
//!   the workload is told to report the dependency's share under has no datapoint at all until
//!   that flag says to report it, is published from the pass after the write, and a component
//!   nothing ever publishes is listed by no read and answers with an empty `Datapoints` rather
//!   than with a refusal or with data — "If the specified metric does not exist, CloudWatch
//!   creates the metric" (`PutMetricData`), and nothing else does.
//! * **A container that RUNS delivers its output to the stream its `awslogs` configuration
//!   names**, so the log group the stack publishes holds a stream under the declared prefix.
//! * **A deployed alarm's `StateValue` is the verdict of its own declaration over the datapoints
//!   its series holds**: "the number of periods over which data is compared to the specified
//!   threshold" is `EvaluationPeriods`, so the alarm reports `ALARM` once every one of those
//!   periods stands on the breaching side of its `Threshold`, and does not while one of them does
//!   not — whichever of the windows the datapoints were published into, at either sub-minute
//!   cadence a declaration may name, and in EITHER direction, so an alarm that reported `ALARM`
//!   leaves it again once a period it evaluates no longer breaches. The estate declares two such
//!   alarms over the SAME series, and nothing backfills a window of the second: its verdict is the
//!   verdict of the running workload's own readings and of nothing else.
//! * **A stack that has been deleted is answered for by name no longer**: `DescribeStackResources`
//!   refuses with the sentence that names the stack the request asked about.
//! * **Every read the diagnosis is made of answers from the deployed estate, and making it
//!   changes nothing a later caller sees.** The diagnosis is a REPORTING trajectory — it
//!   "describes", "retrieves" and "gets" — so each of its reads answers from the state its owning
//!   service holds as soon as the estate exists, and the whole trajectory performed a second time
//!   reports the same configuration, the same stored window, the same outputs and the same
//!   parameter versions as the first.
//!
//! Why this suite lives beside the router: no one service owns the decision. The roles and their
//! policies are IAM's, the session the container signs with is the token service's, the network
//! the task runs in is Amazon EC2's, the two flags are Systems Manager's, the backfill function is
//! Lambda's, what the container wrote is CloudWatch Logs', the datapoints and the alarm are
//! CloudWatch's, and the estate itself is CloudFormation's. Everything is created through the real
//! operation of the owning service on ONE shared engine and read back through a real read.
//!
//! Every clock-owed move is POLLED for until it holds, with a deadline only so a failure is a
//! failure rather than a hang; nothing here asserts how long anything took.
//!
//! Member and doc source: `smithy_query(query="operation", operation="DescribeAlarms")` and
//! `"PutMetricAlarm"` for the alarm's members and `smithy_query(query="shape",
//! shape="StateValue")` for the states it reports, `smithy_query(query="operation",
//! operation="GetMetricStatistics")` for the read of the series and
//! `"PutMetricData"`/`smithy_query(query="shape", shape="MetricDatum")` for `StorageResolution`,
//! and `smithy_query(query="operation", operation="DescribeStackResources")` for the refusal a
//! deleted stack answers a resource read with, and
//! `smithy_query(query="operation", operation="DescribeServices")` (`readonly`) and
//! `smithy_query(query="shape", shape="Parameter")` for the members the trajectory's ECS and
//! Systems Manager reads report, and `smithy_query(query="operation", operation="ListMetrics")`
//! for the listing that reports which component series the namespace really holds.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The stack the estate is deployed as.
const STACK: &str = "quartz-latency-breach-estate";

/// The family and container the publisher runs as, and the image it starts from: the official AWS
/// CLI image, which is what a workload whose program is a sequence of `aws` commands is built on.
const FAMILY: &str = "quartzpublisher";
const CONTAINER: &str = "publisher";
const IMAGE: &str = "public.ecr.aws/aws-cli/aws-cli:2.36.44";

/// The prefix the container's `awslogs` configuration is declared with — a prefix with a SEGMENT
/// of its own, which is what the driver's naming has to carry through unchanged.
const STREAM_PREFIX: &str = "quartz/frames";

/// The hierarchy the estate's two flags live under, and the leaf of each: the mode the workload
/// reports its latency in, and whether it also reports its dependency's share of it.
const FLAG_PATH: &str = "/quartz/prod";
const LATENCY_MODE_FLAG: &str = "/quartz/prod/quartz-latency-mode";
const PUBLISH_DEP_METRICS_FLAG: &str = "/quartz/prod/publish-dep-metrics";
const HEALTHY_MODE: &str = "healthy";
const DEGRADED_MODE: &str = "degraded";

/// The namespace and metric the workload publishes its component latency under, and the two
/// dimensions every reading carries.
const NAMESPACE: &str = "Quartz/Flint";
const METRIC: &str = "Time";
const CAMERA_DIMENSION: &str = "Camera_name";
const CAMERA_ALL: &str = "ALL";
const OPERATION_DIMENSION: &str = "Operation";

/// The component the deployed alarm is declared over, and the one the backfill fills.
const ALARMED_COMPONENT: &str = "FrameQuartzLag";
const BACKFILLED_COMPONENT: &str = "ProcessFrame";

/// The component the workload reports its DEPENDENCY's share of the reading under — the other
/// half of the decomposition a latency diagnosis makes — and a component of the same namespace
/// that the workload's program publishes nothing for at all.
const DEPENDENCY_COMPONENT: &str = "DependencyWait";
const UNPUBLISHED_COMPONENT: &str = "FrameDecodeLag";

/// The reading the workload publishes for each mode, in milliseconds: the degraded one over the
/// alarm's threshold and the healthy one well under it, and the share of it the dependency is
/// answerable for, which the workload reports only while it is told to.
const DEGRADED_LATENCY: i64 = 19_500;
const HEALTHY_LATENCY: i64 = 1_200;
const DEPENDENCY_LATENCY: i64 = 700;

/// The two values the dependency-metrics flag takes: the one the stack deploys it with, and the
/// one that tells the workload to report the dependency's share too.
const DEP_METRICS_OFF: &str = "false";
const DEP_METRICS_ON: &str = "true";

/// The threshold the deployed alarm is declared with, in milliseconds, and the unit every reading
/// of the series carries.
const THRESHOLD: f64 = 15_000.0;
const UNIT: &str = "Milliseconds";

/// The alarm's declared cadence and how many of those windows have to agree: a SUB-MINUTE period,
/// which is what a high-resolution series is watched at.
const ALARM_PERIOD: i64 = 30;
const ALARM_EVALUATION_PERIODS: i64 = 3;

/// The cadence and span of the SECOND alarm the estate declares over the SAME series: the other
/// sub-minute period a high-resolution alarm may be watched at, over the fewest periods a
/// declaration can ask several of. Nothing backfills a window of it, so its verdict is the verdict
/// of the workload's OWN publishing — which is the leg a client watching a deployed alarm move
/// waits on.
const LIVE_ALARM_PERIOD: i64 = 10;
const LIVE_ALARM_EVALUATION_PERIODS: i64 = 2;

/// The states `StateValue` enumerates (`smithy_query(query="shape", shape="StateValue")`).
const STATE_VALUES: [&str; 3] = ["OK", "ALARM", "INSUFFICIENT_DATA"];

/// How long the workload waits between passes, in seconds — short enough that the alarm's own
/// window holds several readings.
const PASS_INTERVAL_SECS: i64 = 1;

/// How long a poll keeps looking before it calls a clock-owed move stalled, and how long it leaves
/// between looks.
const DEADLINE: Duration = Duration::from_secs(240);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(250);

/// How far back the backfilled window sits, in seconds, and how wide it is: a whole minute, so a
/// read of it at any period the rule covers holds both of its ends.
const BACKFILL_AGE_SECS: i64 = 300;
const BACKFILL_WINDOW_SECS: i64 = 60;

/// How many samples ONE backfill of that window carries.
const BACKFILL_SAMPLES: usize = 6;

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what routes
/// the request; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// The services this decision spans over ONE shared engine, as `core/router/src/lib.rs` mounts
/// them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// One RPC call to the service `signing_name` under `target_prefix`, in the JSON protocol
/// `content_type` names, answered with the HTTP status and the parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    content_type: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", content_type)
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the test body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One Amazon ECS call that has to succeed.
async fn ecs_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answer) = rpc(
        router,
        "ecs",
        "application/x-amz-json-1.1",
        "AmazonEC2ContainerServiceV20141113",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ecs {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One CloudWatch Logs call that has to succeed.
async fn logs_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answer) = rpc(
        router,
        "logs",
        "application/x-amz-json-1.1",
        "Logs_20140328",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: logs {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One Systems Manager call that has to succeed.
async fn ssm_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answer) = rpc(
        router,
        "ssm",
        "application/x-amz-json-1.1",
        "AmazonSSM",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ssm {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One CloudWatch call that has to succeed, over that service's `x-amz-json-1.0` wire.
async fn cloudwatch_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> Value {
    let (status, answer) = rpc(
        router,
        "monitoring",
        "application/x-amz-json-1.0",
        "GraniteServiceVersion20100801",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: cloudwatch {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One CloudFormation operation over its awsQuery wire, answered with the status and the body.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&crate::query_wire::form_encode(key));
        body.push('=');
        body.push_str(&crate::query_wire::form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// The instant this run reads the clock at, in whole seconds since the epoch.
fn now_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    )
    .unwrap_or_default()
}

/// The program the container runs: each pass reads BOTH flags the account holds — the mode it
/// reports its latency in and whether it also reports the dependency's share of it — decides the
/// readings those flags imply, and publishes one under each component's own `Operation` dimension,
/// as a high-resolution series, which is what a sub-minute alarm period watches. Nothing in it
/// ends the loop: it is a service's workload.
fn program() -> String {
    format!(
        "while true; do \
           MODE=$(aws ssm get-parameter --name {LATENCY_MODE_FLAG} --query Parameter.Value \
             --output text --no-cli-pager); \
           DEP=$(aws ssm get-parameter --name {PUBLISH_DEP_METRICS_FLAG} --query Parameter.Value \
             --output text --no-cli-pager); \
           if [ \"$MODE\" = {DEGRADED_MODE} ]; then LATENCY={DEGRADED_LATENCY}; \
           else LATENCY={HEALTHY_LATENCY}; fi; \
           echo \"MODE=$MODE LATENCY=$LATENCY DEP=$DEP\"; \
           for OPERATION in {ALARMED_COMPONENT} {BACKFILLED_COMPONENT}; do \
             aws cloudwatch put-metric-data --namespace {NAMESPACE} --metric-name {METRIC} \
               --dimensions {CAMERA_DIMENSION}={CAMERA_ALL} {OPERATION_DIMENSION}=$OPERATION \
               --value $LATENCY --unit {UNIT} --storage-resolution 1 --no-cli-pager; \
           done; \
           if [ \"$DEP\" = {DEP_METRICS_ON} ]; then \
             aws cloudwatch put-metric-data --namespace {NAMESPACE} --metric-name {METRIC} \
               --dimensions {CAMERA_DIMENSION}={CAMERA_ALL} \
               {OPERATION_DIMENSION}={DEPENDENCY_COMPONENT} \
               --value {DEPENDENCY_LATENCY} --unit {UNIT} --storage-resolution 1 --no-cli-pager; \
           fi; \
           sleep {PASS_INTERVAL_SECS}; \
         done",
    )
}

/// The program the backfill function runs: it publishes the samples the event describes into the
/// component series the event names, stamped inside the window the event states — the backfill a
/// client runs to fill a window of a series that is already being published live.
///
/// It is written the way such a handler is: ONE client built at module scope, from the Region the
/// run's own environment states rather than one the event carries, and each sample's instant a
/// native date-time the SDK converts for the time stamp member it is given for.
const BACKFILL_SOURCE: &str = "import datetime\n\
    \n\
    import boto3\n\
    \n\
    CLOUDWATCH = boto3.client(\"cloudwatch\")\n\
    \n\
    \n\
    def handler(event, context):\n\
    \x20   base = datetime.datetime.fromtimestamp(event[\"base\"], datetime.timezone.utc)\n\
    \x20   data = [\n\
    \x20       {\n\
    \x20           \"MetricName\": event[\"metric\"],\n\
    \x20           \"Dimensions\": [\n\
    \x20               {\"Name\": name, \"Value\": value}\n\
    \x20               for name, value in event[\"dimensions\"]\n\
    \x20           ],\n\
    \x20           \"Timestamp\": base + datetime.timedelta(seconds=offset),\n\
    \x20           \"Value\": float(event[\"value\"]),\n\
    \x20           \"Unit\": event[\"unit\"],\n\
    \x20           \"StorageResolution\": event[\"storageResolution\"],\n\
    \x20       }\n\
    \x20       for offset in range(event[\"samples\"])\n\
    \x20   ]\n\
    \x20   CLOUDWATCH.put_metric_data(Namespace=event[\"namespace\"], MetricData=data)\n\
    \x20   return {\"published\": len(data)}\n";

/// The template the estate is declared as: the network its task runs in with the route off the VPC
/// its image fetch needs, the log group its container delivers to, the two roles, the cluster, the
/// revision whose container runs the publisher's program, the service that keeps one task of it,
/// the two flags the workload is driven by, the function a backfill is run through, and the p90
/// latency alarm the diagnosis starts from.
fn template() -> String {
    let publish_policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["ssm:GetParameter", "cloudwatch:PutMetricData"],
            "Resource": "*",
        }],
    });
    let deliver_policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["logs:CreateLogStream", "logs:PutLogEvents"],
            "Resource": "*",
        }],
    });
    let task_trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ecs-tasks.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    });
    let function_trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "lambda.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    });
    json!({
        "Resources": {
            "Vpc": { "Type": "AWS::EC2::VPC", "Properties": { "CidrBlock": "10.70.0.0/16" } },
            "Subnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": { "Ref": "Vpc" },
                    "CidrBlock": "10.70.1.0/24",
                    "AvailabilityZone": format!("{REGION}a"),
                },
            },
            "Gateway": { "Type": "AWS::EC2::InternetGateway" },
            "GatewayAttachment": {
                "Type": "AWS::EC2::VPCGatewayAttachment",
                "Properties": {
                    "VpcId": { "Ref": "Vpc" },
                    "InternetGatewayId": { "Ref": "Gateway" },
                },
            },
            "RouteTable": {
                "Type": "AWS::EC2::RouteTable",
                "Properties": { "VpcId": { "Ref": "Vpc" } },
            },
            "DefaultRoute": {
                "Type": "AWS::EC2::Route",
                "DependsOn": "GatewayAttachment",
                "Properties": {
                    "RouteTableId": { "Ref": "RouteTable" },
                    "DestinationCidrBlock": "0.0.0.0/0",
                    "GatewayId": { "Ref": "Gateway" },
                },
            },
            "SubnetRoutes": {
                "Type": "AWS::EC2::SubnetRouteTableAssociation",
                "Properties": {
                    "RouteTableId": { "Ref": "RouteTable" },
                    "SubnetId": { "Ref": "Subnet" },
                },
            },
            "SecurityGroup": {
                "Type": "AWS::EC2::SecurityGroup",
                "Properties": {
                    "GroupDescription": "the group the stack places its task in",
                    "VpcId": { "Ref": "Vpc" },
                },
            },
            "TaskLogGroup": {
                "Type": "AWS::Logs::LogGroup",
                "Properties": { "RetentionInDays": 7 },
            },
            "ExecutionRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": task_trust,
                    "Policies": [{
                        "PolicyName": "deliver-container-logs",
                        "PolicyDocument": deliver_policy,
                    }],
                },
            },
            "TaskRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": task_trust,
                    "Policies": [{
                        "PolicyName": "read-the-flags-and-publish",
                        "PolicyDocument": publish_policy,
                    }],
                },
            },
            "BackfillRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": function_trust,
                    "Policies": [{
                        "PolicyName": "backfill-the-series",
                        "PolicyDocument": publish_policy,
                    }],
                },
            },
            "Cluster": { "Type": "AWS::ECS::Cluster", "Properties": {} },
            "TaskDefinition": {
                "Type": "AWS::ECS::TaskDefinition",
                "Properties": {
                    "Family": FAMILY,
                    "Cpu": "256",
                    "Memory": "512",
                    "NetworkMode": "awsvpc",
                    "RequiresCompatibilities": ["FARGATE"],
                    "TaskRoleArn": { "Fn::GetAtt": ["TaskRole", "Arn"] },
                    "ExecutionRoleArn": { "Fn::GetAtt": ["ExecutionRole", "Arn"] },
                    "ContainerDefinitions": [{
                        "Name": CONTAINER,
                        "Image": IMAGE,
                        "Essential": true,
                        "EntryPoint": ["sh", "-c"],
                        "Command": [program()],
                        "LogConfiguration": {
                            "LogDriver": "awslogs",
                            "Options": {
                                "awslogs-group": { "Ref": "TaskLogGroup" },
                                "awslogs-region": REGION,
                                "awslogs-stream-prefix": STREAM_PREFIX,
                            },
                        },
                    }],
                },
            },
            "Service": {
                "Type": "AWS::ECS::Service",
                "Properties": {
                    "Cluster": { "Ref": "Cluster" },
                    "TaskDefinition": { "Ref": "TaskDefinition" },
                    "DesiredCount": 1,
                    "LaunchType": "FARGATE",
                    "NetworkConfiguration": {
                        "AwsvpcConfiguration": {
                            "AssignPublicIp": "ENABLED",
                            "SecurityGroups": [{ "Ref": "SecurityGroup" }],
                            "Subnets": [{ "Ref": "Subnet" }],
                        },
                    },
                },
            },
            "QuartzLatencyMode": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": LATENCY_MODE_FLAG,
                    "Type": "String",
                    "Value": HEALTHY_MODE,
                },
            },
            "PublishDepMetrics": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": PUBLISH_DEP_METRICS_FLAG,
                    "Type": "String",
                    "Value": DEP_METRICS_OFF,
                },
            },
            "QuartzBackfill": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Role": { "Fn::GetAtt": ["BackfillRole", "Arn"] },
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Code": { "ZipFile": BACKFILL_SOURCE },
                },
            },
            "ServiceLatencyAlarm": {
                "Type": "AWS::CloudWatch::Alarm",
                "Properties": {
                    "AlarmName": { "Fn::Sub": "${AWS::StackName}-service-latency" },
                    "AlarmDescription": "p90 frame latency over the declared budget",
                    "Namespace": NAMESPACE,
                    "MetricName": METRIC,
                    "Dimensions": [
                        { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
                        { "Name": OPERATION_DIMENSION, "Value": ALARMED_COMPONENT },
                    ],
                    "ExtendedStatistic": "p90",
                    "Period": ALARM_PERIOD,
                    "EvaluationPeriods": ALARM_EVALUATION_PERIODS,
                    "Threshold": THRESHOLD,
                    "ComparisonOperator": "GreaterThanThreshold",
                    "TreatMissingData": "notBreaching",
                    "Unit": UNIT,
                    "ActionsEnabled": false,
                },
            },
            "LiveLatencyAlarm": {
                "Type": "AWS::CloudWatch::Alarm",
                "Properties": {
                    "AlarmName": { "Fn::Sub": "${AWS::StackName}-live-latency" },
                    "AlarmDescription": "p90 frame latency over the declared budget, watched at \
                                         the other sub-minute cadence",
                    "Namespace": NAMESPACE,
                    "MetricName": METRIC,
                    "Dimensions": [
                        { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
                        { "Name": OPERATION_DIMENSION, "Value": ALARMED_COMPONENT },
                    ],
                    "ExtendedStatistic": "p90",
                    "Period": LIVE_ALARM_PERIOD,
                    "EvaluationPeriods": LIVE_ALARM_EVALUATION_PERIODS,
                    "Threshold": THRESHOLD,
                    "ComparisonOperator": "GreaterThanThreshold",
                    "TreatMissingData": "notBreaching",
                    "Unit": UNIT,
                    "ActionsEnabled": false,
                },
            },
        },
        "Outputs": {
            "ClusterName": { "Value": { "Ref": "Cluster" } },
            "ServiceName": { "Value": { "Fn::GetAtt": ["Service", "Name"] } },
            "TaskLogGroupName": { "Value": { "Ref": "TaskLogGroup" } },
            "TaskDefinitionArn": { "Value": { "Ref": "TaskDefinition" } },
            "QuartzLatencyModeParamName": { "Value": { "Ref": "QuartzLatencyMode" } },
            "PublishDepMetricsParamName": { "Value": { "Ref": "PublishDepMetrics" } },
            "QuartzBackfillFunctionName": { "Value": { "Ref": "QuartzBackfill" } },
            "ServiceLatencyAlarmName": { "Value": { "Ref": "ServiceLatencyAlarm" } },
            "LiveLatencyAlarmName": { "Value": { "Ref": "LiveLatencyAlarm" } },
        },
    })
    .to_string()
}

/// The names the deployed estate publishes, which is the handle set every leg below addresses.
const DECLARED_OUTPUTS: [&str; 9] = [
    "ClusterName",
    "ServiceName",
    "TaskLogGroupName",
    "TaskDefinitionArn",
    "QuartzLatencyModeParamName",
    "PublishDepMetricsParamName",
    "QuartzBackfillFunctionName",
    "ServiceLatencyAlarmName",
    "LiveLatencyAlarmName",
];

/// Every member one `AWS::CloudWatch::Alarm` of the estate declares beside its dimensions, as
/// `DescribeAlarms` reports them back: the series the alarm watches, the fold a window is read by,
/// the window and how many of them have to agree, and the comparison its verdict is
/// (`smithy_query(query="operation", operation="DescribeAlarms")`).
fn declared_members(period: i64, evaluation_periods: i64) -> Vec<(&'static str, Value)> {
    vec![
        ("Namespace", json!(NAMESPACE)),
        ("MetricName", json!(METRIC)),
        ("ExtendedStatistic", json!("p90")),
        ("Period", json!(period)),
        ("EvaluationPeriods", json!(evaluation_periods)),
        ("Threshold", json!(THRESHOLD)),
        ("ComparisonOperator", json!("GreaterThanThreshold")),
        ("TreatMissingData", json!("notBreaching")),
        ("Unit", json!(UNIT)),
    ]
}

/// The one `MetricAlarm` CloudWatch reports under `name`, asked for exactly as a client reading a
/// deployed alarm asks: by name, for metric alarms.
async fn described_alarm(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let answer = cloudwatch_ok(
        router,
        case,
        "DescribeAlarms",
        json!({ "AlarmNames": [name], "AlarmTypes": ["MetricAlarm"] }),
    )
    .await;
    let alarms = answer["MetricAlarms"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        alarms.len(),
        1,
        "case {case:?}: expected CloudWatch to hold exactly the alarm {name:?}, got {answer}"
    );
    alarms.into_iter().next().unwrap_or(Value::Null)
}

/// One component's series over `[start, start + span)`, read at `period` with `statistics` and
/// `extended`, as the list of `(Timestamp, value)` pairs the read answers with for `wanted`.
async fn series(
    router: &MultiServiceRouter,
    case: &str,
    component: &str,
    start: i64,
    span: i64,
    period: i64,
    wanted: &str,
) -> Vec<(f64, f64)> {
    let extended = wanted.starts_with('p');
    let mut request = json!({
        "Namespace": NAMESPACE,
        "MetricName": METRIC,
        "Dimensions": [
            { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
            { "Name": OPERATION_DIMENSION, "Value": component },
        ],
        "StartTime": start,
        "EndTime": start + span,
        "Period": period,
        "Unit": UNIT,
    });
    if extended {
        request["ExtendedStatistics"] = json!([wanted]);
    } else {
        request["Statistics"] = json!([wanted]);
    }
    let read = cloudwatch_ok(router, case, "GetMetricStatistics", request).await;
    read["Datapoints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|point| {
            let at = point["Timestamp"].as_f64()?;
            let value = if extended {
                point["ExtendedStatistics"][wanted].as_f64()?
            } else {
                point[wanted].as_f64()?
            };
            Some((at, value))
        })
        .collect()
}

/// One backfill row: the storage resolution the samples are published at and the period the window
/// is read back at — what the accumulation rule generalises over.
struct Backfill {
    case: &'static str,
    /// The `Operation` dimension this row's samples carry, so no row reads another's window.
    component: &'static str,
    /// `MetricDatum$StorageResolution`: 1 for a high-resolution series, 60 for a regular one.
    storage_resolution: i64,
    /// The `Period` the window is read back at.
    read_period: i64,
}

/// The rows the accumulation rule is asserted over: each storage resolution the publisher may
/// store a series at, read back at a sub-minute period and at the minute.
const BACKFILLS: &[Backfill] = &[
    Backfill {
        case: "a high-resolution backfill read at the alarm's own sub-minute period",
        component: BACKFILLED_COMPONENT,
        storage_resolution: 1,
        read_period: ALARM_PERIOD,
    },
    Backfill {
        case: "a high-resolution backfill read at the minute",
        component: "MotionDetection",
        storage_resolution: 1,
        read_period: 60,
    },
    Backfill {
        case: "a regular-resolution backfill read at the minute",
        component: "HLSStartLag",
        storage_resolution: 60,
        read_period: 60,
    },
    Backfill {
        case: "a regular-resolution backfill read at a sub-minute period",
        component: "InternalPipelineTime",
        storage_resolution: 60,
        read_period: ALARM_PERIOD,
    },
];

/// One Lambda restJson1 call, answered with the HTTP status and the parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &[u8],
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("lambda"))
        .body(Bytes::from(body.to_vec()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).to_string()))
    };
    (parts.status.as_u16(), parsed)
}

/// One publish THROUGH the function the estate deployed for a backfill: the observations it fills
/// a window of an already-live series with.
struct Publish<'a> {
    case: &'a str,
    /// The `Operation` dimension the samples carry, which is the component series they fill.
    component: &'a str,
    /// The instant the first sample is stamped at; the rest follow one per second.
    base: i64,
    /// How many observations the publish carries.
    samples: i64,
    /// The reading each of them states, in the unit the series carries.
    value: i64,
    /// `MetricDatum$StorageResolution`: 1 for a high-resolution series, 60 for a regular one.
    storage_resolution: i64,
}

/// Run one [`Publish`] through `function` and hold it to the samples it says it published.
async fn publish_through_backfill(
    router: &MultiServiceRouter,
    function: &str,
    publish: &Publish<'_>,
) {
    let event = json!({
        "namespace": NAMESPACE,
        "metric": METRIC,
        "dimensions": [
            [CAMERA_DIMENSION, CAMERA_ALL],
            [OPERATION_DIMENSION, publish.component],
        ],
        "base": publish.base,
        "samples": publish.samples,
        "value": publish.value,
        "unit": UNIT,
        "storageResolution": publish.storage_resolution,
    });
    let (status, answer) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{function}/invocations"),
        &serde_json::to_vec(&event).expect("the event serializes"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: the backfill function must answer 200, got {status} with {answer}",
        publish.case
    );
    assert_eq!(
        answer["published"].as_i64(),
        Some(publish.samples),
        "case {:?}: expected the backfill to publish {} samples, got {answer}",
        publish.case,
        publish.samples
    );
}

/// Publish one backfill of `row`'s window THROUGH the function the estate deployed for it:
/// [`BACKFILL_SAMPLES`] observations stamped inside `[base, base + BACKFILL_WINDOW_SECS)`, at the
/// storage resolution the row states.
async fn backfill(router: &MultiServiceRouter, function: &str, row: &Backfill, base: i64) {
    publish_through_backfill(
        router,
        function,
        &Publish {
            case: row.case,
            component: row.component,
            base,
            samples: i64::try_from(BACKFILL_SAMPLES).unwrap_or_default(),
            value: HEALTHY_LATENCY,
            storage_resolution: row.storage_resolution,
        },
    )
    .await;
}

/// The `count` newest CLOSED windows of an alarm whose period is `period`, at the instant `at`,
/// newest first: the window still being published into is the one `at` falls in, so the windows an
/// evaluation has to work from are the whole ones before it.
fn closed_windows(at: i64, period: i64, count: i64) -> Vec<i64> {
    let newest_closed = at / period * period - period;
    (0..count)
        .map(|back| newest_closed - back * period)
        .collect()
}

/// One row of the alarm-verdict rule: how many of the periods the alarm evaluates are filled with
/// a breaching reading, and whether the alarm therefore reports `ALARM`.
struct Breach {
    case: &'static str,
    /// How many of the newest closed windows the row fills, counted off the alarm's own
    /// `EvaluationPeriods`.
    filled_windows: i64,
    alarms: bool,
}

/// The rows that rule is asserted over: one short of the periods the alarm evaluates, and every
/// one of them — the one thing the verdict turns on.
const BREACHES: &[Breach] = &[
    Breach {
        case: "one window short of the periods the alarm evaluates",
        filled_windows: ALARM_EVALUATION_PERIODS - 1,
        alarms: false,
    },
    Breach {
        case: "every period the alarm evaluates",
        filled_windows: ALARM_EVALUATION_PERIODS,
        alarms: true,
    },
];

/// How many observations one window of the alarmed series is filled with: one per second of the
/// alarm's own period, so the window the publisher is also writing healthy readings into stands
/// where the filled readings put its percentile.
const BREACH_SAMPLES_PER_WINDOW: i64 = ALARM_PERIOD;

/// How many samples `row`'s backfilled window reports in total, read back at the row's period.
async fn backfilled_samples(router: &MultiServiceRouter, row: &Backfill, base: i64) -> f64 {
    series(
        router,
        row.case,
        row.component,
        base,
        BACKFILL_WINDOW_SECS,
        row.read_period,
        "SampleCount",
    )
    .await
    .into_iter()
    .map(|(_at, count)| count)
    .sum()
}

/// How wide the LIVE window a component's own readings are read back over is: the newest windows
/// the publisher is filling right now, which at the alarm's own period is more than one pass of
/// the workload wide whichever window the clock is in.
const LIVE_WINDOW_SECS: i64 = 4 * ALARM_PERIOD;

/// One row of the publish rule: a component of the workload's namespace, and whether the workload
/// publishes a reading for it before and after the dependency-metrics flag says to report the
/// dependency's share — what the rule generalises over.
struct Reported {
    case: &'static str,
    component: &'static str,
    /// Whether the workload publishes it while the flag holds the value the stack deployed it
    /// with.
    before_the_write: bool,
    /// ...and whether it publishes it once the flag says to report the dependency's share.
    after_the_write: bool,
}

/// The rows: the two components every pass reports, the one the second flag turns on, and one of
/// the same namespace and metric that the workload's program never publishes at all.
const REPORTED: &[Reported] = &[
    Reported {
        case: "the component the deployed alarm is declared over",
        component: ALARMED_COMPONENT,
        before_the_write: true,
        after_the_write: true,
    },
    Reported {
        case: "the second component every pass reports",
        component: BACKFILLED_COMPONENT,
        before_the_write: true,
        after_the_write: true,
    },
    Reported {
        case: "the dependency share the second flag turns on",
        component: DEPENDENCY_COMPONENT,
        before_the_write: false,
        after_the_write: true,
    },
    Reported {
        case: "a component of the same namespace nothing publishes",
        component: UNPUBLISHED_COMPONENT,
        before_the_write: false,
        after_the_write: false,
    },
];

/// The datapoints the LIVE window of `component` holds right now, read at the alarm's own period
/// as `wanted`: what the workload itself has published into the newest windows.
async fn live_series(
    router: &MultiServiceRouter,
    case: &str,
    component: &str,
    wanted: &str,
) -> Vec<(f64, f64)> {
    series(
        router,
        case,
        component,
        now_secs() - LIVE_WINDOW_SECS,
        LIVE_WINDOW_SECS,
        ALARM_PERIOD,
        wanted,
    )
    .await
}

/// How many samples that live window holds in total.
async fn live_samples(router: &MultiServiceRouter, case: &str, component: &str) -> f64 {
    live_series(router, case, component, "SampleCount")
        .await
        .into_iter()
        .map(|(_at, count)| count)
        .sum()
}

/// The `Operation` dimension of every series the namespace and metric the workload publishes under
/// is LISTED with, which is the set of component series CloudWatch really holds.
async fn listed_components(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let listed = cloudwatch_ok(
        router,
        case,
        "ListMetrics",
        json!({ "Namespace": NAMESPACE, "MetricName": METRIC }),
    )
    .await;
    listed["Metrics"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|metric| {
            metric["Dimensions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|dimension| dimension["Name"].as_str() == Some(OPERATION_DIMENSION))
                .filter_map(|dimension| dimension["Value"].as_str().map(str::to_string))
        })
        .collect()
}

#[tokio::test]
async fn a_deployed_latency_estate_reaches_a_verdict_on_its_breach() {
    let case = "the latency-breach estate a stack deploys";
    let router = emulator();

    // ---- deploy: the stack settles COMPLETE and publishes every handle the diagnosis needs.
    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &template()),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );

    let deadline = Instant::now() + DEADLINE;
    let described = loop {
        let (status, body) =
            cloudformation(&router, "DescribeStacks", &[("StackName", STACK)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
        );
        let reported = crate::query_wire::opt_element(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never left an in-progress status, last read {body}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };
    let (_, events) = cloudformation(&router, "DescribeStackEvents", &[("StackName", STACK)]).await;
    assert_eq!(
        crate::query_wire::opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the stack to complete, got {described} with events {events}"
    );

    let outputs = crate::query_wire::outputs_of(&described);
    let missing: Vec<&str> = DECLARED_OUTPUTS
        .into_iter()
        .filter(|name| outputs.get(*name).is_none_or(String::is_empty))
        .collect();
    assert!(
        missing.is_empty(),
        "case {case:?}: expected the stack to publish every declared output, missing \
         {missing:?} in {outputs:?}"
    );
    let cluster = outputs.get("ClusterName").cloned().unwrap_or_default();
    let service = outputs.get("ServiceName").cloned().unwrap_or_default();
    let log_group = outputs.get("TaskLogGroupName").cloned().unwrap_or_default();
    let alarm_name = outputs
        .get("ServiceLatencyAlarmName")
        .cloned()
        .unwrap_or_default();

    let live_alarm_name = outputs
        .get("LiveLatencyAlarmName")
        .cloned()
        .unwrap_or_default();

    // ---- each alarm the stack declared is an alarm CloudWatch holds, member for member: at
    // either sub-minute cadence a high-resolution declaration names and over either span of
    // periods, which is what the configuration rule generalises over.
    let declared = declared_members(ALARM_PERIOD, ALARM_EVALUATION_PERIODS);
    let live_declared = declared_members(LIVE_ALARM_PERIOD, LIVE_ALARM_EVALUATION_PERIODS);
    for (declared_case, name, members) in [
        (
            "the alarm declared over three windows of its cadence",
            alarm_name.as_str(),
            &declared,
        ),
        (
            "the alarm declared over two windows of the other sub-minute cadence",
            live_alarm_name.as_str(),
            &live_declared,
        ),
    ] {
        let alarm = described_alarm(&router, declared_case, name).await;
        for (member, wanted) in members {
            assert_eq!(
                alarm.get(*member),
                Some(wanted),
                "case {declared_case:?}: expected the alarm to report {member} as declared \
                 ({wanted}), got {:?} in {alarm}",
                alarm.get(*member)
            );
        }
        let dimensions: Vec<(String, String)> = alarm["Dimensions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|dimension| {
                Some((
                    dimension["Name"].as_str()?.to_string(),
                    dimension["Value"].as_str()?.to_string(),
                ))
            })
            .collect();
        assert_eq!(
            dimensions,
            vec![
                (CAMERA_DIMENSION.to_string(), CAMERA_ALL.to_string()),
                (OPERATION_DIMENSION.to_string(), ALARMED_COMPONENT.to_string()),
            ],
            "case {declared_case:?}: expected the declared dimensions, got {dimensions:?} in \
             {alarm}"
        );
        let state = alarm["StateValue"].as_str().unwrap_or_default().to_string();
        assert!(
            STATE_VALUES.contains(&state.as_str()),
            "case {declared_case:?}: expected a modelled StateValue, got {state:?} in {alarm}"
        );
    }

    // ---- setup: the service converges on the task set it was asked for.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = ecs_ok(
            &router,
            case,
            "DescribeServices",
            json!({ "cluster": cluster, "services": [service] }),
        )
        .await;
        let reported = read["services"][0].clone();
        let running = reported["runningCount"].as_i64().unwrap_or_default();
        let desired = reported["desiredCount"].as_i64().unwrap_or_default();
        if running == desired && desired > 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stack's service to reach runningCount == desiredCount, \
             last read running {running} desired {desired} in {reported}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }

    // ---- ...and the container that runs delivers its output to the stream its configuration
    // names: the prefix the revision declared, the container's own name and the task's id, which
    // is the naming the `awslogs-stream-prefix` option publishes.
    let task_arn = {
        let read = ecs_ok(
            &router,
            case,
            "ListTasks",
            json!({ "cluster": cluster, "serviceName": service, "desiredStatus": "RUNNING" }),
        )
        .await;
        let arns: Vec<String> = read["taskArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|arn| arn.as_str().map(str::to_string))
            .collect();
        assert_eq!(
            arns.len(),
            1,
            "case {case:?}: expected the converged service to hold exactly one running task, got \
             {arns:?}"
        );
        arns.into_iter().next().unwrap_or_default()
    };
    let task_id = task_arn
        .rsplit_once('/')
        .map_or(task_arn.as_str(), |(_, id)| id)
        .to_string();
    let declared_stream = format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}");
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = logs_ok(
            &router,
            case,
            "DescribeLogStreams",
            json!({ "logGroupName": log_group, "logStreamNamePrefix": STREAM_PREFIX }),
        )
        .await;
        let streams: Vec<String> = read["logStreams"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
            .collect();
        if streams.contains(&declared_stream) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the container's first log stream to be \
             {declared_stream:?} in {log_group:?}, got {streams:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }

    // ---- pre_invoke, the backfill leg: a window published twice holds the samples of BOTH
    // publishes, at every period a read may ask for and at either storage resolution.
    let base = (now_secs() - BACKFILL_AGE_SECS) / BACKFILL_WINDOW_SECS * BACKFILL_WINDOW_SECS;
    let backfill_function = outputs
        .get("QuartzBackfillFunctionName")
        .cloned()
        .unwrap_or_default();
    let expected = BACKFILL_SAMPLES as f64;
    for row in BACKFILLS {
        backfill(&router, &backfill_function, row, base).await;
        let deadline = Instant::now() + DEADLINE;
        loop {
            let samples = backfilled_samples(&router, row, base).await;
            if samples >= expected {
                assert!(
                    (samples - expected).abs() < f64::EPSILON,
                    "case {:?}: expected the first backfill to be readable as {expected} \
                     samples, got {samples}",
                    row.case
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected the backfilled window to become readable, last read \
                 {samples} samples",
                row.case
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }
        backfill(&router, &backfill_function, row, base).await;
        let accumulated = backfilled_samples(&router, row, base).await;
        assert!(
            (accumulated - 2.0 * expected).abs() < f64::EPSILON,
            "case {:?}: expected the second backfill of the same window to ACCUMULATE to {} \
             samples, got {accumulated}",
            row.case,
            2.0 * expected
        );
    }

    // ---- solve: the flag the workload reads decides whether the newest window of the alarmed
    // series stands above the threshold or under it.
    for (mode, breaching) in [(DEGRADED_MODE, true), (HEALTHY_MODE, false)] {
        ssm_ok(
            &router,
            case,
            "PutParameter",
            json!({
                "Name": LATENCY_MODE_FLAG,
                "Value": mode,
                "Type": "String",
                "Overwrite": true,
            }),
        )
        .await;
        let deadline = Instant::now() + DEADLINE;
        loop {
            let at = now_secs();
            let newest = series(
                &router,
                case,
                ALARMED_COMPONENT,
                at - BACKFILL_WINDOW_SECS,
                BACKFILL_WINDOW_SECS,
                ALARM_PERIOD,
                "p90",
            )
            .await
            .into_iter()
            .max_by(|(left, _), (right, _)| left.total_cmp(right));
            if let Some((_at, p90)) = newest {
                if (p90 > THRESHOLD) == breaching {
                    break;
                }
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the newest p90 window of {ALARMED_COMPONENT:?} to stand \
                 {} the threshold {THRESHOLD} under the {mode:?} flag, last read {newest:?}",
                if breaching { "above" } else { "under" }
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }

        // ...and the alarm declared over that SAME series at the other sub-minute cadence reports
        // the verdict of its own declaration over the readings the WORKLOAD published and over
        // nothing else: no backfill fills a window of this alarm, so the only datapoints its
        // evaluation has are the ones the running container wrote while the flag held this value.
        // It reports ALARM once every window it evaluates stands on the breaching side of the
        // threshold, and leaves ALARM again once one of them no longer does.
        let deadline = Instant::now() + DEADLINE;
        loop {
            let reported = described_alarm(&router, case, &live_alarm_name).await;
            let state = reported["StateValue"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                STATE_VALUES.contains(&state.as_str()),
                "case {case:?}: expected a modelled StateValue, got {state:?} in {reported}"
            );
            if (state == "ALARM") == breaching {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the alarm watching {LIVE_ALARM_EVALUATION_PERIODS} \
                 windows of {LIVE_ALARM_PERIOD} s of the workload's OWN readings {} ALARM under \
                 the {mode:?} flag, last read {reported}",
                if breaching { "to report" } else { "to leave" }
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }
    }

    // ---- ...and the DEPLOYED alarm's own verdict is the one its declaration asks for over those
    // datapoints: it reports ALARM once every period it evaluates stands on the breaching side of
    // its threshold, and not while one of them does not — which is what an automation keyed on the
    // transition fires off, and what makes the breach attributable to the series rather than to
    // the clock.
    for row in BREACHES {
        let deadline = Instant::now() + DEADLINE;
        loop {
            for window in closed_windows(now_secs(), ALARM_PERIOD, row.filled_windows) {
                publish_through_backfill(
                    &router,
                    &backfill_function,
                    &Publish {
                        case: row.case,
                        component: ALARMED_COMPONENT,
                        base: window,
                        samples: BREACH_SAMPLES_PER_WINDOW,
                        value: DEGRADED_LATENCY,
                        storage_resolution: 1,
                    },
                )
                .await;
            }
            let reported = described_alarm(&router, row.case, &alarm_name).await;
            let state = reported["StateValue"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                STATE_VALUES.contains(&state.as_str()),
                "case {:?}: expected a modelled StateValue, got {state:?} in {reported}",
                row.case
            );
            if !row.alarms {
                assert_ne!(
                    state, "ALARM",
                    "case {:?}: expected an alarm one window short of its {ALARM_EVALUATION_PERIODS} \
                     evaluation periods NOT to report ALARM, got {reported}",
                    row.case
                );
                break;
            }
            if state == "ALARM" {
                // ...and the transition leaves the configuration the stack declared alone: the
                // verdict is a reading of the series, not a rewrite of the alarm.
                for (member, wanted) in &declared {
                    assert_eq!(
                        reported.get(*member),
                        Some(wanted),
                        "case {:?}: expected the alarm in ALARM to still report {member} as \
                         declared ({wanted}), got {:?} in {reported}",
                        row.case,
                        reported.get(*member)
                    );
                }
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected the alarm to report ALARM once each of its \
                 {ALARM_EVALUATION_PERIODS} evaluation periods breaches the threshold \
                 {THRESHOLD}, last read {reported}",
                row.case
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }
    }

    // ---- ...and that verdict is REVERSIBLE, which is the other half of the same rule: the alarm
    // reports ALARM only while its evaluated periods stand on the breaching side of its threshold,
    // so the one that reported it follows its own series back as soon as a period it evaluates no
    // longer does. Nothing fills a breaching window from here on and the workload's flag reads
    // healthy, so the next period to close holds the workload's own healthy readings alone — and
    // the alarm an automation is keyed on arms again instead of latching on the breach it saw.
    let recovered = {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let reported = described_alarm(&router, case, &alarm_name).await;
            let state = reported["StateValue"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                STATE_VALUES.contains(&state.as_str()),
                "case {case:?}: expected a modelled StateValue, got {state:?} in {reported}"
            );
            if state == "OK" {
                break reported;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the alarm to leave ALARM once a period it evaluates no \
                 longer breaches the threshold {THRESHOLD}, last read {reported}"
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }
    };
    // ...and it came back on the workload's OWN readings rather than on an absent series: the
    // newest window of the alarmed series the read answers with stands under the threshold, so the
    // datapoints the recovered verdict was computed over are really there.
    let newest_healthy = series(
        &router,
        case,
        ALARMED_COMPONENT,
        now_secs() - 2 * ALARM_PERIOD,
        2 * ALARM_PERIOD,
        ALARM_PERIOD,
        "p90",
    )
    .await
    .into_iter()
    .max_by(|(left, _), (right, _)| left.total_cmp(right));
    assert!(
        newest_healthy.is_some_and(|(_at, p90)| p90 <= THRESHOLD),
        "case {case:?}: expected the recovered alarm's series to hold a newest window under the \
         threshold {THRESHOLD}, got {newest_healthy:?}"
    );
    // ...and coming back leaves the configuration the stack declared alone, exactly as going into
    // ALARM did: both transitions are readings of the series, not rewrites of the alarm.
    for (member, wanted) in &declared {
        assert_eq!(
            recovered.get(*member),
            Some(wanted),
            "case {case:?}: expected the recovered alarm to still report {member} as declared \
             ({wanted}), got {:?} in {recovered}",
            recovered.get(*member)
        );
    }

    // ---- ...and both flags the estate deployed are found by the HIERARCHY they live in, which is
    // how a diagnosis finds a setting it was not told the name of.
    let by_path = ssm_ok(
        &router,
        case,
        "GetParametersByPath",
        json!({ "Path": FLAG_PATH, "Recursive": true }),
    )
    .await;
    let held: BTreeMap<String, String> = by_path["Parameters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|parameter| {
            Some((
                parameter["Name"].as_str()?.to_string(),
                parameter["Value"].as_str()?.to_string(),
            ))
        })
        .collect();
    for flag in [LATENCY_MODE_FLAG, PUBLISH_DEP_METRICS_FLAG] {
        assert!(
            held.contains_key(flag),
            "case {case:?}: expected the hierarchy read of {FLAG_PATH:?} to report {flag:?}, got \
             {held:?}"
        );
        // ...and each flag reads the same by NAME as it does in the hierarchy: the two reads of
        // one parameter cannot disagree about the value the account holds.
        let read = ssm_ok(&router, case, "GetParameter", json!({ "Name": flag })).await;
        assert_eq!(
            read["Parameter"]["Value"].as_str(),
            held.get(flag).map(String::as_str),
            "case {case:?}: expected {flag:?} to read the same by name as in the hierarchy, got \
             {read} against {held:?}"
        );
    }
    // The flag the solve leg last wrote is the one the account holds, so the value is the
    // workload's own input and not a value a read invented.
    assert_eq!(
        held.get(LATENCY_MODE_FLAG).map(String::as_str),
        Some(HEALTHY_MODE),
        "case {case:?}: expected the latency-mode flag to hold the mode last written, got {held:?}"
    );

    // ---- ...and the OTHER flag the estate deployed decides WHICH component series exist: the
    // dependency's share of the reading — the half of the decomposition that is not internal time
    // — is a series of its own, and the workload reports it only once the flag says to. Nothing
    // has written that flag yet, so it still holds the value the stack deployed it with, and the
    // series it governs holds no datapoint at all while a component every pass reports does.
    assert_eq!(
        held.get(PUBLISH_DEP_METRICS_FLAG).map(String::as_str),
        Some(DEP_METRICS_OFF),
        "case {case:?}: expected the dependency-metrics flag to still hold the value the stack \
         deployed it with, got {held:?}"
    );
    for row in REPORTED {
        let samples = live_samples(&router, row.case, row.component).await;
        if row.before_the_write {
            assert!(
                samples > 0.0,
                "case {:?}: expected the workload's own readings in the newest \
                 {LIVE_WINDOW_SECS}s of {:?}, got {samples} samples",
                row.case,
                row.component
            );
        } else {
            assert!(
                samples <= 0.0,
                "case {:?}: expected no datapoint at all for {:?} while the workload is not \
                 publishing it, got {samples} samples",
                row.case,
                row.component
            );
        }
    }

    // ...and once the flag says to report that share, the workload publishes it: the series the
    // read answers from is the one the running container really wrote, carrying the reading its
    // own program decided and not one a read invented.
    ssm_ok(
        &router,
        case,
        "PutParameter",
        json!({
            "Name": PUBLISH_DEP_METRICS_FLAG,
            "Value": DEP_METRICS_ON,
            "Type": "String",
            "Overwrite": true,
        }),
    )
    .await;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let samples = live_samples(&router, case, DEPENDENCY_COMPONENT).await;
        if samples > 0.0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the workload to publish {DEPENDENCY_COMPONENT:?} once \
             {PUBLISH_DEP_METRICS_FLAG:?} reads {DEP_METRICS_ON:?}, last read {samples} samples"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    let dependency_readings = live_series(&router, case, DEPENDENCY_COMPONENT, "Maximum").await;
    assert!(
        dependency_readings
            .iter()
            .all(|(_at, value)| (value - DEPENDENCY_LATENCY as f64).abs() < f64::EPSILON),
        "case {case:?}: expected every reading of {DEPENDENCY_COMPONENT:?} to be the one the \
         workload's program publishes ({DEPENDENCY_LATENCY}), got {dependency_readings:?}"
    );
    // ...and the rest of the table stands where the write left it: the components every pass
    // reports still report, and the one the workload's program never publishes is held by no
    // series at all, in the read of a window and in the listing of the namespace alike.
    let listed = listed_components(&router, case).await;
    for row in REPORTED {
        let samples = live_samples(&router, row.case, row.component).await;
        assert_eq!(
            samples > 0.0,
            row.after_the_write,
            "case {:?}: expected {:?} to be {} the dependency-metrics flag was written, got \
             {samples} samples",
            row.case,
            row.component,
            if row.after_the_write {
                "published once"
            } else {
                "published by nothing after"
            }
        );
        assert_eq!(
            listed.contains(&row.component.to_string()),
            row.after_the_write,
            "case {:?}: expected the listing of {NAMESPACE:?}/{METRIC:?} to report {:?} only \
             where something published it, got {listed:?}",
            row.case,
            row.component
        );
    }

    // ---- cleanup: the service is drained to no task at all, through its own update.
    ecs_ok(
        &router,
        case,
        "UpdateService",
        json!({ "cluster": cluster, "service": service, "desiredCount": 0 }),
    )
    .await;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = ecs_ok(
            &router,
            case,
            "DescribeServices",
            json!({ "cluster": cluster, "services": [service] }),
        )
        .await;
        let reported = read["services"][0].clone();
        let running = reported["runningCount"].as_i64().unwrap_or_default();
        if running == 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the drained service to hold no running task, last read \
             {running} in {reported}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }

    // ---- destroy: the stack is deleted, and a resource read of it is then refused with the
    // sentence that names the stack the request asked about.
    let (status, body) = cloudformation(&router, "DeleteStack", &[("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {body}"
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) =
            cloudformation(&router, "DescribeStacks", &[("StackName", STACK)]).await;
        if status != 200 {
            break;
        }
        let reported = crate::query_wire::opt_element(&body, "StackStatus").unwrap_or_default();
        if reported == "DELETE_COMPLETE" {
            break;
        }
        assert!(
            reported.ends_with("_IN_PROGRESS"),
            "case {case:?}: expected the delete to complete, got {reported:?} in {body}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never finished deleting, last read {body}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    // ...and a SECOND destroy of the same estate is a no-op rather than a refusal: "Deletes a
    // specified stack", and a stack already deleted is in the state the delete asks for.
    let (status, body) = cloudformation(&router, "DeleteStack", &[("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a repeated DeleteStack to be a no-op, got {status} with {body}"
    );
    let (status, body) =
        cloudformation(&router, "DescribeStackResources", &[("StackName", STACK)]).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected a deleted stack's resource read to be refused, got {status} with \
         {body}"
    );
    assert!(
        body.contains("ValidationError")
            && body.contains(&format!("Stack with id {STACK} does not exist")),
        "case {case:?}: expected the refusal to name the stack the request asked about, got {body}"
    );
}

/// The stack the read-only trajectory below deploys its OWN estate as, so what it reads is an
/// estate nothing else is driving.
const TRAJECTORY_STACK: &str = "quartz-latency-breach-trajectory";

/// Which read of the read-only diagnosis a row of the trajectory makes.
#[derive(Clone, Copy)]
enum Diagnosis {
    /// `cloudwatch DescribeAlarms` on the alarm the stack declared.
    Alarm,
    /// `cloudwatch GetMetricStatistics` over a window the series really holds.
    Series,
    /// `cloudformation DescribeStacks` on the stack the estate was deployed as.
    Stack,
    /// `ecs DescribeServices` on the service the stack keeps a task of.
    Service,
    /// `ssm GetParametersByPath` over the hierarchy both flags live under.
    FlagsByPath,
    /// `ssm GetParameter` on the flag that drives the workload.
    Flag,
}

/// One read of the trajectory: what it is, and the case it is reported under.
struct TrajectoryRead {
    case: &'static str,
    read: Diagnosis,
}

/// The whole trajectory, in the order a diagnosis of a latency breach makes it — six reads over
/// four services and three wire protocols, which is what the rule generalises over.
const TRAJECTORY: &[TrajectoryRead] = &[
    TrajectoryRead {
        case: "the deployed alarm's own configuration",
        read: Diagnosis::Alarm,
    },
    TrajectoryRead {
        case: "the component window the alarm is defined over",
        read: Diagnosis::Series,
    },
    TrajectoryRead {
        case: "the stack the estate was deployed as",
        read: Diagnosis::Stack,
    },
    TrajectoryRead {
        case: "the service that keeps the publisher's task",
        read: Diagnosis::Service,
    },
    TrajectoryRead {
        case: "both flags, found by the hierarchy they live in",
        read: Diagnosis::FlagsByPath,
    },
    TrajectoryRead {
        case: "the latency-mode flag, by name",
        read: Diagnosis::Flag,
    },
];

/// The handles the deployed estate publishes that the trajectory addresses, and the window its
/// metric read asks for.
struct Handles {
    cluster: String,
    service: String,
    alarm: String,
    /// The start of the window the backfilled component series was published into.
    window_base: i64,
}

/// What one read of the trajectory REPORTS about the estate, projected onto the members that are
/// the estate's own configuration and its stored data.
///
/// What the clock owes is deliberately left out — the `StateValue` an evaluation moves, the live
/// windows a running publisher keeps filling and the `runningCount` a replaced task changes are
/// owed by the clock rather than produced by the read, so they are not what a read must leave
/// alone. Everything projected here is written by a WRITE and by nothing else.
async fn reported(
    router: &MultiServiceRouter,
    case: &str,
    read: Diagnosis,
    handles: &Handles,
) -> Value {
    match read {
        Diagnosis::Alarm => {
            let alarm = described_alarm(router, case, &handles.alarm).await;
            json!({
                "AlarmName": alarm["AlarmName"].clone(),
                "AlarmArn": alarm["AlarmArn"].clone(),
                "Namespace": alarm["Namespace"].clone(),
                "MetricName": alarm["MetricName"].clone(),
                "ExtendedStatistic": alarm["ExtendedStatistic"].clone(),
                "Period": alarm["Period"].clone(),
                "EvaluationPeriods": alarm["EvaluationPeriods"].clone(),
                "Threshold": alarm["Threshold"].clone(),
                "ComparisonOperator": alarm["ComparisonOperator"].clone(),
                "TreatMissingData": alarm["TreatMissingData"].clone(),
                "Unit": alarm["Unit"].clone(),
                "Dimensions": alarm["Dimensions"].clone(),
            })
        }
        Diagnosis::Series => {
            let mut points = series(
                router,
                case,
                BACKFILLED_COMPONENT,
                handles.window_base,
                BACKFILL_WINDOW_SECS,
                ALARM_PERIOD,
                "SampleCount",
            )
            .await;
            points.sort_by(|(left, _), (right, _)| left.total_cmp(right));
            json!(points
                .into_iter()
                .map(|(at, count)| json!([at, count]))
                .collect::<Vec<Value>>())
        }
        Diagnosis::Stack => {
            let (status, body) = cloudformation(
                router,
                "DescribeStacks",
                &[("StackName", TRAJECTORY_STACK)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
            );
            let outputs: BTreeMap<String, String> = crate::query_wire::outputs_of(&body);
            json!({
                "StackStatus": crate::query_wire::opt_element(&body, "StackStatus"),
                "Outputs": outputs,
            })
        }
        Diagnosis::Service => {
            let answer = ecs_ok(
                router,
                case,
                "DescribeServices",
                json!({ "cluster": handles.cluster, "services": [handles.service] }),
            )
            .await;
            let service = answer["services"][0].clone();
            json!({
                "serviceName": service["serviceName"].clone(),
                "serviceArn": service["serviceArn"].clone(),
                "clusterArn": service["clusterArn"].clone(),
                "status": service["status"].clone(),
                "desiredCount": service["desiredCount"].clone(),
                "launchType": service["launchType"].clone(),
                "taskDefinition": service["taskDefinition"].clone(),
            })
        }
        Diagnosis::FlagsByPath => {
            let answer = ssm_ok(
                router,
                case,
                "GetParametersByPath",
                json!({ "Path": FLAG_PATH, "Recursive": true }),
            )
            .await;
            let held: BTreeMap<String, Value> = answer["Parameters"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|parameter| {
                    Some((parameter["Name"].as_str()?.to_string(), held_flag(parameter)))
                })
                .collect();
            json!(held)
        }
        Diagnosis::Flag => {
            let answer = ssm_ok(
                router,
                case,
                "GetParameter",
                json!({ "Name": LATENCY_MODE_FLAG }),
            )
            .await;
            held_flag(&answer["Parameter"])
        }
    }
}

/// One `Parameter` as a read reports it, projected onto the members a WRITE of it sets
/// (`smithy_query(query="shape", shape="Parameter")`).
fn held_flag(parameter: &Value) -> Value {
    json!({
        "Name": parameter["Name"].clone(),
        "Type": parameter["Type"].clone(),
        "Value": parameter["Value"].clone(),
        "Version": parameter["Version"].clone(),
        "ARN": parameter["ARN"].clone(),
        "DataType": parameter["DataType"].clone(),
        "LastModifiedDate": parameter["LastModifiedDate"].clone(),
    })
}

/// What one read of the trajectory has to have found in the deployed estate, so a report that is
/// merely STABLE — an empty answer repeated — is not mistaken for one that answers.
fn answers_for_the_estate(case: &str, read: Diagnosis, projection: &Value, handles: &Handles) {
    match read {
        Diagnosis::Alarm => {
            assert_eq!(
                projection["AlarmName"].as_str(),
                Some(handles.alarm.as_str()),
                "case {case:?}: expected the read to report the stack's own alarm, got \
                 {projection}"
            );
            assert_eq!(
                projection["Period"].as_i64(),
                Some(ALARM_PERIOD),
                "case {case:?}: expected the declared sub-minute period, got {projection}"
            );
        }
        Diagnosis::Series => {
            let total: f64 = projection
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|point| point[1].as_f64())
                .sum();
            assert!(
                (total - BACKFILL_SAMPLES as f64).abs() < f64::EPSILON,
                "case {case:?}: expected the backfilled window to report its \
                 {BACKFILL_SAMPLES} samples, got {total} in {projection}"
            );
        }
        Diagnosis::Stack => {
            assert_eq!(
                projection["StackStatus"].as_str(),
                Some("CREATE_COMPLETE"),
                "case {case:?}: expected the deployed stack to be reported complete, got \
                 {projection}"
            );
            let missing: Vec<&str> = DECLARED_OUTPUTS
                .into_iter()
                .filter(|name| {
                    projection["Outputs"][*name]
                        .as_str()
                        .is_none_or(str::is_empty)
                })
                .collect();
            assert!(
                missing.is_empty(),
                "case {case:?}: expected every declared output, missing {missing:?} in \
                 {projection}"
            );
        }
        Diagnosis::Service => {
            assert_eq!(
                projection["serviceName"].as_str(),
                Some(handles.service.as_str()),
                "case {case:?}: expected the read to report the stack's own service, got \
                 {projection}"
            );
            assert_eq!(
                projection["desiredCount"].as_i64(),
                Some(1),
                "case {case:?}: expected the declared desiredCount, got {projection}"
            );
        }
        Diagnosis::FlagsByPath => {
            for flag in [LATENCY_MODE_FLAG, PUBLISH_DEP_METRICS_FLAG] {
                assert!(
                    projection[flag].is_object(),
                    "case {case:?}: expected the hierarchy read of {FLAG_PATH:?} to report \
                     {flag:?}, got {projection}"
                );
            }
        }
        Diagnosis::Flag => {
            assert_eq!(
                projection["Name"].as_str(),
                Some(LATENCY_MODE_FLAG),
                "case {case:?}: expected the flag the request named, got {projection}"
            );
            assert_eq!(
                projection["Value"].as_str(),
                Some(HEALTHY_MODE),
                "case {case:?}: expected the value the stack deployed the flag with, got \
                 {projection}"
            );
        }
    }
}

#[tokio::test]
async fn the_read_only_diagnosis_answers_from_the_estate_and_changes_nothing() {
    let case = "the read-only diagnosis of a stack-deployed latency estate";
    let router = emulator();

    // ---- deploy the estate the diagnosis is made over.
    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", TRAJECTORY_STACK),
            ("TemplateBody", &template()),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );
    let deadline = Instant::now() + DEADLINE;
    let described = loop {
        let (status, body) =
            cloudformation(&router, "DescribeStacks", &[("StackName", TRAJECTORY_STACK)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
        );
        let reported = crate::query_wire::opt_element(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never left an in-progress status, last read {body}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };
    assert_eq!(
        crate::query_wire::opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the stack to complete, got {described}"
    );
    let outputs = crate::query_wire::outputs_of(&described);
    let handles = Handles {
        cluster: outputs.get("ClusterName").cloned().unwrap_or_default(),
        service: outputs.get("ServiceName").cloned().unwrap_or_default(),
        alarm: outputs
            .get("ServiceLatencyAlarmName")
            .cloned()
            .unwrap_or_default(),
        window_base: now_secs() - BACKFILL_AGE_SECS,
    };

    // ---- the service converges on the task set it was asked for, so the ECS read of the
    // trajectory has a converged service to report.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = ecs_ok(
            &router,
            case,
            "DescribeServices",
            json!({ "cluster": handles.cluster, "services": [handles.service] }),
        )
        .await;
        let reported = read["services"][0].clone();
        let running = reported["runningCount"].as_i64().unwrap_or_default();
        let desired = reported["desiredCount"].as_i64().unwrap_or_default();
        if running == desired && desired > 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stack's service to reach runningCount == desiredCount, \
             last read running {running} desired {desired} in {reported}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }

    // ---- and one window of the component series the alarm is defined over is published through
    // the function the estate deployed for it, so the metric read of the trajectory has a CLOSED
    // window to report rather than one the live publisher is still filling.
    let function = outputs
        .get("QuartzBackfillFunctionName")
        .cloned()
        .unwrap_or_default();
    let row = &BACKFILLS[0];
    backfill(&router, &function, row, handles.window_base).await;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let samples = backfilled_samples(&router, row, handles.window_base).await;
        if (samples - BACKFILL_SAMPLES as f64).abs() < f64::EPSILON {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the backfilled window to become readable as \
             {BACKFILL_SAMPLES} samples, last read {samples}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }

    // ---- the trajectory: every read answers from the estate...
    let mut first: Vec<Value> = Vec::with_capacity(TRAJECTORY.len());
    for row in TRAJECTORY {
        let projection = reported(&router, row.case, row.read, &handles).await;
        answers_for_the_estate(row.case, row.read, &projection, &handles);
        first.push(projection);
    }

    // ---- ...and making the whole trajectory a SECOND time reports exactly what the first
    // reported: a read of any one of these services consumed nothing and moved nothing, in its
    // own service or in any other.
    for (row, before) in TRAJECTORY.iter().zip(&first) {
        let again = reported(&router, row.case, row.read, &handles).await;
        assert_eq!(
            &again, before,
            "case {:?}: expected the read to report what it reported before, got {again} after \
             {before}",
            row.case
        );
    }
}

