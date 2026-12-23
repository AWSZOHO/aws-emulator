// SPDX-License-Identifier: CC0-1.0

//! The Elastic Beanstalk launch-and-delete lifecycle on the emulator a client STARTS.
//!
//! RULE: an environment's launch is a transition the CLOCK owes it — `CreateEnvironment`
//! "launches an environment for the specified application using the specified
//! configuration" and answers `Launching` ("Environment is in the process of initial
//! deployment"), and the environment then reads `Ready` ("Environment is available to have
//! an action performed on it") one status-transition span later, whatever tier it runs and
//! whatever resources of OTHER services its configuration names. While it is live,
//! `DeleteApplication` without `TerminateEnvByForce` is refused — "you cannot delete an
//! application that has a running environment" — with HTTP 400, `InvalidParameterValue` and
//! `Unable to delete application <ApplicationName> because it has a version that is deployed
//! to a running environment.`, destroying neither the application nor the environment; the
//! same call WITH the flag is served, as is a delete of an application that holds no
//! environment, and the name then stops being returned by `DescribeApplications`.
//!
//! ## Why this suite drives the STARTED binary
//!
//! The rule itself is pinned in process by the owning crate
//! (`services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/tests/all/
//! application_lifecycle_guard.rs`, which builds the same caller network and IAM records on
//! one shared engine). What is added HERE is the only dimension that suite cannot reach: the
//! emulator a customer runs — the built binary on its own port, every service of the
//! assembled router in the one process, request authentication on, each call SigV4-signed
//! with the credentials it publishes and sent over TLS. A client's whole sequence has to
//! SETTLE there, and settle for an emulator that has already launched environments, since
//! that is where an orchestration waiting for `Ready` before deleting either progresses or
//! hangs.
//!
//! The rows span what the rule generalises over: the TIER and environment type a launch runs
//! (a single-instance web tier, a load-balanced web tier, and a `Worker`/`SQS/HTTP` tier
//! whose queue the launch provisions itself), and how a delete states the force flag (absent,
//! `false`, `true`). The network and the identities the configuration names are created
//! through the OWNING services' own calls — Amazon EC2's `CreateVpc` / `CreateSubnet` /
//! `ModifySubnetAttribute` / `CreateInternetGateway` / `AttachInternetGateway` and IAM's
//! `CreateRole` / `CreateInstanceProfile` / `AddRoleToInstanceProfile` — so what the launch
//! resolves is each service's own record.
//!
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed sleep, and
//! nothing asserts on elapsed time.

use serde_json::json;

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
use crate::query_wire::{block_of, element, opt_element};
use crate::started_emulator::LOOK_INTERVAL;

/// The API version a client sends in each service's form body.
const EB_VERSION: &str = "2010-12-01";
const EC2_VERSION: &str = "2016-11-15";
const IAM_VERSION: &str = "2010-05-08";

/// How long a wait for a settled condition may take before the suite gives up. Generous: what
/// is asserted is that the sequence settles at all, never how fast the host runs.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(120);

/// The instance profile the environments' instances are given, and the role IAM holds inside
/// it — named differently on purpose, so the profile's own resolution is exercised.
const INSTANCE_PROFILE: &str = "eb-started-instance-profile";
const INSTANCE_ROLE: &str = "eb-started-instance-role";

/// The role Elastic Beanstalk itself acts under for the environments.
const SERVICE_ROLE: &str = "eb-started-service-role";

/// The application that holds the running environments, and the one that holds none — the
/// control the refusal is measured against.
const LIVE_APPLICATION: &str = "eb-started-live-app";
const LONELY_APPLICATION: &str = "eb-started-lonely-app";

/// The caller's own network.
const VPC_CIDR: &str = "10.73.0.0/16";
const SUBNET_CIDR: &str = "10.73.1.0/24";

/// One launch this suite drives: the environment it creates and the configuration that says
/// what shape it is.
struct Shape {
    case: &'static str,
    environment: &'static str,
    /// `Tier.Name` / `Tier.Type` for a launch that names a tier, and `None` for one that
    /// takes the web tier the service defaults to.
    tier: Option<(&'static str, &'static str)>,
    /// What `aws:elasticbeanstalk:environment` / `EnvironmentType` carries.
    environment_type: &'static str,
    /// Option settings of this shape's own, beside the ones every row carries.
    own_settings: &'static [(&'static str, &'static str, &'static str)],
}

/// A trust policy admitting `principal` and nothing else.
fn trust_policy(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole"
        }]
    })
    .to_string()
}

/// One form-wire call that must be SERVED, as the body it answered with.
fn served(
    started: &Started,
    case: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = started.form_call(signing_name, version, action, params);
    assert_eq!(
        status, 200,
        "case {case:?}: {signing_name} {action} must be served, got {status} and body {body}"
    );
    body
}

/// One Elastic Beanstalk call that must be served.
fn beanstalk(started: &Started, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    served(started, case, "elasticbeanstalk", EB_VERSION, action, params)
}

/// The caller's own network, created through Amazon EC2 the way a client builds one for a
/// public environment: a VPC, a subnet whose instances take a public address, and an internet
/// gateway attached to the VPC. Answers the ids EC2 minted.
fn caller_network(started: &Started, case: &str) -> (String, String) {
    let created = served(
        started,
        case,
        "ec2",
        EC2_VERSION,
        "CreateVpc",
        &[("CidrBlock", VPC_CIDR)],
    );
    let vpc = element(&created, "vpcId");
    let created = served(
        started,
        case,
        "ec2",
        EC2_VERSION,
        "CreateSubnet",
        &[("VpcId", &vpc), ("CidrBlock", SUBNET_CIDR)],
    );
    let subnet = element(&created, "subnetId");
    served(
        started,
        case,
        "ec2",
        EC2_VERSION,
        "ModifySubnetAttribute",
        &[("SubnetId", &subnet), ("MapPublicIpOnLaunch.Value", "true")],
    );
    let created = served(
        started,
        case,
        "ec2",
        EC2_VERSION,
        "CreateInternetGateway",
        &[],
    );
    let gateway = element(&created, "internetGatewayId");
    served(
        started,
        case,
        "ec2",
        EC2_VERSION,
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway), ("VpcId", &vpc)],
    );
    (vpc, subnet)
}

/// The caller's own IAM records, built through IAM's own calls. Answers the service role's
/// ARN, as IAM minted it.
fn caller_roles(started: &Started, case: &str) -> String {
    let instance_trust = trust_policy("ec2.amazonaws.com");
    served(
        started,
        case,
        "iam",
        IAM_VERSION,
        "CreateRole",
        &[
            ("RoleName", INSTANCE_ROLE),
            ("AssumeRolePolicyDocument", &instance_trust),
        ],
    );
    served(
        started,
        case,
        "iam",
        IAM_VERSION,
        "CreateInstanceProfile",
        &[("InstanceProfileName", INSTANCE_PROFILE)],
    );
    served(
        started,
        case,
        "iam",
        IAM_VERSION,
        "AddRoleToInstanceProfile",
        &[
            ("InstanceProfileName", INSTANCE_PROFILE),
            ("RoleName", INSTANCE_ROLE),
        ],
    );
    let service_trust = trust_policy("elasticbeanstalk.amazonaws.com");
    let created = served(
        started,
        case,
        "iam",
        IAM_VERSION,
        "CreateRole",
        &[
            ("RoleName", SERVICE_ROLE),
            ("AssumeRolePolicyDocument", &service_trust),
        ],
    );
    element(&created, "Arn")
}

/// The applications `DescribeApplications` reports for `application` — the filtered form a
/// client polling one application's existence sends.
fn described_applications(started: &Started, case: &str, application: &str) -> Vec<String> {
    let described = beanstalk(
        started,
        case,
        "DescribeApplications",
        &[("ApplicationNames.member.1", application)],
    );
    crate::query_wire::elements(&described, "ApplicationName")
}

/// The status `DescribeEnvironments` reports for `environment`, read the way a client that
/// knows which application holds it reads it: both filters, with deleted records left out.
fn environment_status(started: &Started, case: &str, environment: &str) -> Option<String> {
    let described = beanstalk(
        started,
        case,
        "DescribeEnvironments",
        &[
            ("ApplicationName", LIVE_APPLICATION),
            ("EnvironmentNames.member.1", environment),
            ("IncludeDeleted", "false"),
        ],
    );
    opt_element(&described, "Status")
}

/// Look again until `condition` holds of what `read` answers, under [`SETTLE_DEADLINE`] —
/// the CONDITION a sequence settles into, never a fixed wait for the clock.
fn wait_until<T: std::fmt::Debug>(
    case: &str,
    what: &str,
    mut read: impl FnMut() -> T,
    condition: impl Fn(&T) -> bool,
) {
    let giving_up_at = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let seen = read();
        if condition(&seen) {
            return;
        }
        assert!(
            std::time::Instant::now() < giving_up_at,
            "case {case:?}: {what} never settled; it last read {seen:?}"
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// Launch the environment `shape` describes and read it back until it reports `Ready`.
fn launch(started: &Started, shape: &Shape, stack: &str, vpc: &str, subnet: &str, role: &str) {
    let case = shape.case;
    let mut settings: Vec<(&str, &str, &str)> = vec![
        (
            "aws:elasticbeanstalk:environment",
            "EnvironmentType",
            shape.environment_type,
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
        ("aws:elasticbeanstalk:environment", "ServiceRole", role),
        (
            "aws:elasticbeanstalk:healthreporting:system",
            "SystemType",
            "enhanced",
        ),
        ("aws:ec2:vpc", "VPCId", vpc),
        ("aws:ec2:vpc", "Subnets", subnet),
        ("aws:ec2:vpc", "AssociatePublicIpAddress", "true"),
    ];
    settings.extend_from_slice(shape.own_settings);
    let mut members: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), LIVE_APPLICATION.to_string()),
        ("EnvironmentName".to_string(), shape.environment.to_string()),
        ("SolutionStackName".to_string(), stack.to_string()),
    ];
    if let Some((name, kind)) = shape.tier {
        members.push(("Tier.Name".to_string(), name.to_string()));
        members.push(("Tier.Type".to_string(), kind.to_string()));
    }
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
    let members: Vec<(&str, &str)> = members
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let launched = beanstalk(started, case, "CreateEnvironment", &members);
    assert_eq!(
        opt_element(&launched, "Status").as_deref(),
        Some("Launching"),
        "case {case:?}: the launch must answer Launching, got {launched}"
    );
    wait_until(
        case,
        "the launched environment reaching Ready",
        || environment_status(started, case, shape.environment),
        |status| status.as_deref() == Some("Ready"),
    );
}

/// RULE: every launch settles in `Ready`, the unforced delete is refused while an environment
/// is live and destroys nothing, and the forced delete takes application and environments
/// away — on the emulator a client starts.
#[test]
fn a_launch_settles_and_guards_its_applications_delete_on_a_started_emulator() {
    let case = "the Elastic Beanstalk lifecycle on a started emulator";
    let started = Started::start();
    let (vpc, subnet) = caller_network(&started, case);
    let service_role = caller_roles(&started, case);

    // The CONTROL: an application holding no environment is deleted and stops being
    // described, which rules out "a delete is refused merely because the flag is absent".
    beanstalk(
        &started,
        case,
        "CreateApplication",
        &[("ApplicationName", LONELY_APPLICATION)],
    );
    beanstalk(
        &started,
        case,
        "DeleteApplication",
        &[("ApplicationName", LONELY_APPLICATION)],
    );
    wait_until(
        "an application holding no environment",
        "the deleted application leaving DescribeApplications",
        || described_applications(&started, "an application holding no environment", LONELY_APPLICATION),
        Vec::is_empty,
    );

    // The application the guard protects, and the environments it holds — launched on a
    // platform the service itself publishes, never a name written out here.
    beanstalk(
        &started,
        case,
        "CreateApplication",
        &[("ApplicationName", LIVE_APPLICATION)],
    );
    let stacks = beanstalk(&started, case, "ListAvailableSolutionStacks", &[]);
    let stack = block_of(&stacks, "SolutionStacks")
        .and_then(|block| opt_element(block, "member"))
        .unwrap_or_else(|| panic!("case {case:?}: no published solution stack in {stacks}"));

    let shapes = [
        Shape {
            case: "a single-instance web tier",
            environment: "eb-started-single-env",
            tier: None,
            environment_type: "SingleInstance",
            own_settings: &[],
        },
        Shape {
            case: "a load-balanced web tier",
            environment: "eb-started-balanced-env",
            tier: None,
            environment_type: "LoadBalanced",
            own_settings: &[],
        },
        Shape {
            case: "a worker tier over its own queue",
            environment: "eb-started-worker-env",
            tier: Some(("Worker", "SQS/HTTP")),
            environment_type: "SingleInstance",
            own_settings: &[
                ("aws:elasticbeanstalk:sqsd", "HttpPath", "/work"),
                ("aws:elasticbeanstalk:sqsd", "MaxRetries", "100"),
            ],
        },
    ];
    for shape in &shapes {
        launch(&started, shape, &stack, &vpc, &subnet, &service_role);
    }

    // Every statement of the force flag that is not `true` leaves the guard in place, and the
    // refusal destroys nothing.
    for spelling in [None, Some("false")] {
        let row = format!("TerminateEnvByForce={spelling:?}");
        let mut members = vec![("ApplicationName", LIVE_APPLICATION)];
        if let Some(spelling) = spelling {
            members.push(("TerminateEnvByForce", spelling));
        }
        let (status, body) =
            started.form_call("elasticbeanstalk", EB_VERSION, "DeleteApplication", &members);
        assert_eq!(
            status, 400,
            "case {row:?}: expected HTTP 400, got {status} and body {body}"
        );
        assert_eq!(
            element(&body, "Code"),
            "InvalidParameterValue",
            "case {row:?}: unexpected error code in {body}"
        );
        assert_eq!(
            element(&body, "Message"),
            format!(
                "Unable to delete application {LIVE_APPLICATION} because it has a version that \
                 is deployed to a running environment."
            ),
            "case {row:?}: unexpected refusal message in {body}"
        );
        let held = described_applications(&started, &row, LIVE_APPLICATION);
        assert_eq!(
            held,
            vec![LIVE_APPLICATION.to_string()],
            "case {row:?}: the refused delete must leave exactly that application described, \
             got {held:?}"
        );
        for shape in &shapes {
            assert_eq!(
                environment_status(&started, &row, shape.environment).as_deref(),
                Some("Ready"),
                "case {row:?}: the refused delete must leave {} as it was",
                shape.environment
            );
        }
    }

    // And the identical call with the flag set is served: the environments are taken down
    // with the application, which stops being described.
    let forced = "TerminateEnvByForce=true";
    beanstalk(
        &started,
        forced,
        "DeleteApplication",
        &[
            ("ApplicationName", LIVE_APPLICATION),
            ("TerminateEnvByForce", "true"),
        ],
    );
    wait_until(
        forced,
        "the forced delete leaving no application described",
        || described_applications(&started, forced, LIVE_APPLICATION),
        Vec::is_empty,
    );
    for shape in &shapes {
        wait_until(
            shape.case,
            "the environment reaching Terminated",
            || environment_status(&started, shape.case, shape.environment),
            Option::is_none,
        );
    }
}
