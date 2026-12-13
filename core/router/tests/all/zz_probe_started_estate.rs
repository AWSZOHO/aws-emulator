// SPDX-License-Identifier: CC0-1.0

//! The publisher a stack deploys, on the emulator a client STARTS: the built binary, on its own
//! port, with request authentication on, reached over TLS with SigV4-signed calls.
//!
//! A LIVE suite, not a probe: it asserts the two permanent rules below and is expected to keep
//! passing. (The file name is the one it was created under — the measurement of this estate's
//! legs on the started binary that led to the rules below; the tooling that wrote it can add and
//! overwrite a file but cannot rename or delete one, and moving it would leave behind exactly the
//! empty husk this directory already keeps for that reason. Fold these rows into a suite named
//! for them when a change can delete this file.)
//!
//! RULE under test: **a stack-deployed Fargate service's container RUNS, so the side effects its
//! program has are there to be read** — `Service$runningCount` is "the number of tasks in the
//! cluster that are in the `RUNNING` state", the `awslogs` driver "sends container logs to Amazon
//! CloudWatch Logs" under the stream its `awslogs-stream-prefix` names, and
//! `aws cloudwatch put-metric-data` "publishes metric data to Amazon CloudWatch", so the service
//! converges on the task it was asked for, that task's container has its stream in the group the
//! stack declared, and the series the program publishes holds the readings it published. **And the
//! reading each of them carries is the one the flag the program reads decides**, so the newest
//! datapoint of the series stands above the alarm's threshold while the Systems Manager flag says
//! the workload is degraded and under it once the flag says it is healthy again. **And a window of
//! that series published TWICE holds the samples of BOTH publishes** — "if the specified metric
//! does not exist, CloudWatch creates the metric" and each publish adds the observations it
//! carries, so the `SampleCount` a backfilled window reports after it is filled a second time is
//! the total of both fills, the backfill being run through the function the stack deployed for it.
//!
//! Why this suite drives the STARTED emulator rather than the in-process router: a container's
//! program is performed in the emulator's OWN process, by the data plane behind its control plane,
//! and a client's emulator is one process serving every estate it is asked for over its whole life
//! — a configuration in which a publisher that does not run reports a healthy task, an empty
//! series and nothing to tell the two apart. The sibling suite
//! [`crate::cloudwatch_latency_breach_diagnose_estate`] pins the same estate's reads over a router
//! assembled inside the test process, with authentication off, on a runtime the test chose; this
//! one pins that the deployed publisher really runs THERE, where a client runs it.
//!
//! Every wait polls for its CONDITION until a generous deadline passes, and nothing here asserts
//! how long anything took.
//!
//! Member and doc source: `smithy_query(query="operation", operation="DescribeServices")` for the
//! task set the service converges on, `smithy_query(query="operation",
//! operation="DescribeLogStreams")` for the stream the driver creates, and
//! `smithy_query(query="operation", operation="GetMetricStatistics")` with
//! `smithy_query(query="shape", shape="MetricDatum")` for the window the series is read over and
//! the resolution it is stored at.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started, REGION};

/// The stack the estate is deployed as.
const STACK: &str = "started-publisher-estate";

/// The family, the container and the image the publisher runs as: the official AWS CLI image,
/// which is what a workload whose program is a sequence of `aws` commands is built on.
const FAMILY: &str = "startedpublisher";
const CONTAINER: &str = "publisher";
const IMAGE: &str = "public.ecr.aws/aws-cli/aws-cli:2.36.44";

/// The prefix the container's `awslogs` configuration is declared with, so its stream is
/// `<prefix>/<container>/<task id>`.
const STREAM_PREFIX: &str = "quartz/frames";

/// The flag the workload reads the latency mode from, and the two modes it holds.
const LATENCY_MODE_FLAG: &str = "/startedpublisher/prod/quartz-latency-mode";
const HEALTHY_MODE: &str = "healthy";
const DEGRADED_MODE: &str = "degraded";

/// The namespace, metric and dimensions the workload publishes its component latency under.
const NAMESPACE: &str = "StartedPublisher/Flint";
const METRIC: &str = "Time";
const CAMERA_DIMENSION: &str = "Camera_name";
const CAMERA_ALL: &str = "ALL";
const OPERATION_DIMENSION: &str = "Operation";
const ALARMED_COMPONENT: &str = "FrameQuartzLag";

/// The reading the workload publishes for each mode, in milliseconds: the degraded one over the
/// alarm's threshold and the healthy one well under it.
const DEGRADED_LATENCY: i64 = 19_500;
const HEALTHY_LATENCY: i64 = 1_200;

/// The threshold the deployed alarm is declared with, in milliseconds, the unit every reading
/// carries, and the alarm's declared cadence.
const THRESHOLD: f64 = 15_000.0;
const UNIT: &str = "Milliseconds";
const ALARM_PERIOD: i64 = 30;
const ALARM_EVALUATION_PERIODS: i64 = 3;

/// How long the publisher waits between passes, in seconds — the cadence a per-frame workload
/// publishes at.
const PASS_INTERVAL_SECS: i64 = 1;

/// The component a backfill fills a window of, how many samples one backfill carries, how far back
/// the window it fills starts and how wide that window is — a window of the PAST, which is what a
/// backfill of a series that is already being published live fills.
const BACKFILLED_COMPONENT: &str = "ProcessFrame";
const BACKFILL_SAMPLES: i64 = 5;
const BACKFILL_AGE_SECS: i64 = 600;
const BACKFILL_WINDOW_SECS: i64 = 60;

/// The program the backfill function runs: it publishes the samples the event describes into the
/// component series the event names, stamped inside the window the event states.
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
    \x20           \"StorageResolution\": 1,\n\
    \x20       }\n\
    \x20       for offset in range(event[\"samples\"])\n\
    \x20   ]\n\
    \x20   CLOUDWATCH.put_metric_data(Namespace=event[\"namespace\"], MetricData=data)\n\
    \x20   return {\"published\": len(data)}\n";

/// The period the newest datapoint of the series is read at: the series is stored second by second
/// (`MetricDatum$StorageResolution` of 1), so this is the finest window a reading of it falls in.
const READ_PERIOD_SECS: i64 = 1;

/// The span each read of the series covers, ending at the instant of the read.
const READ_WINDOW_SECS: i64 = 180;

/// How often a wait looks again, and how long it keeps looking. The deadline is generous on
/// purpose: it is here only so a state that never arrives fails the test instead of hanging it.
const LOOK_INTERVAL: Duration = Duration::from_millis(200);
const LOOK_BUDGET: Duration = Duration::from_secs(120);

/// One Amazon ECS call that must answer 200.
fn ecs(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        emulator,
        case,
        "ecs",
        &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        "application/x-amz-json-1.1",
        body,
    )
}

/// One CloudWatch Logs call that must answer 200.
fn logs(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        emulator,
        case,
        "logs",
        &format!("Logs_20140328.{operation}"),
        "application/x-amz-json-1.1",
        body,
    )
}

/// One Systems Manager call that must answer 200.
fn ssm(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        emulator,
        case,
        "ssm",
        &format!("AmazonSSM.{operation}"),
        "application/x-amz-json-1.1",
        body,
    )
}

/// One CloudWatch call that must answer 200, over that service's `x-amz-json-1.0` wire.
fn cloudwatch(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        emulator,
        case,
        "monitoring",
        &format!("GraniteServiceVersion20100801.{operation}"),
        "application/x-amz-json-1.0",
        body,
    )
}

/// One RPC call to the service `signing_name` claims, which must answer 200, with the emulator's
/// own log quoted when it does not.
fn rpc(
    emulator: &Started,
    case: &str,
    signing_name: &str,
    target: &str,
    content_type: &str,
    body: &Value,
) -> Value {
    let (status, text) = emulator.rpc(signing_name, target, content_type, body);
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {target}, got {status} with {text}; the log:\n{}",
        emulator.log()
    );
    parsed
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

/// The program the container runs: each pass reads the latency mode from the flag the account
/// holds, decides the reading that mode implies and publishes it under the component's own
/// `Operation` dimension, as a high-resolution series. Nothing in it ends the loop: it is a
/// service's workload.
fn program() -> String {
    format!(
        "while true; do \
           MODE=$(aws ssm get-parameter --name {LATENCY_MODE_FLAG} --query Parameter.Value \
             --output text --no-cli-pager); \
           if [ \"$MODE\" = {DEGRADED_MODE} ]; then LATENCY={DEGRADED_LATENCY}; \
           else LATENCY={HEALTHY_LATENCY}; fi; \
           echo \"MODE=$MODE LATENCY=$LATENCY\"; \
           aws cloudwatch put-metric-data --namespace {NAMESPACE} --metric-name {METRIC} \
             --dimensions {CAMERA_DIMENSION}={CAMERA_ALL} \
             {OPERATION_DIMENSION}={ALARMED_COMPONENT} \
             --value $LATENCY --unit {UNIT} --storage-resolution 1 --no-cli-pager; \
           sleep {PASS_INTERVAL_SECS}; \
         done",
    )
}

/// The template the estate is declared as: the network its task runs in with the route off the VPC
/// its image fetch needs, the log group its container delivers to, the two roles, the cluster, the
/// revision whose container runs the publisher's program, the service that keeps one task of it,
/// the flag the workload is driven by and the latency alarm declared over the series it publishes.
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
            "Vpc": { "Type": "AWS::EC2::VPC", "Properties": { "CidrBlock": "10.71.0.0/16" } },
            "Subnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": { "Ref": "Vpc" },
                    "CidrBlock": "10.71.1.0/24",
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
                        "PolicyName": "read-the-flag-and-publish",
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
            "Backfill": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Role": { "Fn::GetAtt": ["BackfillRole", "Arn"] },
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Code": { "ZipFile": BACKFILL_SOURCE },
                },
            },
            "LatencyMode": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": LATENCY_MODE_FLAG,
                    "Type": "String",
                    "Value": HEALTHY_MODE,
                },
            },
            "ServiceLatencyAlarm": {
                "Type": "AWS::CloudWatch::Alarm",
                "Properties": {
                    "AlarmName": { "Fn::Sub": "${AWS::StackName}-service-latency" },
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
        },
        "Outputs": {
            "ClusterName": { "Value": { "Ref": "Cluster" } },
            "ServiceName": { "Value": { "Fn::GetAtt": ["Service", "Name"] } },
            "TaskLogGroupName": { "Value": { "Ref": "TaskLogGroup" } },
            "LatencyModeParamName": { "Value": { "Ref": "LatencyMode" } },
            "BackfillFunctionName": { "Value": { "Ref": "Backfill" } },
            "ServiceLatencyAlarmName": { "Value": { "Ref": "ServiceLatencyAlarm" } },
        },
    })
    .to_string()
}

/// Run ONE backfill of the window that starts at `base` through the function the estate deployed
/// for it, and hold it to the samples it says it published.
fn backfill(emulator: &Started, case: &str, function: &str, base: i64) {
    let event = json!({
        "namespace": NAMESPACE,
        "metric": METRIC,
        "dimensions": [
            [CAMERA_DIMENSION, CAMERA_ALL],
            [OPERATION_DIMENSION, BACKFILLED_COMPONENT],
        ],
        "base": base,
        "samples": BACKFILL_SAMPLES,
        "value": HEALTHY_LATENCY,
        "unit": UNIT,
    });
    let (status, text) = emulator.call(
        "lambda",
        "POST",
        &format!("/2015-03-31/functions/{function}/invocations"),
        &[("content-type", "application/json")],
        serde_json::to_vec(&event).expect("the event serializes"),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected the backfill function to answer 200, got {status} with {text}; \
         the log:\n{}",
        emulator.log()
    );
    let answered: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    assert_eq!(
        answered["published"].as_i64(),
        Some(BACKFILL_SAMPLES),
        "case {case:?}: expected the backfill to publish {BACKFILL_SAMPLES} samples, got \
         {answered}"
    );
}

/// How many samples the backfilled window holds, as CloudWatch's own `SampleCount` over that
/// window reports them.
fn backfilled_samples(emulator: &Started, case: &str, base: i64) -> f64 {
    let read = cloudwatch(
        emulator,
        case,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": [
                { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
                { "Name": OPERATION_DIMENSION, "Value": BACKFILLED_COMPONENT },
            ],
            "StartTime": base,
            "EndTime": base + BACKFILL_WINDOW_SECS,
            "Period": BACKFILL_WINDOW_SECS,
            "Statistics": ["SampleCount"],
        }),
    );
    read["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|datapoint| datapoint["SampleCount"].as_f64())
        .sum()
}

/// The newest reading of the alarmed component the series holds, as CloudWatch's own read of the
/// window ending now reports it, and `None` while the series holds none.
fn newest_reading(emulator: &Started, case: &str) -> Option<(f64, f64)> {
    let at = now_secs();
    let read = cloudwatch(
        emulator,
        case,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": [
                { "Name": CAMERA_DIMENSION, "Value": CAMERA_ALL },
                { "Name": OPERATION_DIMENSION, "Value": ALARMED_COMPONENT },
            ],
            "StartTime": at - READ_WINDOW_SECS,
            "EndTime": at,
            "Period": READ_PERIOD_SECS,
            "Statistics": ["Maximum"],
        }),
    );
    read["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|datapoint| {
            Some((
                datapoint["Timestamp"].as_f64()?,
                datapoint["Maximum"].as_f64()?,
            ))
        })
        .max_by(|(left, _), (right, _)| left.total_cmp(right))
}

#[test]
fn a_stack_deployed_publisher_runs_on_the_emulator_a_client_starts() {
    let case = "the publisher estate deployed on a started emulator";
    let emulator = Started::start();
    let outputs = deployed(&emulator, case, STACK, &template());
    let cluster = output(&outputs, case, "ClusterName");
    let service = output(&outputs, case, "ServiceName");
    let log_group = output(&outputs, case, "TaskLogGroupName");
    let flag = output(&outputs, case, "LatencyModeParamName");

    // ---- the service converges on the task set it was asked for.
    let giving_up_at = Instant::now() + LOOK_BUDGET;
    let reported = loop {
        let read = ecs(
            &emulator,
            case,
            "DescribeServices",
            &json!({ "cluster": cluster, "services": [service] }),
        );
        let reported = read["services"][0].clone();
        let running = reported["runningCount"].as_i64().unwrap_or_default();
        let desired = reported["desiredCount"].as_i64().unwrap_or_default();
        if running == desired && desired > 0 {
            break reported;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the stack's service to reach runningCount == desiredCount, \
             last read {reported}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    };

    // ---- ...and the container that runs delivers its output to the stream its configuration
    // names: the declared prefix, the container's own name and the task's id.
    let listed = ecs(
        &emulator,
        case,
        "ListTasks",
        &json!({ "cluster": cluster, "serviceName": service, "desiredStatus": "RUNNING" }),
    );
    let task_arn = listed["taskArns"][0]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the converged service to hold a running task, got {listed}")
        })
        .to_string();
    let task_id = task_arn
        .rsplit_once('/')
        .map_or(task_arn.as_str(), |(_, id)| id)
        .to_string();
    let declared_stream = format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}");
    let giving_up_at = Instant::now() + LOOK_BUDGET;
    loop {
        let read = logs(
            &emulator,
            case,
            "DescribeLogStreams",
            &json!({ "logGroupName": log_group, "logStreamNamePrefix": STREAM_PREFIX }),
        );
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
            Instant::now() < giving_up_at,
            "case {case:?}: expected the container's stream to be {declared_stream:?} in \
             {log_group:?}, got {streams:?}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }

    // ---- ...and a window of that series published TWICE through the function the stack deployed
    // for it holds the samples of BOTH publishes, rather than the second replacing the first.
    let function = output(&outputs, case, "BackfillFunctionName");
    let base = (now_secs() - BACKFILL_AGE_SECS) / BACKFILL_WINDOW_SECS * BACKFILL_WINDOW_SECS;
    backfill(&emulator, case, &function, base);
    let giving_up_at = Instant::now() + LOOK_BUDGET;
    loop {
        let samples = backfilled_samples(&emulator, case, base);
        if samples >= BACKFILL_SAMPLES as f64 {
            assert!(
                (samples - BACKFILL_SAMPLES as f64).abs() < f64::EPSILON,
                "case {case:?}: expected the first backfill to be readable as {BACKFILL_SAMPLES} \
                 samples, got {samples}"
            );
            break;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the backfilled window to become readable, last read \
             {samples} samples; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
    backfill(&emulator, case, &function, base);
    let accumulated = backfilled_samples(&emulator, case, base);
    assert!(
        (accumulated - 2.0 * BACKFILL_SAMPLES as f64).abs() < f64::EPSILON,
        "case {case:?}: expected the second backfill of the same window to ACCUMULATE to {} \
         samples, got {accumulated}",
        2.0 * BACKFILL_SAMPLES as f64
    );

    // ---- ...and the reading each pass publishes is the one the flag it reads decides: the newest
    // datapoint of the series stands above the alarm's threshold while the flag says the workload
    // is degraded, and under it once it says the workload is healthy again.
    for (mode, breaching, expected) in [
        (DEGRADED_MODE, true, DEGRADED_LATENCY),
        (HEALTHY_MODE, false, HEALTHY_LATENCY),
    ] {
        ssm(
            &emulator,
            case,
            "PutParameter",
            &json!({ "Name": flag, "Value": mode, "Type": "String", "Overwrite": true }),
        );
        let giving_up_at = Instant::now() + LOOK_BUDGET;
        loop {
            let newest = newest_reading(&emulator, case);
            if let Some((_at, reading)) = newest {
                if (reading > THRESHOLD) == breaching {
                    assert!(
                        (reading - expected as f64).abs() < f64::EPSILON,
                        "case {case:?}: expected the reading published under the {mode:?} flag to \
                         be {expected}, got {reading}"
                    );
                    break;
                }
            }
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: expected the newest reading of {ALARMED_COMPONENT:?} to stand {} \
                 the threshold {THRESHOLD} under the {mode:?} flag, last read {newest:?}; the \
                 log:\n{}",
                if breaching { "above" } else { "under" },
                emulator.log()
            );
            std::thread::sleep(LOOK_INTERVAL);
        }
    }

    // ...and the service the whole leg was read from is still the one the stack deployed: reading
    // it changed nothing a later caller sees.
    let read_again = ecs(
        &emulator,
        case,
        "DescribeServices",
        &json!({ "cluster": cluster, "services": [service] }),
    );
    assert_eq!(
        read_again["services"][0]["runningCount"].as_i64(),
        reported["desiredCount"].as_i64(),
        "case {case:?}: expected the service to still hold the task set it converged on, got {}",
        read_again["services"][0]
    );
}
