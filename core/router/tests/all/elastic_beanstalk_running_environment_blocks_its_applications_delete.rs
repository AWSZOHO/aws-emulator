// SPDX-License-Identifier: CC0-1.0

//! The plain Elastic Beanstalk application lifecycle, across the three services a
//! single-instance environment in a caller-supplied VPC spans.
//!
//! RULE: a delete is refused while the application still has a RUNNING environment.
//! `DeleteApplication` "deletes the specified application along with all associated
//! versions and configurations", and `TerminateEnvByForce` is "when set to true,
//! running environments will be terminated before deleting the application" — so a
//! delete made WITHOUT it against an application that still holds an environment is
//! refused `400` `InvalidParameterValue` with `Unable to delete application
//! <ApplicationName> because it has a version that is deployed to a running
//! environment.`, destroying nothing: the application is still described and its
//! environment still reports the status it had. The same call with
//! `TerminateEnvByForce` set is served, and the application then stops being
//! returned by `DescribeApplications`. The guard needs a running environment to be
//! reachable at all, so the launch that produces one is part of the same rule:
//! `CreateEnvironment` answers `Launching` ("Environment is in the process of
//! initial deployment") and the environment then settles in `Ready` ("available to
//! have an action performed on it, such as update or terminate") — whatever its
//! configuration names of ANOTHER service's resources, which that service owns and
//! resolves.
//!
//! Three crates have to agree for that to hold, which is why this suite lives here
//! rather than in the Elastic Beanstalk crate: the environment's configuration names
//! an IAM instance profile and an IAM service role, created through IAM's own
//! `CreateRole`/`CreateInstanceProfile`, and the VPC and subnet it launches into,
//! created through Amazon EC2's own `CreateVpc`/`CreateSubnet` — so what Elastic
//! Beanstalk resolves is each owning service's own record rather than a value this
//! suite wrote.
//!
//! The rows span what the rule generalises over: how a delete states the force flag
//! (absent, `false`, `true`), and whether the application holds an environment at
//! all — an environment-less application is deleted straight away, which is the
//! control the refusal is measured against.
//!
//! Every wait here is a poll for the CONDITION under a generous deadline, never a
//! fixed sleep, and nothing asserts on elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::json;
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;
use smithy_server_runtime::MultiServiceRouter;

// The form encoder and the XML element readers this crate writes ONCE
// (`tests/all/query_wire.rs`): "Nothing new should write another one — call this
// module."
use crate::query_wire::{element, elements, form_encode, opt_element};

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// Elastic Beanstalk's API version, as its model declares it (`version: 2010-12-01`).
const EB_API_VERSION: &str = "2010-12-01";

/// The Amazon EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The IAM API version a client sends in an awsQuery body.
const IAM_API_VERSION: &str = "2010-05-08";

/// The service principal an instance's role admits.
const EC2_PRINCIPAL: &str = "ec2.amazonaws.com";

/// The service principal the environment's service role admits.
const BEANSTALK_PRINCIPAL: &str = "elasticbeanstalk.amazonaws.com";

/// The instance profile the environment's instances are given.
const INSTANCE_PROFILE: &str = "sim2real-eb-ec2-role";

/// The role that profile carries.
const INSTANCE_ROLE: &str = "sim2real-eb-ec2-role";

/// The role Elastic Beanstalk itself acts under for the environment.
const SERVICE_ROLE: &str = "sim2real-eb-service-role";

/// The application that holds a running environment, which the guard protects.
const LIVE_APPLICATION: &str = "sim2real-eb-live-app";

/// The application that holds no environment at all — the control.
const LONELY_APPLICATION: &str = "sim2real-eb-lonely-app";

/// The environment the live application holds.
const ENVIRONMENT: &str = "sim2real-eb-live-env";

/// The address range the caller's VPC is created with, and the subnet inside it the
/// environment launches into.
const VPC_CIDR: &str = "10.70.0.0/16";
const SUBNET_CIDR: &str = "10.70.1.0/24";

/// How long a poll below waits for a condition: generous, so a loaded host is not
/// what decides the outcome. The spans themselves are the service's own and far
/// shorter.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The emulator with the three services this suite exercises, mounted on ONE engine
/// exactly as `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(eb::EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in
/// [`REGION`], which is what routes the request and what each handler reads its
/// Region from. The signature is never checked: this router runs with request
/// authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// Call one query operation of `service`, returning its status and body.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One Elastic Beanstalk call, answered with its status and body.
async fn beanstalk(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(
        router,
        "elasticbeanstalk",
        EB_API_VERSION,
        action,
        members,
    )
    .await
}

/// One Elastic Beanstalk call that must be served, as its XML body.
async fn beanstalk_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = beanstalk(router, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Elastic Beanstalk {action} must be served, got {status}: {body}"
    );
    body
}

/// One Amazon EC2 call that must be served, as its XML body.
async fn ec2_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, "ec2", EC2_API_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 {action} must be served, got {status}: {body}"
    );
    body
}

/// One IAM call that must be served, as its XML body.
async fn iam_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, "iam", IAM_API_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: IAM {action} must be served, got {status}: {body}"
    );
    body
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

/// The caller's own network, created through Amazon EC2: the VPC and the public
/// subnet inside it the environment launches into.
async fn caller_network(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let vpc = element(
        &ec2_ok(router, case, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    );
    let subnet = element(
        &ec2_ok(
            router,
            case,
            "CreateSubnet",
            &[("VpcId", &vpc), ("CidrBlock", SUBNET_CIDR)],
        )
        .await,
        "subnetId",
    );
    (vpc, subnet)
}

/// The caller's own IAM records: the instance profile the environment's instances
/// are given, and the service role Elastic Beanstalk acts under — built the way a
/// client builds them, through IAM's own calls.
async fn caller_roles(router: &MultiServiceRouter, case: &str) -> String {
    let instance_trust = trust_policy(EC2_PRINCIPAL);
    iam_ok(
        router,
        case,
        "CreateRole",
        &[
            ("RoleName", INSTANCE_ROLE),
            ("AssumeRolePolicyDocument", &instance_trust),
        ],
    )
    .await;
    iam_ok(
        router,
        case,
        "CreateInstanceProfile",
        &[("InstanceProfileName", INSTANCE_PROFILE)],
    )
    .await;
    iam_ok(
        router,
        case,
        "AddRoleToInstanceProfile",
        &[
            ("InstanceProfileName", INSTANCE_PROFILE),
            ("RoleName", INSTANCE_ROLE),
        ],
    )
    .await;
    let service_trust = trust_policy(BEANSTALK_PRINCIPAL);
    let created = iam_ok(
        router,
        case,
        "CreateRole",
        &[
            ("RoleName", SERVICE_ROLE),
            ("AssumeRolePolicyDocument", &service_trust),
        ],
    )
    .await;
    element(&created, "Arn")
}

/// The applications `DescribeApplications` reports.
async fn described_applications(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let body = beanstalk_ok(router, case, "DescribeApplications", &[]).await;
    elements(&body, "ApplicationName")
}

/// The status `DescribeEnvironments` reports for [`ENVIRONMENT`], or `None` when it
/// reports no environment under that name.
async fn environment_status(router: &MultiServiceRouter, case: &str) -> Option<String> {
    let body = beanstalk_ok(
        router,
        case,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", ENVIRONMENT)],
    )
    .await;
    opt_element(&body, "Status")
}

/// Look again until `ENVIRONMENT` reports `expected`, under [`DEADLINE`] — the
/// CONDITION a launch settles into, never a fixed wait for the clock.
async fn wait_for_environment(router: &MultiServiceRouter, case: &str, expected: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let status = environment_status(router, case).await;
        if status.as_deref() == Some(expected) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the environment to reach {expected:?}, it reports {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until `application` is no longer described, under [`DEADLINE`].
async fn wait_until_deleted(router: &MultiServiceRouter, case: &str, application: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let held = described_applications(router, case).await;
        if !held.iter().any(|name| name == application) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the deleted application {application:?} is still described as {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The message `DeleteApplication` refuses a delete that would take a running
/// environment with it with — the application the request named being its only
/// variable part. Written out HERE rather than imported from the service, so a
/// change to the handler's wording fails this suite instead of moving with it.
fn unable_to_delete(application: &str) -> String {
    format!(
        "Unable to delete application {application} because it has a version that is deployed to \
         a running environment."
    )
}

/// The option settings the environment is launched with: a single instance of a
/// named type, given the caller's instance profile, running under the caller's
/// service role, reporting enhanced health, and launched into the caller's own VPC
/// and subnet with a public address.
fn option_settings<'a>(
    vpc: &'a str,
    subnet: &'a str,
    service_role: &'a str,
) -> Vec<(&'static str, &'static str, &'a str)> {
    vec![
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
    ]
}

/// The `CreateEnvironment` members for those settings, in the form the awsQuery wire
/// carries a list of structures in.
fn create_environment_members<'a>(
    solution_stack: &'a str,
    settings: &'a [(&'static str, &'static str, &'a str)],
) -> Vec<(String, String)> {
    let mut members: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), LIVE_APPLICATION.to_string()),
        ("EnvironmentName".to_string(), ENVIRONMENT.to_string()),
        ("SolutionStackName".to_string(), solution_stack.to_string()),
    ];
    for (index, (namespace, option_name, value)) in settings.iter().enumerate() {
        let at = index + 1;
        members.push((
            format!("OptionSettings.member.{at}.Namespace"),
            (*namespace).to_string(),
        ));
        members.push((
            format!("OptionSettings.member.{at}.OptionName"),
            (*option_name).to_string(),
        ));
        members.push((
            format!("OptionSettings.member.{at}.Value"),
            (*value).to_string(),
        ));
    }
    members
}

/// RULE: the launch settles in `Ready`, the delete is refused while it is running
/// and destroys nothing, and the forced delete takes both away.
#[tokio::test]
async fn a_running_environment_blocks_its_applications_delete_until_it_is_forced() {
    let case = "the plain application lifecycle";
    let router = build_router();
    let (vpc, subnet) = caller_network(&router, case).await;
    let service_role = caller_roles(&router, case).await;

    // The CONTROL: an application holding no environment is deleted straight away
    // and stops being described.
    beanstalk_ok(
        &router,
        case,
        "CreateApplication",
        &[("ApplicationName", LONELY_APPLICATION)],
    )
    .await;
    beanstalk_ok(
        &router,
        case,
        "DeleteApplication",
        &[("ApplicationName", LONELY_APPLICATION)],
    )
    .await;
    wait_until_deleted(&router, "an application holding no environment", LONELY_APPLICATION).await;

    // The application the guard protects, and the environment it holds.
    beanstalk_ok(
        &router,
        case,
        "CreateApplication",
        &[("ApplicationName", LIVE_APPLICATION)],
    )
    .await;
    let solution_stack = eb::state::SOLUTION_STACKS
        .first()
        .expect("the service publishes at least one solution stack")
        .name();
    let settings = option_settings(&vpc, &subnet, &service_role);
    let members = create_environment_members(&solution_stack, &settings);
    let members: Vec<(&str, &str)> = members
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let launched = beanstalk_ok(&router, case, "CreateEnvironment", &members).await;
    assert_eq!(
        opt_element(&launched, "Status").as_deref(),
        Some(eb::state::STATUS_LAUNCHING),
        "case {case:?}: expected the launch to answer {:?}, got {launched}",
        eb::state::STATUS_LAUNCHING
    );
    wait_for_environment(&router, case, eb::state::STATUS_READY).await;

    // Every statement of the force flag that is not `true` leaves the guard in
    // place, and the refusal destroys nothing.
    for spelling in [None, Some("false")] {
        let row = format!("TerminateEnvByForce={spelling:?}");
        let mut members = vec![("ApplicationName", LIVE_APPLICATION)];
        if let Some(spelling) = spelling {
            members.push(("TerminateEnvByForce", spelling));
        }
        let (status, body) = beanstalk(&router, "DeleteApplication", &members).await;
        assert_eq!(
            status, 400,
            "case {row:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            opt_element(&body, "Code").as_deref(),
            Some("InvalidParameterValue"),
            "case {row:?}: expected InvalidParameterValue, got {body}"
        );
        let expected = unable_to_delete(LIVE_APPLICATION);
        assert_eq!(
            opt_element(&body, "Message").as_deref(),
            Some(expected.as_str()),
            "case {row:?}: expected {expected:?}, got {body}"
        );
        // Nothing was destroyed: the application is still described and its
        // environment still reports the status it had.
        let held = described_applications(&router, &row).await;
        assert!(
            held.iter().any(|name| name == LIVE_APPLICATION),
            "case {row:?}: the refused delete must leave the application described, got {held:?}"
        );
        assert_eq!(
            environment_status(&router, &row).await.as_deref(),
            Some(eb::state::STATUS_READY),
            "case {row:?}: the refused delete must leave the environment as it was"
        );
    }

    // And the identical call with the flag set is served: the environment is taken
    // down with the application, which stops being described.
    beanstalk_ok(
        &router,
        "TerminateEnvByForce=true",
        "DeleteApplication",
        &[
            ("ApplicationName", LIVE_APPLICATION),
            ("TerminateEnvByForce", "true"),
        ],
    )
    .await;
    wait_until_deleted(&router, "TerminateEnvByForce=true", LIVE_APPLICATION).await;
}
