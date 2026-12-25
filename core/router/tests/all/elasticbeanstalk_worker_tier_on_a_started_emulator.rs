// SPDX-License-Identifier: CC0-1.0

//! The WORKER tier of Elastic Beanstalk, end to end on the emulator a customer
//! STARTS: the built binary on its own TLS port, every call signed as an SDK signs
//! it.
//!
//! RULE under test, in the three parts a worker client depends on:
//!
//! * a `Worker`/`SQS/HTTP` environment launched into the caller's own VPC with the
//!   caller's instance profile and service role answers `Launching` ("Environment
//!   is in the process of initial deployment") and SETTLES in `Ready`
//!   ("Environment is available to have an action performed on it"), with the work
//!   queue and the dead-letter queue its `aws:elasticbeanstalk:sqsd` configuration
//!   calls for created in Amazon SQS and the daemon's `MaxRetries` as the
//!   `maxReceiveCount` of the redrive policy naming that dead-letter queue;
//! * the daemon of that environment takes each message off its work queue and
//!   hands it to the deployed application, deleting the message the application
//!   acknowledged — so the queue drains to no message available and none in
//!   flight, with no client action at all;
//! * the queues Elastic Beanstalk CREATED for the environment go with it: once
//!   `TerminateEnvironment` has completed, Amazon SQS holds neither.
//!
//! And the configuration that asks for more than the published maximum of an sqsd
//! option is refused before any of it: `HttpConnections` publishes a maximum of
//! 100, so `101` earns `ConfigurationValidationException` with the service's own
//! sentence and leaves no environment behind.
//!
//! Four crates have to agree for that to hold — Elastic Beanstalk serves the
//! launch and runs the daemon, Amazon SQS holds the queues the daemon reads and
//! deletes from, Amazon EC2 holds the VPC and subnet the launch places into, and
//! IAM holds the instance profile and the service role it passes — so the suite
//! lives here rather than in any one of them, and it drives the STARTED binary
//! because the daemon is work no call of a client's waits for: nothing below calls
//! Elastic Beanstalk between the message being sent and the queue draining.
//!
//! Every wait is for a CONDITION under a generous deadline, and nothing asserts on
//! elapsed time.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::query_wire::element;
use crate::started_emulator::Started;
use crate::zz_diag_eb_worker_ready::{caller_network, caller_roles, eb, EB_API_VERSION, INSTANCE_PROFILE};
use crate::zz_diag_router_checkpoint::{form_call, sqs};

/// The application and environment this suite launches, and the version the
/// environment deploys. The environment name is inside `EnvironmentName`'s
/// modelled length (4..40).
const APPLICATION: &str = "eb-worker-tier-app";
const ENVIRONMENT: &str = "eb-worker-tier-env";
const REFUSED_ENVIRONMENT: &str = "eb-worker-refused-env";
const VERSION: &str = "v1";

/// The namespace the worker daemon's options live in, as the published option
/// reference names it, and the two options this suite states.
const SQSD: &str = "aws:elasticbeanstalk:sqsd";
const MAX_RETRIES: &str = "100";

/// How long a wait below keeps looking, and how often it looks. Generous against
/// every span this path crosses (the launch the clock owes, the daemon's own poll,
/// and the run of the deployed application in an embedded interpreter).
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(250);

/// The `CreateEnvironment` members a worker launch carries: the capacity it asks
/// for, the caller's instance profile and service role, enhanced health, the
/// caller's own VPC and subnet, and the daemon options `sqsd` states.
fn worker_launch(
    environment: &str,
    solution_stack: &str,
    network: (&str, &str),
    service_role: &str,
    sqsd: &[(&str, &str)],
) -> Vec<(String, String)> {
    let (vpc, subnet) = network;
    let mut settings: Vec<(&str, &str, &str)> = vec![
        (
            "aws:elasticbeanstalk:environment",
            "EnvironmentType",
            "SingleInstance",
        ),
        (
            "aws:autoscaling:launchconfiguration",
            "InstanceType",
            "t3.micro",
        ),
        (
            "aws:autoscaling:launchconfiguration",
            "IamInstanceProfile",
            INSTANCE_PROFILE,
        ),
        (
            "aws:elasticbeanstalk:environment",
            "ServiceRole",
            service_role,
        ),
        (
            "aws:elasticbeanstalk:healthreporting:system",
            "SystemType",
            "enhanced",
        ),
        ("aws:ec2:vpc", "VPCId", vpc),
        ("aws:ec2:vpc", "Subnets", subnet),
        ("aws:ec2:vpc", "AssociatePublicIpAddress", "true"),
    ];
    settings.extend(sqsd.iter().map(|(option, value)| (SQSD, *option, *value)));
    let mut members: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("EnvironmentName".to_string(), environment.to_string()),
        ("VersionLabel".to_string(), VERSION.to_string()),
        (
            "SolutionStackName".to_string(),
            solution_stack.to_string(),
        ),
        ("Tier.Name".to_string(), "Worker".to_string()),
        ("Tier.Type".to_string(), "SQS/HTTP".to_string()),
    ];
    for (index, (namespace, option, value)) in settings.iter().enumerate() {
        let at = index + 1;
        members.push((
            format!("OptionSettings.member.{at}.Namespace"),
            (*namespace).to_string(),
        ));
        members.push((
            format!("OptionSettings.member.{at}.OptionName"),
            (*option).to_string(),
        ));
        members.push((
            format!("OptionSettings.member.{at}.Value"),
            (*value).to_string(),
        ));
    }
    members
}

/// `CreateEnvironment` with those members, answered with its status and body.
fn create_environment(started: &Started, members: &[(String, String)]) -> (u16, String) {
    let members: Vec<(&str, &str)> = members
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    form_call(
        started,
        "elasticbeanstalk",
        EB_API_VERSION,
        "CreateEnvironment",
        &members,
    )
}

/// The status `DescribeEnvironments` reports for `environment`, read the way a
/// client that knows which application holds it reads it; empty where it reports
/// no environment under that name.
fn environment_status(started: &Started, case: &str, environment: &str) -> String {
    let described = eb(
        started,
        case,
        "DescribeEnvironments",
        &[
            ("ApplicationName", APPLICATION),
            ("EnvironmentNames.member.1", environment),
            ("IncludeDeleted", "false"),
        ],
    );
    element_or_empty(&described, "Status")
}

/// The inner text of the first `<name>` element, or empty where the answer carries
/// none — which is what a read reporting NO environment answers.
fn element_or_empty(body: &str, name: &str) -> String {
    crate::query_wire::opt_element(body, name).unwrap_or_default()
}

/// Look again until `environment` reports `expected`.
fn wait_for_status(started: &Started, case: &str, environment: &str, expected: &str) {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let status = environment_status(started, case, environment);
        if status == expected {
            return;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected {environment} to report {expected:?}, it reports \
             {status:?}; the emulator's log:\n{}",
            started.log()
        );
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// The queues `environment` reports, by the ROLE each entry is named under.
///
/// Read out of the `Queues` list alone: the inventory names several other
/// resources by `Name`, and it is the queue entries' own `Name` and `URL` that
/// pair up.
fn reported_queues(started: &Started, case: &str, environment: &str) -> Vec<(String, String)> {
    let described = eb(
        started,
        case,
        "DescribeEnvironmentResources",
        &[("EnvironmentName", environment)],
    );
    let listed = described
        .split_once("<Queues>")
        .and_then(|(_, rest)| rest.split_once("</Queues>"))
        .map(|(listed, _)| listed.to_string())
        .unwrap_or_default();
    listed
        .split("<member>")
        .skip(1)
        .map(|entry| (element_or_empty(entry, "Name"), element_or_empty(entry, "URL")))
        .collect()
}

/// The URL of the queue `environment` reports in the `role` role.
fn queue_in_role(started: &Started, case: &str, environment: &str, role: &str) -> String {
    let queues = reported_queues(started, case, environment);
    queues
        .iter()
        .find(|(name, _)| name == role)
        .map(|(_, url)| url.clone())
        .unwrap_or_else(|| panic!("case {case:?}: expected a {role}, got {queues:?}"))
}

/// Whether Amazon SQS still holds `queue_url`, asked the way a client asks.
fn still_held(started: &Started, queue_url: &str) -> bool {
    let (status, _body) = crate::zz_diag_router_checkpoint::call(
        started,
        "sqs",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("x-amz-target", "AmazonSQS.GetQueueAttributes"),
        ],
        json!({"QueueUrl": queue_url, "AttributeNames": ["QueueArn"]})
            .to_string()
            .into_bytes(),
    );
    status == 200
}

/// RULE: the whole of the worker tier, on the started binary. See the module
/// documentation.
#[test]
fn a_worker_environment_settles_drains_its_queue_and_releases_it() {
    let case = "a worker tier with an autogenerated queue";
    let started = Started::start("eb-worker-tier");
    let (vpc, subnet) = caller_network(&started, case);
    let service_role = caller_roles(&started, case);

    // The platform the environment runs, read from the service's own catalog
    // rather than written out here.
    let stacks = eb(&started, case, "ListAvailableSolutionStacks", &[]);
    let solution_stack = stacks
        .split("<member>")
        .skip(1)
        .filter_map(|rest| rest.split("</member>").next())
        .find(|name| name.contains("Python"))
        .unwrap_or_else(|| panic!("case {case:?}: the catalog offers a Python platform"))
        .to_string();

    eb(
        &started,
        case,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    );
    // A version with no source of its own, which deploys the sample application —
    // the application the environment's instances then run.
    eb(
        &started,
        case,
        "CreateApplicationVersion",
        &[("ApplicationName", APPLICATION), ("VersionLabel", VERSION)],
    );

    // An sqsd option above its published maximum is refused, and leaves no
    // environment behind.
    let refused_case = "HttpConnections above its published maximum";
    let (status, refused) = create_environment(
        &started,
        &worker_launch(
            REFUSED_ENVIRONMENT,
            &solution_stack,
            (&vpc, &subnet),
            &service_role,
            &[("HttpConnections", "101")],
        ),
    );
    assert_eq!(
        status, 400,
        "case {refused_case:?}: expected HTTP 400, got {status} with {refused}"
    );
    assert_eq!(
        element(&refused, "Code"),
        "ConfigurationValidationException",
        "case {refused_case:?}: unexpected error code in {refused}"
    );
    assert_eq!(
        crate::query_wire::unescape(&element(&refused, "Message")),
        "Configuration validation exception: Invalid option value: '101' (Namespace: \
         'aws:elasticbeanstalk:sqsd', OptionName: 'HttpConnections'): Value exceeds maximum \
         allowed value: 100",
        "case {refused_case:?}: unexpected message in {refused}"
    );
    assert_eq!(
        environment_status(&started, refused_case, REFUSED_ENVIRONMENT),
        "",
        "case {refused_case:?}: the refusal must leave no environment behind"
    );

    // The launch itself, which settles in Ready.
    let (status, launched) = create_environment(
        &started,
        &worker_launch(
            ENVIRONMENT,
            &solution_stack,
            (&vpc, &subnet),
            &service_role,
            &[("MaxRetries", MAX_RETRIES), ("HttpConnections", "100")],
        ),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateEnvironment, got {status} with {launched}"
    );
    assert_eq!(
        element(&launched, "Status"),
        "Launching",
        "case {case:?}: expected the launch to answer Launching, got {launched}"
    );
    wait_for_status(&started, case, ENVIRONMENT, "Ready");

    // The queues the tier was provisioned with, and the redrive policy the
    // daemon's own retry bound states on the work queue.
    let work_queue = queue_in_role(&started, case, ENVIRONMENT, "WorkerQueue");
    let dead_letter = queue_in_role(&started, case, ENVIRONMENT, "WorkerDeadLetterQueue");
    let attributes = sqs(
        &started,
        case,
        "GetQueueAttributes",
        &json!({"QueueUrl": work_queue, "AttributeNames": ["RedrivePolicy"]}),
    );
    let policy: serde_json::Value = attributes["Attributes"]["RedrivePolicy"]
        .as_str()
        .and_then(|policy| serde_json::from_str(policy).ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the work queue carries a redrive policy, got {attributes}")
        });
    assert_eq!(
        policy["maxReceiveCount"].to_string().trim_matches('"'),
        MAX_RETRIES,
        "case {case:?}: expected maxReceiveCount {MAX_RETRIES}, got {policy}"
    );
    let dead_letter_arn = sqs(
        &started,
        case,
        "GetQueueAttributes",
        &json!({"QueueUrl": dead_letter, "AttributeNames": ["QueueArn"]}),
    );
    assert_eq!(
        policy["deadLetterTargetArn"].as_str(),
        dead_letter_arn["Attributes"]["QueueArn"].as_str(),
        "case {case:?}: the policy must name the environment's own dead-letter queue, got \
         {policy}"
    );

    // The daemon takes the task off the work queue and hands it to the
    // application, which acknowledges it — so the queue drains, with no call of
    // this suite's to Elastic Beanstalk in between.
    sqs(
        &started,
        case,
        "SendMessage",
        &json!({"QueueUrl": work_queue, "MessageBody": "a task for the worker"}),
    );
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let counted = sqs(
            &started,
            case,
            "GetQueueAttributes",
            &json!({
                "QueueUrl": work_queue,
                "AttributeNames": [
                    "ApproximateNumberOfMessages",
                    "ApproximateNumberOfMessagesNotVisible",
                ],
            }),
        );
        let available = counted["Attributes"]["ApproximateNumberOfMessages"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let in_flight = counted["Attributes"]["ApproximateNumberOfMessagesNotVisible"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if available == "0" && in_flight == "0" {
            break;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: the daemon must drain the work queue, it counts {available:?} \
             available and {in_flight:?} in flight; the emulator's log:\n{}",
            started.log()
        );
        std::thread::sleep(LOOK_AGAIN);
    }

    // And the queues Elastic Beanstalk created go with the environment. A
    // terminated environment is no longer reported by the read above, so the
    // status it reports there is none at all.
    eb(
        &started,
        case,
        "TerminateEnvironment",
        &[("EnvironmentName", ENVIRONMENT)],
    );
    wait_for_status(&started, case, ENVIRONMENT, "");
    for queue in [&work_queue, &dead_letter] {
        let giving_up_at = Instant::now() + DEADLINE;
        loop {
            if !still_held(&started, queue) {
                break;
            }
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: Amazon SQS must stop holding {queue:?} once the environment \
                 has been terminated; the emulator's log:\n{}",
                started.log()
            );
            std::thread::sleep(LOOK_AGAIN);
        }
    }
}
