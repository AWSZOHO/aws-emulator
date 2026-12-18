// SPDX-License-Identifier: CC0-1.0

//! The AWS HealthOmics STORAGE and WORKFLOW resources a stack declares, end to end: each exists
//! in that service itself under the identity it minted, the stack publishes that identity, an
//! update that drops one resource takes away only that one, deleting the stack takes them all
//! away — and a declaration that service REFUSES fails the resource with its own refusal and
//! rolls the stack back.
//!
//! RULE: a resource type AWS publishes is one a template may declare, and a declaration of it is
//! DEPLOYED by calling the service that owns the type — so the handle the stack publishes
//! (`Ref`) resolves in that service, the values the type publishes are the ones that service
//! reported, and what that service refuses is a FAILED RESOURCE rather than the
//! `Template format error: Unrecognized resource types` a type CloudFormation does not know is
//! refused with.
//!
//! The rows of the deploy table differ along what the rule generalises over: WHICH of the five
//! types is declared, which published return value each output reads (`Ref`, `Fn::GetAtt` of an
//! ARN, an identifier, a status, a uuid, an S3 address), whether the resource's identity is the
//! identifier that service minted or the ARN it built around it, whether one resource of the
//! stack DEPENDS on another (a version on its workflow), and the template spelling (JSON with
//! long-form intrinsics, YAML with the short-form tags).
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs` builds —
//! the CloudFormation calls over its awsQuery wire, the AWS HealthOmics calls over that service's
//! own `restJson1` wire — so what is asserted is what a client that deploys the template and then
//! calls AWS HealthOmics observes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, call, create_stack, failed_resource_reason, member,
    quoted_and_class, router, settled_stack_status, stack_event_reasons, REGION, SETTLE_DEADLINE,
    SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::{describe_stack, output_value};

/// The resource types under test.
const REFERENCE_STORE: &str = "AWS::Omics::ReferenceStore";
const SEQUENCE_STORE: &str = "AWS::Omics::SequenceStore";
const RUN_CACHE: &str = "AWS::Omics::RunCache";
const WORKFLOW: &str = "AWS::Omics::Workflow";
const WORKFLOW_VERSION: &str = "AWS::Omics::WorkflowVersion";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which no row of the deploy table may ever see.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The error code AWS HealthOmics answers for a resource it does not hold, and the status that
/// error carries (the modelled 404 of every read here).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The published bounds of the modelled `SequenceStoreId` / `ReferenceStoreId` length (10..36),
/// which both stores' ids are decimal inside
/// (`smithy_query(query="operation",operation="CreateSequenceStore,CreateReferenceStore",
/// model_path="services/service-com-amazonaws-omics-omics/smithy-model/\
/// com-amazonaws-omics-omics.json")`).
const STORE_ID_WIDTH: (usize, usize) = (10, 36);

/// The published upper bound of the modelled `WorkflowId` / `RunCacheId` length (1..18), which
/// both are decimal inside.
const SHORT_ID_MAX: usize = 18;

/// One AWS HealthOmics call over the `restJson1` wire its model declares, on the method and URI
/// that operation's own `@http` binding names, signed for `omics` — that model's own `sigv4Name`
/// — in the Region the stack's resources live in.
async fn omics(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map(ToString::to_string).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://omics.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("omics.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/omics/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed AWS HealthOmics request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// That service's own read of one resource, on the URI its own `@http` binding names.
async fn read(router: &MultiServiceRouter, uri: &str) -> (u16, Value) {
    omics(router, "GET", uri, None).await
}

/// Submit `template` as `stack_name` and answer the `CreateStack` body: a type AWS publishes is
/// ADMITTED, so this never sees the template-format refusal.
async fn submitted(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(router, stack_name, template, &[]).await;
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every type Amazon Web Services publishes to be recognised, got \
         {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — every type declared is one a \
         template may declare — got {status} with body {body}"
    );
    body
}

/// Deploy `template` as `stack_name` and answer the `DescribeStacks` body of the COMPLETED
/// stack, quoting the stack's own failure reasons when the create did not complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    submitted(router, case, stack_name, template).await;
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached, "CREATE_COMPLETE",
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    let (status, described) = describe_stack(router, stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {described}"
    );
    described
}

/// The value of one stack output, which every row reads a published return value out of.
fn published(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {described}"))
}

/// Whether `id` is the decimal of `width` characters a store or workflow identifier is.
fn is_decimal_id(id: &str, width: (usize, usize)) -> bool {
    id.len() >= width.0 && id.len() <= width.1 && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `arn` is an ARN this Region's `omics` namespace holds `path` under.
fn is_omics_arn(arn: &str, path: &str) -> bool {
    arn.starts_with("arn:") && arn.contains(&format!(":omics:{REGION}:")) && arn.ends_with(path)
}

#[tokio::test]
async fn both_stores_are_created_in_the_owning_service_under_the_identities_it_minted() {
    let router = router();
    let case = "a reference store and a sequence store in one stack";
    let stack_name = "omics-stores";
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "RefStore": {
                "Type": REFERENCE_STORE,
                "Properties": {"Name": "ref-1", "Description": "the reference genome store"}
            },
            "SeqStore": {
                "Type": SEQUENCE_STORE,
                "Properties": {"Name": "seq-1", "Tags": {"tier": "gold"}}
            }
        },
        "Outputs": {
            "RefRef": {"Value": {"Ref": "RefStore"}},
            "RefArn": {"Value": {"Fn::GetAtt": ["RefStore", "Arn"]}},
            "RefId": {"Value": {"Fn::GetAtt": ["RefStore", "ReferenceStoreId"]}},
            "SeqRef": {"Value": {"Ref": "SeqStore"}},
            "SeqArn": {"Value": {"Fn::GetAtt": ["SeqStore", "Arn"]}},
            "SeqS3Uri": {"Value": {"Fn::GetAtt": ["SeqStore", "S3Uri"]}},
            "SeqAccessPoint": {"Value": {"Fn::GetAtt": ["SeqStore", "S3AccessPointArn"]}}
        }
    })
    .to_string();

    let described = deployed(&router, case, stack_name, &template).await;

    // Each store's `Ref` is the id that service minted, and `Fn::GetAtt Id` is the same value.
    let reference_id = published(case, &described, "RefRef");
    let sequence_id = published(case, &described, "SeqRef");
    for (which, id) in [("reference", &reference_id), ("sequence", &sequence_id)] {
        assert!(
            is_decimal_id(id, STORE_ID_WIDTH),
            "case {case:?}: expected the {which} store's Ref to be the decimal store id that \
             service mints, got {id:?}"
        );
    }
    assert_eq!(
        published(case, &described, "RefId"),
        reference_id,
        "case {case:?}: expected Fn::GetAtt ReferenceStoreId to be the same id the Ref returns"
    );

    // Both stores really exist in AWS HealthOmics, under those ids, and the values the stack
    // published are the ones that service reports for them.
    let (status, reference) = read(&router, &format!("/referencestore/{reference_id}")).await;
    assert_eq!(
        (status, reference.get("name").and_then(Value::as_str)),
        (200, Some("ref-1")),
        "case {case:?}: expected GetReferenceStore to report the declared store, got {reference}"
    );
    assert_eq!(
        reference.get("description").and_then(Value::as_str),
        Some("the reference genome store"),
        "case {case:?}: expected the declared description to reach the store, got {reference}"
    );
    assert_eq!(
        published(case, &described, "RefArn"),
        reference
            .get("arn")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        "case {case:?}: expected Fn::GetAtt Arn to be the ARN that service built, got {reference}"
    );

    let (status, sequence) = read(&router, &format!("/sequencestore/{sequence_id}")).await;
    assert_eq!(
        (status, sequence.get("name").and_then(Value::as_str)),
        (200, Some("seq-1")),
        "case {case:?}: expected GetSequenceStore to report the declared store, got {sequence}"
    );
    let arn = published(case, &described, "SeqArn");
    assert!(
        is_omics_arn(&arn, &format!(":sequenceStore/{sequence_id}")),
        "case {case:?}: expected the sequence store's ARN to name the store, got {arn:?}"
    );
    assert_eq!(
        arn,
        sequence.get("arn").and_then(Value::as_str).unwrap_or_default(),
        "case {case:?}: expected Fn::GetAtt Arn to be the ARN that service built, got {sequence}"
    );
    // The two S3 attributes are the access point that service fronts the store's objects with,
    // read off its own `s3Access` rather than computed here.
    for (attribute, member_name) in [
        ("SeqS3Uri", "s3Uri"),
        ("SeqAccessPoint", "s3AccessPointArn"),
    ] {
        assert_eq!(
            published(case, &described, attribute),
            sequence
                .pointer(&format!("/s3Access/{member_name}"))
                .and_then(Value::as_str)
                .unwrap_or_default(),
            "case {case:?}: expected {attribute} to be that service's own s3Access.{member_name}, \
             got {sequence}"
        );
    }

    // And each store is the one its own LISTING finds under the declared name.
    let (status, listed) = omics(
        &router,
        "POST",
        "/sequencestores",
        Some(&json!({"filter": {"name": "seq-1"}})),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: ListSequenceStores answered {listed}");
    let ids: Vec<&str> = listed
        .get("sequenceStores")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        ids,
        vec![sequence_id.as_str()],
        "case {case:?}: expected the listing under the declared name to find the one store the \
         stack published, got {listed}"
    );

    let (status, listed) = omics(
        &router,
        "POST",
        "/referencestores",
        Some(&json!({"filter": {"name": "ref-1"}})),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: ListReferenceStores answered {listed}");
    let ids: Vec<&str> = listed
        .get("referenceStores")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        ids,
        vec![reference_id.as_str()],
        "case {case:?}: expected the listing under the declared name to find the one store the \
         stack published, got {listed}"
    );

    // Deleting the stack really deletes them, so both reads answer that service's own 404.
    delete_stack(&router, case, stack_name).await;
    for uri in [
        format!("/referencestore/{reference_id}"),
        format!("/sequencestore/{sequence_id}"),
    ] {
        await_not_found(&router, case, &uri).await;
    }
}

#[tokio::test]
async fn a_run_cache_is_created_under_the_arn_that_service_built() {
    let router = router();
    let case = "a run cache declared in YAML with short-form intrinsics";
    let stack_name = "omics-run-cache";
    // `cacheS3Location` is required and bounded by its own `@pattern`
    // (`^s3://([a-z0-9][a-z0-9-.]{1,61}[a-z0-9])(/(.{0,1024}))?$`), and `CacheBehavior` is one of
    // the two values `CacheBehavior` publishes (CACHE_ON_FAILURE | CACHE_ALWAYS).
    let template = format!(
        "\
Resources:
  Cache:
    Type: {RUN_CACHE}
    Properties:
      Name: cache-1
      CacheS3Location: s3://omics-cache-bucket/caches/
      CacheBehavior: CACHE_ALWAYS
Outputs:
  CacheRef:
    Value: !Ref Cache
  CacheId:
    Value: !GetAtt Cache.Id
  CacheStatus:
    Value: !GetAtt Cache.Status
"
    );

    let described = deployed(&router, case, stack_name, &template).await;
    let arn = published(case, &described, "CacheRef");
    let id = published(case, &described, "CacheId");
    assert!(
        is_decimal_id(&id, (1, SHORT_ID_MAX)),
        "case {case:?}: expected the decimal id that service mints, got {id:?}"
    );
    assert!(
        is_omics_arn(&arn, &format!(":runCache/{id}")),
        "case {case:?}: expected the Ref to be the ARN that service built around {id}, got {arn:?}"
    );

    let (status, cache) = read(&router, &format!("/runCache/{id}")).await;
    assert_eq!(status, 200, "case {case:?}: GetRunCache answered {cache}");
    assert_eq!(
        (
            cache.get("name").and_then(Value::as_str),
            cache.get("cacheBehavior").and_then(Value::as_str),
            cache.get("arn").and_then(Value::as_str),
        ),
        (Some("cache-1"), Some("CACHE_ALWAYS"), Some(arn.as_str())),
        "case {case:?}: expected the declaration to reach the cache, got {cache}"
    );
    assert_eq!(
        published(case, &described, "CacheStatus"),
        cache
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        "case {case:?}: expected Fn::GetAtt Status to be the status that service reports, got \
         {cache}"
    );
    // The cache's own folder is minted DIRECTLY under the declared prefix.
    let cache_uri = cache
        .get("cacheS3Uri")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        cache_uri.starts_with("s3://omics-cache-bucket/caches/") && cache_uri.len() > "s3://omics-cache-bucket/caches/".len(),
        "case {case:?}: expected a folder under the declared location, got {cache_uri:?}"
    );

    delete_stack(&router, case, stack_name).await;
    await_not_found(&router, case, &format!("/runCache/{id}")).await;
}

#[tokio::test]
async fn a_workflow_and_its_version_are_created_and_the_version_alone_is_dropped_on_update() {
    let router = router();
    let case = "a workflow and a version of it, the version removed by an update";
    let stack_name = "omics-workflow";
    let with_version = json!({
        "Resources": {
            "Flow": {
                "Type": WORKFLOW,
                "Properties": {
                    "Name": "flow-1",
                    "Engine": "WDL",
                    "DefinitionUri": "s3://omics-definitions/flow-1.zip",
                    "Main": "main.wdl"
                }
            },
            "Version": {
                "Type": WORKFLOW_VERSION,
                "Properties": {
                    "WorkflowId": {"Ref": "Flow"},
                    "VersionName": "v1",
                    "Engine": "WDL",
                    "DefinitionUri": "s3://omics-definitions/flow-1-v1.zip",
                    "Main": "main.wdl"
                }
            }
        },
        "Outputs": {
            "FlowRef": {"Value": {"Ref": "Flow"}},
            "FlowArn": {"Value": {"Fn::GetAtt": ["Flow", "Arn"]}},
            "VersionRef": {"Value": {"Ref": "Version"}},
            "VersionStatus": {"Value": {"Fn::GetAtt": ["Version", "Status"]}},
            "VersionUuid": {"Value": {"Fn::GetAtt": ["Version", "Uuid"]}}
        }
    })
    .to_string();

    let described = deployed(&router, case, stack_name, &with_version).await;
    let workflow_id = published(case, &described, "FlowRef");
    assert!(
        is_decimal_id(&workflow_id, (1, SHORT_ID_MAX)),
        "case {case:?}: expected the workflow's Ref to be the id that service mints, got \
         {workflow_id:?}"
    );
    let version_arn = published(case, &described, "VersionRef");
    assert!(
        is_omics_arn(&version_arn, &format!(":workflow/{workflow_id}/version/v1")),
        "case {case:?}: expected the version's Ref to be the ARN naming its workflow and name, \
         got {version_arn:?}"
    );

    // Both exist in AWS HealthOmics, with the declaration's own name, engine and entry point.
    let (status, workflow) = read(&router, &format!("/workflow/{workflow_id}")).await;
    assert_eq!(status, 200, "case {case:?}: GetWorkflow answered {workflow}");
    assert_eq!(
        (
            workflow.get("name").and_then(Value::as_str),
            workflow.get("engine").and_then(Value::as_str),
            workflow.get("main").and_then(Value::as_str),
            workflow.get("arn").and_then(Value::as_str),
        ),
        (
            Some("flow-1"),
            Some("WDL"),
            Some("main.wdl"),
            Some(published(case, &described, "FlowArn").as_str()),
        ),
        "case {case:?}: expected the declaration to reach the workflow, got {workflow}"
    );

    let version_uri = format!("/workflow/{workflow_id}/version/v1");
    let (status, version) = read(&router, &version_uri).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetWorkflowVersion answered {version}"
    );
    assert_eq!(
        (
            version.get("versionName").and_then(Value::as_str),
            version.get("engine").and_then(Value::as_str),
            version.get("main").and_then(Value::as_str),
            version.get("arn").and_then(Value::as_str),
        ),
        (
            Some("v1"),
            Some("WDL"),
            Some("main.wdl"),
            Some(version_arn.as_str()),
        ),
        "case {case:?}: expected the declaration to reach the version, got {version}"
    );
    // The two values the version publishes that only that service produces are its own.
    assert_eq!(
        published(case, &described, "VersionStatus"),
        version
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        "case {case:?}: expected Fn::GetAtt Status to be the status that service reports, got \
         {version}"
    );
    assert_eq!(
        published(case, &described, "VersionUuid"),
        version
            .get("uuid")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        "case {case:?}: expected Fn::GetAtt Uuid to be the uuid that service stamped, got \
         {version}"
    );

    // An update that removes ONLY the version takes away only the version.
    let without_version = json!({
        "Resources": {
            "Flow": {
                "Type": WORKFLOW,
                "Properties": {
                    "Name": "flow-1",
                    "Engine": "WDL",
                    "DefinitionUri": "s3://omics-definitions/flow-1.zip",
                    "Main": "main.wdl"
                }
            }
        },
        "Outputs": {"FlowRef": {"Value": {"Ref": "Flow"}}}
    })
    .to_string();
    let (status, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack_name),
            member("TemplateBody", &without_version),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {body}"
    );
    let reached = settled_stack_status(case, &router, REGION, stack_name).await;
    assert_eq!(
        reached, "UPDATE_COMPLETE",
        "case {case:?}: expected the update to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(&router, REGION, stack_name).await
    );
    await_not_found(&router, case, &version_uri).await;
    let (status, workflow) = read(&router, &format!("/workflow/{workflow_id}")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the workflow to survive its version's removal, got {workflow}"
    );

    // And deleting the stack takes the workflow away too.
    delete_stack(&router, case, stack_name).await;
    await_not_found(&router, case, &format!("/workflow/{workflow_id}")).await;
}

#[tokio::test]
async fn a_sequence_store_name_the_account_holds_fails_the_resource_as_already_existing() {
    let router = router();
    let case = "a stack-declared store under a name an existing store already holds";

    // The CONTROL: a name no store holds deploys, and the stack's `Ref` is the one store the
    // listing finds under that name.
    let control = json!({
        "Resources": {
            "Store": {"Type": SEQUENCE_STORE, "Properties": {"Name": "fresh-1"}}
        },
        "Outputs": {"StoreRef": {"Value": {"Ref": "Store"}}}
    })
    .to_string();
    let described = deployed(&router, "a name no store holds", "omics-store-control", &control).await;
    let created = published("a name no store holds", &described, "StoreRef");

    // A store created OUTSIDE the stack now holds the name the second template declares.
    let (status, existing) = omics(
        &router,
        "POST",
        "/sequencestore",
        Some(&json!({"name": "dup-1"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the pre-existing store to be created, got {existing}"
    );
    let held = existing
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no id in {existing}"))
        .to_string();

    let duplicate = json!({
        "Resources": {
            "Store": {"Type": SEQUENCE_STORE, "Properties": {"Name": "dup-1"}}
        },
        "Outputs": {"StoreRef": {"Value": {"Ref": "Store"}}}
    })
    .to_string();
    let stack_name = "omics-store-duplicate";
    submitted(&router, case, stack_name, &duplicate).await;
    let reached = settled_stack_status(case, &router, REGION, stack_name).await;
    assert_eq!(
        reached, "ROLLBACK_COMPLETE",
        "case {case:?}: expected the refused create to be rolled back, got {reached} with \
         failure reasons {:?}",
        stack_event_reasons(&router, REGION, stack_name).await
    );

    // The resource's own failure quotes AWS HealthOmics' refusal and classifies it as a name
    // already in use — never as a refusal of the template.
    let reason =
        failed_resource_reason(case, &router, REGION, stack_name, "Store", "CREATE_FAILED").await;
    assert!(
        !reason.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected no template-format error for a type AWS publishes, got {reason:?}"
    );
    let (quoted, class) = quoted_and_class(case, &reason);
    assert!(
        quoted.starts_with("Name must be unique."),
        "case {case:?}: expected that service's own sentence, got {quoted:?}"
    );
    assert_sdk_diagnostic_with_attempts(case, &quoted, "Omics", 400);
    assert_eq!(
        class, "AlreadyExists",
        "case {case:?}: expected the name-already-in-use class, got {class:?}"
    );

    // The rejected create left the pre-existing store the only one of that name, and the
    // control stack's store untouched.
    let (status, listed) = omics(
        &router,
        "POST",
        "/sequencestores",
        Some(&json!({"filter": {"name": "dup-1"}})),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: ListSequenceStores answered {listed}");
    let ids: Vec<&str> = listed
        .get("sequenceStores")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        ids,
        vec![held.as_str()],
        "case {case:?}: expected the pre-existing store to be the only one of that name, got \
         {listed}"
    );
    let (status, kept) = read(&router, &format!("/sequencestore/{created}")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the control stack's store to be untouched, got {kept}"
    );
}

#[tokio::test]
async fn the_published_types_are_recognised_while_neighbouring_names_are_not() {
    let router = router();
    // A type AWS publishes is admitted; a name in the same namespace that it does not publish is
    // refused with the template-format error, which is the restrictive half of the same rule.
    for (case, resource_type, recognised) in [
        ("the published reference store type", REFERENCE_STORE, true),
        ("the published sequence store type", SEQUENCE_STORE, true),
        ("the published run cache type", RUN_CACHE, true),
        ("the published workflow type", WORKFLOW, true),
        ("the published workflow version type", WORKFLOW_VERSION, true),
        ("a name the namespace does not publish", "AWS::Omics::Store", false),
        ("a near miss of a published type", "AWS::Omics::SequenceStores", false),
    ] {
        let template = json!({
            "Resources": {
                "Declared": {"Type": resource_type, "Properties": {"Name": "admission"}}
            }
        })
        .to_string();
        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &template)],
        )
        .await;
        if recognised {
            assert_eq!(
                (status, body.contains(UNRECOGNIZED_TYPES)),
                (200, false),
                "case {case:?}: expected {resource_type} to be recognised, got {status} with \
                 {body}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected {resource_type} to be refused, got {status} with {body}"
            );
            assert!(
                body.contains(&format!(
                    "Template format error: Unrecognized resource types: [{resource_type}]"
                )),
                "case {case:?}: expected the template-format refusal naming {resource_type}, got \
                 {body}"
            );
        }
    }
}

/// Delete `stack_name` and hold the call to HTTP 200.
async fn delete_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) {
    let (status, body) = call(router, "DeleteStack", &[member("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {body}"
    );
}

/// Look again at `uri` until AWS HealthOmics answers its own not-found refusal for it.
///
/// The removal is owed to the stack's own clock, so what is waited for is the CONDITION rather
/// than a span of wall clock, under a generous deadline.
async fn await_not_found(router: &MultiServiceRouter, case: &str, uri: &str) {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, answered) = read(router, uri).await;
        if status == NOT_FOUND_STATUS {
            assert_eq!(
                answered.get("__type").and_then(Value::as_str),
                Some(RESOURCE_NOT_FOUND),
                "case {case:?}: expected that service's own not-found refusal for {uri}, got \
                 {answered}"
            );
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected {uri} to be released with the stack, it is still held: \
             {answered}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}
