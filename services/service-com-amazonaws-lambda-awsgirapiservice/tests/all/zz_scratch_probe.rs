// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that EVERY surface answering a `FunctionConfiguration` reports one
//! placement for a function on a capacity provider's managed instances.
//!
//! The RULE pinned here: **the placement in effect, the configuration digest and the absence of
//! a `SnapStart` setting belong to the CONFIGURATION, not to the call that reports it — so
//! `CreateFunction`, `PublishVersion`, `GetFunction`, `GetFunctionConfiguration` (unpublished
//! and at a published version) and a `ListFunctions` entry all answer the same three.** A
//! published version froze the configuration it was published from, so it reports that
//! configuration's placement and digest too.
//!
//! The members themselves — which value each optional member of the placement takes, and what a
//! function Lambda places on its own fleet reports instead — are the subject of
//! [`crate::managed_instances_placement_members`]; this suite is about the surfaces agreeing,
//! so one of them rendering the configuration its own way fails here.
//!
//! Nothing here sleeps: every assertion is about what a write answers and what a read reports
//! straight afterwards.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::function_lifecycle::{
    create_function, json_call, package_bytes, router_on, zip_file, Answer, ACCOUNT, REGION, ROLE,
};

/// Where `CreateFunction`, `PublishVersion` and the function reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the capacity-provider operations are bound.
const CAPACITY_PROVIDERS_URI: &str = "/2025-11-30/capacity-providers";

/// A well-formed capacity-provider operator role ARN.
const OPERATOR_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-capacity";

/// The provider the function here runs on.
const PROVIDER: &str = "surfaces-fleet";

/// The function under test.
const FUNCTION: &str = "surfaces-function";

/// The three members this suite compares across surfaces: the placement, the configuration
/// digest and the SnapStart setting.
fn placement_digest_and_snap_start(answer: &Answer, at: &str) -> Value {
    let body = answer.json();
    let configuration = match body.get("Configuration") {
        // `GetFunction` nests the configuration it reports.
        Some(nested) => nested.clone(),
        None => body,
    };
    json!({
        "at": at,
        "CapacityProviderConfig": configuration.get("CapacityProviderConfig").cloned(),
        "ConfigSha256": configuration.get("ConfigSha256").cloned(),
        "SnapStart": configuration.get("SnapStart").cloned(),
    })
}

#[tokio::test]
async fn every_surface_reports_one_placement_and_digest_for_a_managed_instances_function() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let provider_arn = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:capacity-provider:{PROVIDER}");

    let provider = json_call(
        &router,
        "POST",
        CAPACITY_PROVIDERS_URI,
        &json!({
            "CapacityProviderName": PROVIDER,
            "VpcConfig": { "SubnetIds": ["subnet-10000000"], "SecurityGroupIds": [] },
            "PermissionsConfig": { "CapacityProviderOperatorRoleArn": OPERATOR_ROLE },
        }),
    )
    .await;
    assert_eq!(
        provider.status,
        202,
        "CreateCapacityProvider must answer 202, got {} {}",
        provider.status,
        String::from_utf8_lossy(&provider.body)
    );

    let created = create_function(
        &router,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.13",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(48)) },
            "CapacityProviderConfig": {
                "LambdaManagedInstancesCapacityProviderConfig": {
                    "CapacityProviderArn": provider_arn,
                    "PerExecutionEnvironmentMaxConcurrency": 32,
                    "ExecutionEnvironmentMemoryGiBPerVCpu": 4.0,
                },
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let expected = placement_digest_and_snap_start(&created, "the create");

    // The version published from this configuration froze it, so it reports the same three.
    let published = json_call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/versions"),
        &json!({}),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "PublishVersion must answer 201, got {} {}",
        published.status,
        String::from_utf8_lossy(&published.body)
    );
    let version = published
        .string("Version")
        .unwrap_or_else(|| panic!("the published version must carry its own Version"));

    let listed = json_call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}?MaxItems=50"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        listed.status,
        200,
        "ListFunctions must answer 200, got {} {}",
        listed.status,
        String::from_utf8_lossy(&listed.body)
    );
    let entry = listed.json()["Functions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|entry| entry["FunctionName"] == json!(FUNCTION))
        .unwrap_or_else(|| {
            panic!(
                "the listing must report the function, got {}",
                String::from_utf8_lossy(&listed.body)
            )
        });
    let listed_members = json!({
        "at": "the listing entry",
        "CapacityProviderConfig": entry.get("CapacityProviderConfig").cloned(),
        "ConfigSha256": entry.get("ConfigSha256").cloned(),
        "SnapStart": entry.get("SnapStart").cloned(),
    });

    let surfaces = vec![
        placement_digest_and_snap_start(&published, "PublishVersion"),
        placement_digest_and_snap_start(
            &json_call(
                &router,
                "GET",
                &format!("{FUNCTIONS_URI}/{FUNCTION}/configuration"),
                &Value::Null,
            )
            .await,
            "GetFunctionConfiguration",
        ),
        placement_digest_and_snap_start(
            &json_call(
                &router,
                "GET",
                &format!("{FUNCTIONS_URI}/{FUNCTION}/configuration?Qualifier={version}"),
                &Value::Null,
            )
            .await,
            "GetFunctionConfiguration at the published version",
        ),
        placement_digest_and_snap_start(
            &json_call(
                &router,
                "GET",
                &format!("{FUNCTIONS_URI}/{FUNCTION}"),
                &Value::Null,
            )
            .await,
            "GetFunction",
        ),
        listed_members,
    ];
    for reported in surfaces {
        let at = reported["at"].clone();
        for member in ["CapacityProviderConfig", "ConfigSha256", "SnapStart"] {
            assert_eq!(
                reported[member],
                expected[member],
                "case {at}: expected {member} {} , got {}",
                expected[member],
                reported[member]
            );
        }
    }
}
