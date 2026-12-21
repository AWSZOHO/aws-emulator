// SPDX-License-Identifier: CC0-1.0

//! What a workflow create has to carry before anything is created: a destination image in the
//! account's own private registry, and — for a version — a definition to perform.
//!
//! Every case drives the real wire path (the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers), so what is asserted is what
//! a signed AWS SDK request observes. The HTTP harness is the one `private_workflow_runs`
//! owns.
//!
//! The two rules under test:
//!
//! * every `containerRegistryMap.imageMappings[].destinationImage` a create carries addresses
//!   an image of a PRIVATE Amazon ECR registry — `destinationImage` is "the URI of the
//!   corresponding image in the private ECR registry" — so a destination written on any other
//!   registry is a modelled `ValidationException` and nothing is created;
//! * a workflow VERSION is the performance of a definition, so a create naming none of
//!   `definitionZip`, `definitionUri` and `definitionRepository` is a modelled
//!   `ValidationException` too, and the version it asked for is in no listing afterwards.

use serde_json::{json, Value};
use service_com_amazonaws_omics_omics::state::{
    DEFINITION_SOURCE_REQUIRED, DESTINATION_IMAGE_FORMAT,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    call, create_workflow, created_id, emulator, error_code, get_workflow, items, ACCOUNT, REGION,
};

/// A private-registry image URI of this account, as Amazon ECR publishes one
/// (`<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>]`).
fn private_image(path: &str) -> String {
    format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/{path}")
}

/// A container registry map with one image mapping in it.
fn map_to(source: &str, destination: &str) -> Value {
    json!({
        "imageMappings": [ { "sourceImage": source, "destinationImage": destination } ]
    })
}

/// The refusal a destination outside a private registry is answered with, worded as the
/// service words this error class: the mapping's own source image and the destination it
/// carried, around fixed text that ends with the literal format a destination must be written
/// in.
fn expected_refusal(source: &str, destination: &str) -> String {
    format!(
        "Invalid ECR URI format for destination image in {source} mapping: '{destination}'. \
         Destination image must be in the format: '{DESTINATION_IMAGE_FORMAT}'"
    )
}

/// `GET /workflow{query}`.
async fn list_workflows(router: &MultiServiceRouter, query: &str) -> (u16, Value) {
    call(router, "GET", &format!("/workflow{query}"), None).await
}

/// `POST /workflow/{workflowId}/version`.
async fn create_version(
    router: &MultiServiceRouter,
    workflow_id: &str,
    body: &Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/workflow/{workflow_id}/version"),
        Some(body),
    )
    .await
}

/// `GET /workflow/{workflowId}/version`.
async fn list_versions(router: &MultiServiceRouter, workflow_id: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/workflow/{workflow_id}/version"),
        None,
    )
    .await
}

/// The `message` a modelled error carried.
fn error_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// The destinations a create must be refused for: a registry that is not a private one,
/// whatever shape it is written in. The rule generalises over the registry the destination is
/// written on, so the rows differ along exactly that.
const OUTSIDE_A_PRIVATE_REGISTRY: &[(&str, &str)] = &[
    (
        "the public registry",
        "public.ecr.aws/amazonlinux/amazonlinux:2023-minimal",
    ),
    ("an unqualified image", "amazonlinux:2023-minimal"),
    ("another registry", "quay.io/biocontainers/samtools:1.19"),
    (
        "a host that only looks like a registry's",
        "registry.dkr.ecr.us-east-1.amazonaws.com/aligner:1",
    ),
    (
        "a registry host with no repository after it",
        "000000000000.dkr.ecr.us-east-1.amazonaws.com/",
    ),
];

/// The destinations a create must be ACCEPTED for: images of a private registry, however the
/// image is qualified.
fn inside_a_private_registry() -> Vec<(&'static str, String)> {
    vec![
        ("an untagged repository", private_image("genomics")),
        ("a tagged image", private_image("genomics:2023-minimal")),
        ("a namespaced repository", private_image("team/aligner:v1")),
        (
            "an image addressed by digest",
            private_image("aligner@sha256:9b2aa5c9e0ff"),
        ),
    ]
}

#[tokio::test]
async fn a_workflow_create_is_refused_for_a_destination_outside_a_private_registry() {
    let router = emulator();
    for (case, destination) in OUTSIDE_A_PRIVATE_REGISTRY {
        let source = "public.ecr.aws/amazonlinux/amazonlinux:2023-minimal";
        let name = format!("mapped-{}", case.replace(' ', "-"));
        let (status, body) = create_workflow(
            &router,
            &json!({
                "requestId": format!("refused-{name}"),
                "name": name,
                "definitionUri": "s3://omics-emulator-bucket/workflow.zip",
                "containerRegistryMap": map_to(source, destination),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for {destination:?}, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            expected_refusal(source, destination),
            "case {case:?}: the refusal must name the mapping and the destination"
        );

        // A refused create creates NOTHING: the name it asked for is in no listing.
        let (status, page) = list_workflows(&router, &format!("?name={name}")).await;
        assert!(
            items(case, status, &page).is_empty(),
            "case {case:?}: a refused create must leave no workflow, got {page:?}"
        );
    }
}

#[tokio::test]
async fn a_workflow_create_keeps_a_map_whose_destinations_are_private_registry_images() {
    let router = emulator();
    for (case, destination) in inside_a_private_registry() {
        let source = "quay.io/biocontainers/samtools:1.19";
        let map = map_to(source, &destination);
        let (status, body) = create_workflow(
            &router,
            &json!({
                "requestId": format!("accepted-{case}"),
                "definitionUri": "s3://omics-emulator-bucket/workflow.zip",
                "containerRegistryMap": map,
            }),
        )
        .await;
        let workflow_id = created_id(case, status, &body);

        // The map is kept as it arrived, so the read reports the very mapping it stored.
        let (status, read) = get_workflow(&router, &workflow_id).await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {read:?}");
        assert_eq!(
            read.get("containerRegistryMap")
                .and_then(|stored| stored.get("imageMappings")),
            map.get("imageMappings"),
            "case {case:?}: expected the stored mapping back, got {read:?}"
        );
    }
}

#[tokio::test]
async fn a_version_create_is_refused_for_a_destination_outside_a_private_registry() {
    let router = emulator();
    let (status, body) = create_workflow(
        &router,
        &json!({
            "requestId": "version-map-owner",
            "definitionUri": "s3://omics-emulator-bucket/workflow.zip",
        }),
    )
    .await;
    let workflow_id = created_id("the versions' workflow", status, &body);

    for (index, (case, destination)) in OUTSIDE_A_PRIVATE_REGISTRY.iter().enumerate() {
        let source = "public.ecr.aws/amazonlinux/amazonlinux:2023-minimal";
        let version_name = format!("refused-{index}");
        let (status, body) = create_version(
            &router,
            &workflow_id,
            &json!({
                "versionName": version_name,
                "requestId": format!("refused-{version_name}"),
                "definitionUri": "s3://omics-emulator-bucket/version.zip",
                "containerRegistryMap": map_to(source, destination),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for {destination:?}, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            expected_refusal(source, destination),
            "case {case:?}: the refusal must name the mapping and the destination"
        );
    }

    // Not one of the refused creates left a version behind.
    let (status, page) = list_versions(&router, &workflow_id).await;
    assert!(
        items("refused versions", status, &page).is_empty(),
        "a refused create must leave no version, got {page:?}"
    );

    // And a destination inside the private registry is accepted on the same workflow.
    for (index, (case, destination)) in inside_a_private_registry().iter().enumerate() {
        let map = map_to("quay.io/biocontainers/samtools:1.19", destination);
        let version_name = format!("accepted-{index}");
        let (status, body) = create_version(
            &router,
            &workflow_id,
            &json!({
                "versionName": version_name,
                "requestId": format!("accepted-{version_name}"),
                "definitionUri": "s3://omics-emulator-bucket/version.zip",
                "containerRegistryMap": map,
            }),
        )
        .await;
        assert_eq!(status, 201, "case {case:?}: expected 201, got {body:?}");
    }
}

#[tokio::test]
async fn a_version_create_requires_one_of_the_definition_sources() {
    let router = emulator();
    let (status, body) = create_workflow(
        &router,
        &json!({
            "requestId": "definition-source-owner",
            "definitionUri": "s3://omics-emulator-bucket/workflow.zip",
        }),
    )
    .await;
    let workflow_id = created_id("the versions' workflow", status, &body);

    // The rule generalises over everything ELSE a create may carry, so the rows are version
    // creates that carry no definition source and differ in what they do carry.
    let zip = ::aws_smithy_types::base64::encode(b"PK\x03\x04 an archive".as_slice());
    let registry_map = map_to(
        "quay.io/biocontainers/samtools:1.19",
        &private_image("samtools:1.19"),
    );
    for (index, (case, extra)) in [
        ("nothing but the required members", json!({})),
        ("only a container registry map", json!({ "containerRegistryMap": registry_map })),
        (
            "a registry map file and a description",
            json!({
                "containerRegistryMapUri": "s3://omics-emulator-bucket/registry-map.json",
                "description": "a version with no definition",
            }),
        ),
        (
            "an engine, a main path and a parameter template",
            json!({
                "engine": "WDL",
                "main": "main.wdl",
                "parameterTemplate": { "sample": { "description": "the sample" } },
            }),
        ),
        ("an empty definition archive", json!({ "definitionZip": "" })),
    ]
    .into_iter()
    .enumerate()
    {
        let version_name = format!("no-source-{index}");
        let mut request = json!({
            "versionName": version_name,
            "requestId": format!("no-source-{version_name}"),
        });
        let members = request.as_object_mut().expect("the request is an object");
        for (member, value) in extra.as_object().expect("the row is an object") {
            members.insert(member.clone(), value.clone());
        }

        let (status, body) = create_version(&router, &workflow_id, &request).await;
        assert_eq!(status, 400, "case {case:?}: expected 400, got {body:?}");
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            DEFINITION_SOURCE_REQUIRED,
            "case {case:?}: the refusal must be the one this error class carries"
        );
    }

    // None of them was created.
    let (status, page) = list_versions(&router, &workflow_id).await;
    assert!(
        items("no definition source", status, &page).is_empty(),
        "a refused create must leave no version, got {page:?}"
    );

    // Each of the three sources on its own is enough, so each row is created.
    for (index, (case, source)) in [
        (
            "a definition URI",
            json!({ "definitionUri": "s3://omics-emulator-bucket/version.zip" }),
        ),
        ("a definition archive", json!({ "definitionZip": zip })),
        (
            "a definition repository",
            json!({
                "definitionRepository": {
                    "connectionArn": format!(
                        "arn:aws:codeconnections:{REGION}:{ACCOUNT}:connection/omics-emulator"
                    ),
                    "fullRepositoryId": "genomics-org/pipelines",
                },
            }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let version_name = format!("sourced-{index}");
        let mut request = json!({
            "versionName": version_name,
            "requestId": format!("sourced-{version_name}"),
        });
        let members = request.as_object_mut().expect("the request is an object");
        for (member, value) in source.as_object().expect("the row is an object") {
            members.insert(member.clone(), value.clone());
        }
        let (status, body) = create_version(&router, &workflow_id, &request).await;
        assert_eq!(status, 201, "case {case:?}: expected 201, got {body:?}");
    }
}
