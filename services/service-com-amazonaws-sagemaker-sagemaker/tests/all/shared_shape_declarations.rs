// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the rule a shape reached by MORE THAN ONE operation follows:
//! it is ONE declaration for the whole service, so the module of `ops::types` it is
//! declared in is not part of the API.
//!
//! Two consequences are under test, each over a TABLE of inputs rather than one call:
//!
//! 1. the same configuration document, sent through EVERY operation that carries the shape,
//!    is stored and served alike — `UserSettings` is "specified when the `CreateUserProfile`
//!    API is called, and as `DefaultUserSettings` when the `CreateDomain` API is called"
//!    (`smithy_query(query="shape",shape="UserSettings")`), so both reads must report the
//!    members the writes declared, member for member;
//! 2. an enumerated member of such a shape admits the value set its enumeration declares
//!    wherever that member sits — at the top of a request, inside a nested structure, or in
//!    a list carried by a list element — and a value outside it is refused with HTTP 400
//!    `ValidationException` listing the whole set.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `tests/all/inference_deployment_lifecycle.rs` owns, so what they exercise is
//! what a real SDK client gets.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
use crate::studio_user_profiles::{wait_for_domain_in_service, EXECUTION_ROLE};

/// The Region every case below signs for.
const REGION: &str = "us-east-1";

/// The clause a refusal states a value set with, which every enumerated member of this
/// service is refused against.
const VALUE_SET_CLAUSE: &str = "Member must satisfy enum value set: [";

/// A `UserSettings` document that reaches members of several of the structures the shape
/// nests, so a read reporting it has carried every one of them.
///
/// The values sit inside what the model declares for them: `AppInstanceType`'s `system` and
/// `ml.t3.medium` (smithy_query shape=AppInstanceType), `StudioWebPortal`'s `ENABLED`,
/// `LifecycleManagement`'s `ENABLED`, `AutoMountHomeEFS`'s `Enabled`, an idle timeout on
/// `IdleTimeoutInMinutes`' published floor (`@range 60..525600`) and space volumes on both
/// published bounds of `SpaceEbsVolumeSizeInGb` (`@range 5..16384`).
fn user_settings() -> Value {
    json!({
        "ExecutionRole": EXECUTION_ROLE,
        "StudioWebPortal": "ENABLED",
        "DefaultLandingUri": "studio::",
        "AutoMountHomeEFS": "Enabled",
        "JupyterServerAppSettings": {
            "DefaultResourceSpec": { "InstanceType": "system" },
        },
        "JupyterLabAppSettings": {
            "DefaultResourceSpec": { "InstanceType": "ml.t3.medium" },
            "AppLifecycleManagement": {
                "IdleSettings": {
                    "LifecycleManagement": "ENABLED",
                    "IdleTimeoutInMinutes": 60,
                    "MinIdleTimeoutInMinutes": 60,
                    "MaxIdleTimeoutInMinutes": 525_600,
                },
            },
        },
        "SpaceStorageSettings": {
            "DefaultEbsStorageSettings": {
                "DefaultEbsVolumeSizeInGb": 5,
                "MaximumEbsVolumeSizeInGb": 16_384,
            },
        },
    })
}

/// A `CreateDomain` request carrying `settings` as the domain's default user settings, plus
/// the members a SageMaker AI domain must name, with `extra`'s members laid over it.
fn domain_request(name: &str, settings: Value, extra: Value) -> Value {
    let mut body = json!({
        "DomainName": name,
        "AuthMode": "IAM",
        "DefaultUserSettings": settings,
        "VpcId": "vpc-0a1b2c3d",
        "SubnetIds": ["subnet-0a1b2c3d"],
    });
    for (member, value) in extra.as_object().expect("a JSON object of extra members") {
        body[member.as_str()] = value.clone();
    }
    body
}

/// A `CreateCluster` request with one instance group — `InstanceCount`,
/// `InstanceGroupName` and `ExecutionRole` are the group's required members (smithy_query
/// shape=ClusterInstanceGroupSpecification) — with `group_extra` laid over the group and
/// `extra` over the request.
fn cluster_request(name: &str, group_extra: Value, extra: Value) -> Value {
    let mut group = json!({
        "InstanceGroupName": "workers",
        "InstanceCount": 1,
        "InstanceType": "ml.m5.large",
        "ExecutionRole": format!("arn:aws:iam::{ACCOUNT}:role/HyperPodClusterRole"),
    });
    for (member, value) in group_extra.as_object().expect("a JSON object") {
        group[member.as_str()] = value.clone();
    }
    let mut body = json!({ "ClusterName": name, "InstanceGroups": [group] });
    for (member, value) in extra.as_object().expect("a JSON object") {
        body[member.as_str()] = value.clone();
    }
    body
}

/// The value set a refusal listed, read out of the clause it states it in.
///
/// The ORDER a listing carries is pinned by the suite that owns it
/// (`tests/all/rejection_fidelity.rs`); what this suite asserts is WHICH values the set
/// holds, so a catalogue that has drifted from the enumeration is caught wherever the
/// member sits.
fn listed_value_set(case: &str, refused: &Value) -> BTreeSet<String> {
    let stated = message(refused);
    let opened = stated
        .find(VALUE_SET_CLAUSE)
        .map(|at| at + VALUE_SET_CLAUSE.len())
        .unwrap_or_else(|| panic!("case {case}: expected a value-set clause, got {stated:?}"));
    let rest = &stated[opened..];
    let closed = rest
        .find(']')
        .unwrap_or_else(|| panic!("case {case}: expected a closed value set, got {stated:?}"));
    rest[..closed].split(", ").map(str::to_string).collect()
}

/// RULE: `UserSettings` is one declaration for the whole service, so the same settings
/// document sent through both operations that carry it — `CreateDomain` as the domain's
/// `DefaultUserSettings` and `CreateUserProfile` as a profile's `UserSettings` — is
/// reported, member for member, by both reads.
#[tokio::test]
async fn one_shared_shape_is_served_alike_through_every_operation_that_carries_it() {
    let emulator = Emulator::new();
    let settings = user_settings();

    let created = emulator
        .ok(
            "CreateDomain",
            &domain_request("shared-shapes", settings.clone(), json!({})),
        )
        .await;
    let domain_id = str_field(&created, "DomainId");
    // A profile is admitted only by a domain that has reached `InService`, which is the
    // clock's to do: wait for that CONDITION rather than for a span.
    wait_for_domain_in_service(&emulator, REGION, &domain_id).await;
    let described_domain = emulator
        .ok("DescribeDomain", &json!({ "DomainId": domain_id }))
        .await;

    let profile = "analyst";
    emulator
        .ok(
            "CreateUserProfile",
            &json!({
                "DomainId": domain_id,
                "UserProfileName": profile,
                "UserSettings": settings.clone(),
            }),
        )
        .await;
    let described_profile = emulator
        .ok(
            "DescribeUserProfile",
            &json!({ "DomainId": domain_id, "UserProfileName": profile }),
        )
        .await;

    // One row per member the document declares, named by the JSON pointer it sits at inside
    // the settings: rows differ along the depth the member sits at (the top of the shape, a
    // nested structure, two structures down) and along its type (string, enumeration,
    // integer).
    let members = [
        "/ExecutionRole",
        "/StudioWebPortal",
        "/DefaultLandingUri",
        "/AutoMountHomeEFS",
        "/JupyterServerAppSettings/DefaultResourceSpec/InstanceType",
        "/JupyterLabAppSettings/DefaultResourceSpec/InstanceType",
        "/JupyterLabAppSettings/AppLifecycleManagement/IdleSettings/LifecycleManagement",
        "/JupyterLabAppSettings/AppLifecycleManagement/IdleSettings/IdleTimeoutInMinutes",
        "/JupyterLabAppSettings/AppLifecycleManagement/IdleSettings/MaxIdleTimeoutInMinutes",
        "/SpaceStorageSettings/DefaultEbsStorageSettings/DefaultEbsVolumeSizeInGb",
        "/SpaceStorageSettings/DefaultEbsStorageSettings/MaximumEbsVolumeSizeInGb",
    ];

    for member in members {
        let declared = settings
            .pointer(member)
            .unwrap_or_else(|| panic!("case {member}: the document declares this member"));
        for (operation, read, prefix) in [
            ("CreateDomain", &described_domain, "/DefaultUserSettings"),
            ("CreateUserProfile", &described_profile, "/UserSettings"),
        ] {
            let path = format!("{prefix}{member}");
            assert_eq!(
                read.pointer(&path),
                Some(declared),
                "case {operation} {member}: the read must report what the write declared \
                 ({declared}), got {read}"
            );
        }
    }
}

/// RULE: an enumerated member admits the value set its enumeration declares wherever the
/// member sits, so a value outside that set is refused with HTTP 400 `ValidationException`
/// listing the whole set.
#[tokio::test]
async fn an_enumerated_member_is_refused_against_the_whole_value_set_wherever_it_sits() {
    let emulator = Emulator::new();

    // Rows differ along the operation, the DEPTH the enumerated member sits at — the top of
    // the request, one structure down, three structures down, and a list carried by a list
    // element — and the size of the catalogue (one value, two, three). Every value set is
    // written out from the model
    // (`smithy_query(query="shape",shape="<Enum>")`), never read back from the service.
    let rows: Vec<(&str, &str, Value, Vec<&str>)> = vec![
        (
            "AuthMode, at the top of CreateDomain",
            "CreateDomain",
            domain_request("enum-auth", user_settings(), json!({ "AuthMode": "iam" })),
            vec!["SSO", "IAM"],
        ),
        (
            "AppNetworkAccessType, at the top of CreateDomain",
            "CreateDomain",
            domain_request(
                "enum-access",
                user_settings(),
                json!({ "AppNetworkAccessType": "vpconly" }),
            ),
            vec!["PublicInternetOnly", "VpcOnly"],
        ),
        (
            "AutoMountHomeEFS, inside the domain's default user settings",
            "CreateDomain",
            {
                let mut settings = user_settings();
                settings["AutoMountHomeEFS"] = json!("enabled");
                domain_request("enum-efs", settings, json!({}))
            },
            vec!["Enabled", "Disabled", "DefaultAsDomain"],
        ),
        (
            "LifecycleManagement, three structures inside the settings",
            "CreateDomain",
            {
                let mut settings = user_settings();
                settings["JupyterLabAppSettings"]["AppLifecycleManagement"]["IdleSettings"]
                    ["LifecycleManagement"] = json!("Enabled");
                domain_request("enum-idle", settings, json!({}))
            },
            vec!["ENABLED", "DISABLED"],
        ),
        (
            "ClusterNodeRecovery, at the top of CreateCluster",
            "CreateCluster",
            cluster_request("enum-recovery", json!({}), json!({ "NodeRecovery": "automatic" })),
            vec!["Automatic", "None"],
        ),
        (
            "ClusterNodeProvisioningMode, at the top of CreateCluster",
            "CreateCluster",
            cluster_request(
                "enum-provisioning",
                json!({}),
                json!({ "NodeProvisioningMode": "continuous" }),
            ),
            vec!["Continuous"],
        ),
        (
            "DeepHealthCheckType, in a list an instance group carries",
            "CreateCluster",
            cluster_request(
                "enum-checks",
                json!({ "OnStartDeepHealthChecks": ["InstanceStress", "instance-connectivity"] }),
                json!({}),
            ),
            vec![
                "InstanceStress",
                "InstanceConnectivity",
                "MultiNodeTrainingValidation",
            ],
        ),
    ];

    for (case, operation, body, declared) in rows {
        let (status, refused) = emulator.call_in(REGION, operation, &body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case}: expected 400 ValidationException, got {status} with {refused}"
        );
        let expected: BTreeSet<String> = declared.iter().map(|value| value.to_string()).collect();
        assert_eq!(
            listed_value_set(case, &refused),
            expected,
            "case {case}: the refusal must list the whole declared value set {declared:?}, got \
             {:?}",
            message(&refused)
        );
    }
}
