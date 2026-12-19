// SPDX-License-Identifier: CC0-1.0

//! Which credential the agent on an Amazon EC2 instance registers its managed node with: the
//! role of the instance profile the machine carries, and — for a machine carrying none — the
//! role the Region's DEFAULT HOST MANAGEMENT CONFIGURATION names.
//!
//! RULE under test: whether Systems Manager reports an instance as a managed node is
//! re-decided on every read from the credential its agent holds AT THAT MOMENT and from what
//! IAM says that credential's role may do — the instance profile's role where the machine
//! carries a profile, and otherwise the role the Region's default host management
//! configuration names — so a host carrying no instance profile is reported exactly while
//! that configuration names a role allowed the registration call, reporting THAT role, and a
//! host carrying a profile is decided by its own profile's role alone, whatever the
//! configuration names.
//!
//! The rows differ along what the rule generalises over: WHERE the agent's credential comes
//! from (an instance profile, the Region's configuration, nothing at all), WHAT that
//! credential's role is allowed (the AWS-managed policy a client attaches for this, nothing
//! at all) and WHEN the configuration reaches the Region relative to the launch (before it,
//! after it, taken away again, replaced by a role allowed nothing).
//!
//! Every call goes through the wire a client uses — `awsJson1_1` for Systems Manager, an
//! `ec2Query` form POST for Amazon EC2 and an `awsQuery` form POST for IAM — so each
//! component's state is written and read through the service that owns it, and the
//! configuration itself is written with `RegisterDefaultHostManagementConfiguration` and read
//! back with `GetServiceSetting`.
//!
//! Nothing here waits a fixed time: a host that must be reported is looked for again until it
//! is or the deadline passes, and a host that must NOT be reported is asserted only after a
//! host launched before it has been observed registering, which is what makes its absence an
//! answer rather than a race.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_managed_node_registration::{
    create_profile, emulator, iam_ok, image_id, launch, node, node_when_registered, trust_policy,
    Grant, Profile, AL2023_PARAMETER, EC2_PRINCIPAL, SSM_CORE_POLICY,
};
use crate::parameter_store::{call_in_region, REGION};

/// The service principal a role Systems Manager acts as has to admit, which is the trust a
/// default host management configuration's role carries
/// (`CreateActivationRequest$IamRole`: "AssumeRole permissions for the Amazon Web Services
/// Systems Manager service principal ssm.amazonaws.com").
const SSM_PRINCIPAL: &str = "ssm.amazonaws.com";

/// The role a client registers for its Region's instances, carrying the AWS-managed policy
/// that grants the registration call.
const DEFAULT_HOST_ROLE: &str = "dhmc-managed-hosts";

/// A second such role, allowed nothing at all, which the configuration is moved to.
const DEFAULT_HOST_ROLE_WITHOUT_GRANT: &str = "dhmc-silent-hosts";

/// The instance profile whose role carries the registration grant.
const GRANTED_PROFILE: &str = "dhmc-profile-granted";

/// The instance profile whose role carries no policy at all — the under-privileged host of a
/// client's inventory scan.
const STARVED_PROFILE: &str = "dhmc-profile-starved";

/// The `SettingId` a default host management configuration lives under, as
/// `GetServiceSetting` names it.
const ROLE_SETTING_ID: &str = "/ssm/managed-instance/default-ec2-instance-management-role";

/// The value that setting holds while the account has named no role, which is what
/// `GetServiceSetting` reports for an unconfigured name.
const UNSET_VALUE: &str = "$None";

/// The permission model under which the caller provides the role
/// (`RegisterDefaultHostManagementConfigurationRequest$PermissionModel`).
const SELF_MANAGED: &str = "SELF_MANAGED";

/// The `PingStatus` of a node whose agent is reporting (`InstanceInformation$PingStatus`).
const ONLINE: &str = "Online";

/// The `ResourceType` of a node that is an Amazon EC2 instance
/// (`InstanceInformation$ResourceType`).
const RESOURCE_TYPE_EC2: &str = "EC2Instance";

/// Create one IAM role Systems Manager may act as, optionally carrying the AWS-managed policy
/// that grants the registration call — the role a client registers for its Region's instances.
async fn create_service_role(router: &MultiServiceRouter, name: &str, grant: Grant) {
    let trust = trust_policy(SSM_PRINCIPAL);
    iam_ok(
        router,
        name,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    if matches!(grant, Grant::AwsManaged) {
        iam_ok(
            router,
            name,
            "AttachRolePolicy",
            &[("RoleName", name), ("PolicyArn", SSM_CORE_POLICY)],
        )
        .await;
    }
}

/// The ARN of the role `name` names under the account this emulator serves.
fn role_arn(name: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{name}",
        ::engine::emulator_account_id()
    )
}

/// Register `role` as the Region's default host management configuration, which must be
/// served, and answer the role ARN it reports.
async fn register_configuration(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
    overwrite: bool,
) -> String {
    let (status, body) = call_in_region(
        router,
        REGION,
        "RegisterDefaultHostManagementConfiguration",
        &json!({
            "PermissionModel": SELF_MANAGED,
            "RoleArn": role_arn(role),
            "Overwrite": overwrite,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: registering {role} must be served, got {status} with {body}"
    );
    body["RoleArn"].as_str().unwrap_or_default().to_string()
}

/// Take the Region's default host management configuration away again.
async fn deregister_configuration(router: &MultiServiceRouter, case: &str) {
    let (status, body) = call_in_region(
        router,
        REGION,
        "DeregisterDefaultHostManagementConfiguration",
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: deregistering the configuration must be served, got {status} with {body}"
    );
}

/// What `GetServiceSetting` reports the configuration's setting holds now.
async fn configured_role(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = call_in_region(
        router,
        REGION,
        "GetServiceSetting",
        &json!({ "SettingId": ROLE_SETTING_ID }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetServiceSetting must be served, got {status} with {body}"
    );
    body["ServiceSetting"]["SettingValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Assert the node reported for `instance_id` is this host's, `Online`, and registered under
/// the role `iam_role` names.
fn assert_reported_as(case: &str, instance_id: &str, iam_role: &str, reported: &Value) {
    assert_eq!(
        reported["InstanceId"].as_str(),
        Some(instance_id),
        "case {case:?}: expected the row to be {instance_id}'s, got {reported}"
    );
    assert_eq!(
        reported["PingStatus"].as_str(),
        Some(ONLINE),
        "case {case:?}: expected PingStatus {ONLINE} for {instance_id}, got {reported}"
    );
    assert_eq!(
        reported["ResourceType"].as_str(),
        Some(RESOURCE_TYPE_EC2),
        "case {case:?}: expected ResourceType {RESOURCE_TYPE_EC2} for {instance_id}, got \
         {reported}"
    );
    assert_eq!(
        reported["IamRole"].as_str(),
        Some(iam_role),
        "case {case:?}: expected {instance_id} to report IamRole {iam_role:?}, got {reported}"
    );
}

/// Assert Systems Manager reports NO managed node for `instance_id`.
async fn assert_unreported(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    let reported = node(router, REGION, instance_id).await;
    assert!(
        reported.is_none(),
        "case {case:?}: expected no managed node for {instance_id}, got {reported:?}"
    );
}

/// What the rule says about one launched host while the Region's configuration names a role
/// allowed the registration call.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// It is reported as a managed node registered under this role.
    Registers(&'static str),
    /// It is reported as no managed node at all.
    DoesNotRegister,
}

/// One host launched while the configuration names [`DEFAULT_HOST_ROLE`].
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The instance profile it runs as, or `None` for a host carrying none.
    profile: Option<&'static str>,
    expected: Expected,
}

/// The rows, every host that must NOT register before the hosts that must.
const ROWS: &[Row] = &[
    Row {
        case: "a host whose instance profile's role is allowed nothing",
        profile: Some(STARVED_PROFILE),
        expected: Expected::DoesNotRegister,
    },
    Row {
        case: "a host carrying no instance profile at all",
        profile: None,
        expected: Expected::Registers(DEFAULT_HOST_ROLE),
    },
    Row {
        case: "a host whose instance profile's role is allowed the call",
        profile: Some(GRANTED_PROFILE),
        expected: Expected::Registers(GRANTED_PROFILE),
    },
];

/// RULE: the managed-node list holds exactly the hosts whose agent has a credential allowed
/// the registration call at the moment of the read — the instance profile's role where the
/// machine carries one, and otherwise the role the Region's default host management
/// configuration names.
#[tokio::test]
async fn the_node_list_follows_the_regions_default_host_management_configuration() {
    let router = emulator();

    // The two roles a client registers for its Region's instances, and the two instance
    // profiles its hosts run as.
    create_service_role(&router, DEFAULT_HOST_ROLE, Grant::AwsManaged).await;
    create_service_role(&router, DEFAULT_HOST_ROLE_WITHOUT_GRANT, Grant::None).await;
    for (profile, grant) in [
        (GRANTED_PROFILE, Grant::AwsManaged),
        (STARVED_PROFILE, Grant::None),
    ] {
        create_profile(
            &router,
            &Profile {
                name: profile,
                trusts: EC2_PRINCIPAL,
                grant,
            },
        )
        .await;
    }
    let image = image_id(&router, AL2023_PARAMETER).await;

    // While the Region names no role, a host carrying no instance profile has no credential to
    // register with, so no node is reported for it.
    let case = "a host launched before the configuration names a role";
    let held = configured_role(&router, case).await;
    assert_eq!(
        held, UNSET_VALUE,
        "case {case:?}: expected the configuration to name nothing, and it reports {held:?}"
    );
    let early = launch(&router, case, REGION, &image, None).await;
    assert_unreported(&router, case, &early).await;

    // The configuration names a role allowed the call: the decision is re-taken, so the host
    // launched before it reports as the node its agent registered — under THAT role.
    let reported_arn = register_configuration(&router, case, DEFAULT_HOST_ROLE, false).await;
    assert_eq!(
        reported_arn,
        role_arn(DEFAULT_HOST_ROLE),
        "case {case:?}: expected the register to report the role it registered, got \
         {reported_arn:?}"
    );
    let held = configured_role(&router, case).await;
    assert_eq!(
        held, DEFAULT_HOST_ROLE,
        "case {case:?}: expected the setting to hold the registered role's name, got {held:?}"
    );
    let reported = node_when_registered(&router, case, REGION, &early).await;
    assert_reported_as(case, &early, DEFAULT_HOST_ROLE, &reported);

    // The table: where the credential comes from decides each host, and a machine carrying an
    // instance profile is decided by that profile's role alone.
    let mut launched: Vec<(Row, String)> = Vec::new();
    for row in ROWS {
        let instance = launch(&router, row.case, REGION, &image, row.profile).await;
        launched.push((*row, instance));
    }
    for (row, instance) in &launched {
        if let Expected::Registers(iam_role) = row.expected {
            let reported = node_when_registered(&router, row.case, REGION, instance).await;
            assert_reported_as(row.case, instance, iam_role, &reported);
        }
    }
    for (row, instance) in &launched {
        if matches!(row.expected, Expected::DoesNotRegister) {
            assert_unreported(&router, row.case, instance).await;
        }
    }

    // The configuration is taken away: a host that already registered through it stays the
    // node it registered as — a machine does not stop being a managed node by ceasing to carry
    // a credential — while a host launched with none afterwards registers nothing.
    let case = "the configuration taken away again";
    deregister_configuration(&router, case).await;
    let held = configured_role(&router, case).await;
    assert_eq!(
        held, UNSET_VALUE,
        "case {case:?}: expected the configuration to name nothing again, got {held:?}"
    );
    let reported = node(&router, REGION, &early).await;
    let reported = reported.unwrap_or_else(|| {
        panic!("case {case:?}: expected {early} to stay the managed node it registered as, and \
                DescribeInstanceInformation reported none")
    });
    assert_reported_as(case, &early, DEFAULT_HOST_ROLE, &reported);
    let late = launch(&router, case, REGION, &image, None).await;
    assert_unreported(&router, case, &late).await;

    // And a configuration naming a role allowed NOTHING is the refusing-credential arm: the
    // agent's pings are refused, so the node it registered is withdrawn, while the host whose
    // own instance profile carries the grant is untouched by what the Region names.
    let case = "the configuration moved to a role allowed nothing";
    register_configuration(&router, case, DEFAULT_HOST_ROLE_WITHOUT_GRANT, true).await;
    assert_unreported(&router, case, &early).await;
    assert_unreported(&router, case, &late).await;
    for (row, instance) in &launched {
        if let Expected::Registers(iam_role) = row.expected {
            if row.profile.is_none() {
                assert_unreported(&router, row.case, instance).await;
                continue;
            }
            let reported = node(&router, REGION, instance).await;
            let reported = reported.unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected {instance} to stay reported while its own profile's \
                     role carries the grant, and DescribeInstanceInformation reported none",
                    row.case
                )
            });
            assert_reported_as(row.case, instance, iam_role, &reported);
        }
    }
}

/// An emulator carrying Systems Manager and Amazon EC2 but NO IAM, which is an emulator where
/// no record of what any role may do can be read at all.
fn emulator_without_iam() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what this suite is about; the router still reads the SigV4 credential
    // scope, which is where each call's Region comes from.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// RULE, on an emulator with no IAM to ask: a host carrying no instance profile is reported
/// exactly while the Region's configuration names a role, under the name that configuration
/// holds — the grant behind it is one no store can be read for, and a grant that cannot be
/// read is no evidence against the registration.
///
/// Only the hosts carrying NO instance profile are rows here: with no IAM store to resolve one
/// against, Amazon EC2 records an association whose profile has no ARN, so such an emulator
/// has no profile-bearing node to decide about in the first place.
#[tokio::test]
async fn a_node_registers_without_an_iam_store_to_ask() {
    let router = emulator_without_iam();
    let image = image_id(&router, AL2023_PARAMETER).await;

    let case = "a host carrying no instance profile on an emulator with no IAM";
    let bare = launch(&router, case, REGION, &image, None).await;
    assert_unreported(&router, case, &bare).await;
    register_configuration(&router, case, DEFAULT_HOST_ROLE, false).await;
    let reported = node_when_registered(&router, case, REGION, &bare).await;
    assert_reported_as(case, &bare, DEFAULT_HOST_ROLE, &reported);

    // A host launched into the same Region afterwards is reported the same way: the
    // configuration decides every such host, not the one that happened to be there first.
    let case = "a second such host launched while the configuration stands";
    let second = launch(&router, case, REGION, &image, None).await;
    let reported = node_when_registered(&router, case, REGION, &second).await;
    assert_reported_as(case, &second, DEFAULT_HOST_ROLE, &reported);
}
