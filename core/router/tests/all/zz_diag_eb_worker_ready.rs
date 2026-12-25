// SPDX-License-Identifier: CC0-1.0

//! The CALL SHAPES and the FIXTURE the Elastic Beanstalk worker-tier scenario is
//! driven by against the emulator a customer STARTS — the built binary on its own
//! TLS port, with every call signed as an SDK signs it.
//!
//! They live here once, for the reason `started_emulator.rs` holds the start
//! itself: a copy per suite is the same code compiled into this crate's one test
//! binary as many times as there are suites, which is what the binary's size
//! budget is spent on. The suite that drives the worker tier through them is
//! [`crate::elasticbeanstalk_worker_tier_on_a_started_emulator`].
//!
//! Each call carries the `Host` of an AWS endpoint of the Region the scenario runs
//! in, which is the position a client configured for that Region is in.

use serde_json::json;

use crate::query_wire::element;
use crate::started_emulator::Started;
use crate::zz_diag_router_checkpoint::form_call;

/// The API versions the three awsQuery surfaces the fixture calls carry: Elastic
/// Beanstalk's own (`version: 2010-12-01`), Amazon EC2's and IAM's.
pub(crate) const EB_API_VERSION: &str = "2010-12-01";
const EC2_API_VERSION: &str = "2016-11-15";
const IAM_API_VERSION: &str = "2010-05-08";

/// The caller's own IAM records, by the names the fixture creates them under: the
/// instance profile carries a role of ANOTHER name, as an account's own profile
/// does.
const INSTANCE_ROLE: &str = "eb-worker-instance-role";
pub(crate) const INSTANCE_PROFILE: &str = "eb-worker-instance-profile";
const SERVICE_ROLE: &str = "eb-worker-service-role";

/// One call of `signing_name` that must be served, answered as its body text.
pub(crate) fn served(
    started: &Started,
    case: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = form_call(started, signing_name, version, action, params);
    assert_eq!(
        status, 200,
        "case {case:?}: {signing_name} {action} must be served, got {status} with {body}"
    );
    body
}

/// One Elastic Beanstalk action that must be served.
pub(crate) fn eb(started: &Started, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    served(
        started,
        case,
        "elasticbeanstalk",
        EB_API_VERSION,
        action,
        params,
    )
}

/// A trust policy naming `principal` as the service that may assume the role.
fn trust(principal: &str) -> String {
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

/// The caller's own network, built through Amazon EC2's own calls: a VPC and a
/// subnet whose instances take a public address. Answers the two ids EC2 minted.
pub(crate) fn caller_network(started: &Started, case: &str) -> (String, String) {
    let created = served(
        started,
        case,
        "ec2",
        EC2_API_VERSION,
        "CreateVpc",
        &[("CidrBlock", "10.9.0.0/16")],
    );
    let vpc = element(&created, "vpcId");
    let created = served(
        started,
        case,
        "ec2",
        EC2_API_VERSION,
        "CreateSubnet",
        &[("VpcId", &vpc), ("CidrBlock", "10.9.1.0/24")],
    );
    let subnet = element(&created, "subnetId");
    served(
        started,
        case,
        "ec2",
        EC2_API_VERSION,
        "ModifySubnetAttribute",
        &[("SubnetId", &subnet), ("MapPublicIpOnLaunch.Value", "true")],
    );
    (vpc, subnet)
}

/// The caller's own IAM records, built through IAM's own calls: the instance
/// profile a launch gives the environment's instances, the role it carries, and
/// the service role the environment runs under. Answers that service role's ARN,
/// as IAM minted it.
pub(crate) fn caller_roles(started: &Started, case: &str) -> String {
    let instance_trust = trust("ec2.amazonaws.com");
    served(
        started,
        case,
        "iam",
        IAM_API_VERSION,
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
        IAM_API_VERSION,
        "CreateInstanceProfile",
        &[("InstanceProfileName", INSTANCE_PROFILE)],
    );
    served(
        started,
        case,
        "iam",
        IAM_API_VERSION,
        "AddRoleToInstanceProfile",
        &[
            ("InstanceProfileName", INSTANCE_PROFILE),
            ("RoleName", INSTANCE_ROLE),
        ],
    );
    let service_trust = trust("elasticbeanstalk.amazonaws.com");
    let created = served(
        started,
        case,
        "iam",
        IAM_API_VERSION,
        "CreateRole",
        &[
            ("RoleName", SERVICE_ROLE),
            ("AssumeRolePolicyDocument", &service_trust),
        ],
    );
    element(&created, "Arn")
}
