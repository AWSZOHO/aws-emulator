// SPDX-License-Identifier: CC0-1.0

//! `ListNetworkMigrationCodeGenerationSegments`, end to end over HTTP.
//!
//! The rule under test: the listing reports the code-generation segments the
//! code-generation runs of ONE execution of ONE network migration definition of the
//! caller's account HAVE GENERATED — one component per part of the plan the run generated
//! code for, which is the definition's target network plus one component per source
//! configuration it names, each carrying one artifact per output format the run generates
//! code in — in the order the runs generated them. A run whose work is still in flight has
//! generated nothing and is reported no segments; `filters.segmentIDs` narrows the selection
//! to the ids it names; `maxResults`/`nextToken` page it without repeating or dropping a
//! segment; a token this service never issued is refused with 400 `ValidationException`; a
//! definition or an execution the account holds no record of is refused with 404
//! `ResourceNotFoundException` rather than answered with an empty page; and reading changes
//! nothing a later caller sees.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the generated segments are
//! read back through the listing's own operation. The store is reached directly only to
//! carry a stored instant into the past — waiting for one would make the outcome depend on
//! how fast the host runs.
//!
//! The harness (`Mgn`, `error_code`, the account constant) is the one
//! `application_lifecycle.rs` defines; the execution helpers are the ones
//! `network_migration_mapping_start.rs` defines.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};
use crate::network_migration_mapping_start::{
    execution_id_of, is_uuid_shaped, job_id_of, staged_execution, start_mapping, uuid_shaped,
    START_MAPPING_SUCCESS,
};

/// The modelled `http.uri` of each operation this suite drives
/// (`smithy_query(query="operation",operation="…")`), without the leading slash the harness
/// adds.
const CREATE_DEFINITION: &str = "network-migration/CreateNetworkMigrationDefinition";
const START_CODE_GENERATION: &str = "network-migration/StartNetworkMigrationCodeGeneration";
const LIST_SEGMENTS: &str = "network-migration/ListNetworkMigrationCodeGenerationSegments";

/// The status `StartNetworkMigrationCodeGeneration` answers a success with, as
/// `network_migration_pipeline_progress.rs` states it from the wire side.
const START_CODE_GENERATION_SUCCESS: u16 = 201;

/// The `NetworkMigrationCodeGenerationSegmentType` values. Source:
/// `smithy_query(query="shape",shape="NetworkMigrationCodeGenerationSegmentType")` →
/// `values` (`WORKLOAD` | `APPLIANCE` | `NETWORK`).
const SEGMENT_TYPE_WORKLOAD: &str = "WORKLOAD";
const SEGMENT_TYPE_APPLIANCE: &str = "APPLIANCE";
const SEGMENT_TYPE_NETWORK: &str = "NETWORK";

/// The `NetworkMigrationCodeGenerationArtifactSubType` values. Source:
/// `smithy_query(query="shape",shape="NetworkMigrationCodeGenerationArtifactSubType")` →
/// `values` (`APPLICATION` | `NESTED_STACK` | `STACK`).
const SUB_TYPE_APPLICATION: &str = "APPLICATION";
const SUB_TYPE_NESTED_STACK: &str = "NESTED_STACK";
const SUB_TYPE_STACK: &str = "STACK";

/// The logical name the generated code gives the definition's target network, which every
/// run generates exactly one component for.
const TARGET_NETWORK_LOGICAL_ID: &str = "TargetNetwork";

/// A `CreateNetworkMigrationDefinition` body naming one source configuration per entry of
/// `environments`, each a `SourceEnvironment` the model declares
/// (`smithy_query(query="shape",shape="SourceEnvironment")`).
fn definition_request(name: &str, environments: &[&str]) -> Value {
    let mut request = json!({
        "name": name,
        "targetS3Configuration": {
            "s3Bucket": "migration-artifacts",
            "s3BucketOwner": EMULATOR_ACCOUNT,
        },
        "targetNetwork": {
            "topology": "HUB_AND_SPOKE",
            "inboundCidr": "10.0.0.0/16",
        },
    });
    if !environments.is_empty() {
        request["sourceConfigurations"] = json!(environments
            .iter()
            .enumerate()
            .map(|(index, environment)| json!({
                "sourceEnvironment": environment,
                "sourceS3Configuration": {
                    "s3Bucket": "source-exports",
                    "s3BucketOwner": EMULATOR_ACCOUNT,
                    "s3Key": format!("exports/source-{index}.json"),
                },
            }))
            .collect::<Vec<Value>>());
    }
    request
}

/// A definition naming `environments`, answering its minted `networkMigrationDefinitionID`.
async fn create_definition(mgn: &Mgn, case: &str, name: &str, environments: &[&str]) -> String {
    let (status, created) = mgn
        .call(CREATE_DEFINITION, &definition_request(name, environments))
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
         {created:?}"
    );
    created["networkMigrationDefinitionID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no networkMigrationDefinitionID in {created:?}"))
        .to_string()
}

/// Carry a stored instant into the past, so what the clock owes at it is already due.
fn settled() -> SystemTime {
    SystemTime::now() - Duration::from_secs(1)
}

/// The execution of `definition_id` whose mapping stage has completed: a code-generation run
/// has nothing to generate from until then. Answers its `networkMigrationExecutionID`.
async fn mapped_execution(mgn: &Mgn, case: &str, definition_id: &str) -> String {
    let execution_id = execution_id_of(case, &staged_execution(mgn, case, definition_id).await);
    let (status, started) = start_mapping(mgn, definition_id, &execution_id, None).await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: the mapping start expected {START_MAPPING_SUCCESS}, got {status} with \
         {started:?}"
    );
    let job_id = job_id_of(case, &started);
    let store = mgn.store();
    let mut guard = store.lock();
    let instant = settled();
    guard
        .network_migration_mapping_jobs
        .get_mut(&job_id)
        .expect("the started mapping job is in the store")
        .completes_at = instant;
    if let Some(execution) = guard.network_migration_executions.get_mut(&execution_id) {
        execution.work_due_at = Some(instant);
    }
    execution_id
}

/// `StartNetworkMigrationCodeGeneration` for `definition_id`/`execution_id`, generating
/// `formats`, answering the run's minted `jobID`.
async fn start_code_generation(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    formats: &[&str],
) -> String {
    let mut request = json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
    });
    if !formats.is_empty() {
        request["codeGenerationOutputFormatTypes"] = json!(formats);
    }
    let (status, started) = mgn.call(START_CODE_GENERATION, &request).await;
    assert_eq!(
        status, START_CODE_GENERATION_SUCCESS,
        "case {case:?}: StartNetworkMigrationCodeGeneration expected \
         {START_CODE_GENERATION_SUCCESS}, got {status} with {started:?}"
    );
    job_id_of(case, &started)
}

/// Carry a code-generation run to the instant its completion is owed at, so what it
/// generated is generated.
fn finish_code_generation_run(mgn: &Mgn, job_id: &str, execution_id: &str) {
    let store = mgn.store();
    let mut guard = store.lock();
    let instant = settled();
    guard
        .network_migration_code_generation_jobs
        .get_mut(job_id)
        .expect("the started code-generation run is in the store")
        .completes_at = instant;
    if let Some(execution) = guard.network_migration_executions.get_mut(execution_id) {
        execution.work_due_at = Some(instant);
    }
}

/// A definition naming `environments` whose one execution has run code generation in
/// `formats` to completion: the ids of the definition and that execution.
async fn generated_run(
    mgn: &Mgn,
    case: &str,
    name: &str,
    environments: &[&str],
    formats: &[&str],
) -> (String, String) {
    let definition_id = create_definition(mgn, case, name, environments).await;
    let execution_id = mapped_execution(mgn, case, &definition_id).await;
    let job_id =
        start_code_generation(mgn, case, &definition_id, &execution_id, formats).await;
    finish_code_generation_run(mgn, &job_id, &execution_id);
    (definition_id, execution_id)
}

/// `ListNetworkMigrationCodeGenerationSegments` with whatever members `extra` carries beyond
/// the two required ids.
async fn list_segments(
    mgn: &Mgn,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> (u16, Value) {
    let mut request = json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            request[member] = value.clone();
        }
    }
    mgn.call(LIST_SEGMENTS, &request).await
}

/// The `items` of a listing that must succeed.
async fn segments(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> Vec<Value> {
    let (status, body) = list_segments(mgn, definition_id, execution_id, extra).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationCodeGenerationSegments expected 200, got {status} \
         with {body:?}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
        .clone()
}

fn member<'a>(case: &str, item: &'a Value, name: &str) -> &'a str {
    item[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no {name} in {item:?}"))
}

/// Whether a reported `smithy.api#Timestamp` member is the epoch-seconds number restJson1
/// carries one as.
fn is_reported_instant(reported: &Value) -> bool {
    reported.as_f64().is_some_and(|seconds| seconds > 0.0)
}

/// What the run generates for a definition naming `environments`: the network component
/// first, then one component per source configuration, each with the kind the source
/// environment gives it and the logical name its 1-based place gives it.
///
/// The appliance environments are the ones that describe a network appliance rather than an
/// inventory of workloads; the catalogue is the model's own `SourceEnvironment` value list
/// (`smithy_query(query="shape",shape="SourceEnvironment")`).
fn expected_components(environments: &[&str]) -> Vec<(&'static str, String)> {
    let mut expected = vec![(SEGMENT_TYPE_NETWORK, TARGET_NETWORK_LOGICAL_ID.to_string())];
    for (index, environment) in environments.iter().enumerate() {
        let appliance = matches!(
            *environment,
            "FORTIGATE_FIREWALL" | "PALO_ALTO_FIREWALL" | "F5_BIGIP"
        );
        let (segment_type, stem) = if appliance {
            (SEGMENT_TYPE_APPLIANCE, "Appliance")
        } else {
            (SEGMENT_TYPE_WORKLOAD, "Workload")
        };
        expected.push((segment_type, format!("{stem}-{}", index + 1)));
    }
    expected
}

/// A generated run is reported one segment per component of the plan it generated code for:
/// the definition's target network, and one per source configuration it names.
///
/// The rows span what the rule generalises over — how many source configurations the
/// definition names, up to the three the modelled `SourceConfigurationList` allows, and
/// which source environments they name, appliance and workload sources alike (none of them
/// the one the recorded call used).
#[tokio::test]
async fn the_listing_reports_one_segment_per_component_the_run_generated() {
    let rows: [(&str, &[&str]); 4] = [
        ("no source configuration at all", &[]),
        ("one workload source", &["VSPHERE"]),
        ("one appliance source", &["FORTIGATE_FIREWALL"]),
        (
            "the three sources the model allows",
            &["NSX", "F5_BIGIP", "AWS_DISCOVERY_COLLECTOR"],
        ),
    ];

    for (case, environments) in rows {
        let mgn = Mgn::new();
        let (definition_id, execution_id) = generated_run(
            &mgn,
            case,
            "code-generation-segments-plan",
            environments,
            &["CDK_L2"],
        )
        .await;

        let listed = segments(&mgn, case, &definition_id, &execution_id, json!({})).await;
        let expected = expected_components(environments);
        assert_eq!(
            listed
                .iter()
                .map(|item| (
                    member(case, item, "segmentType").to_string(),
                    member(case, item, "logicalID").to_string()
                ))
                .collect::<Vec<_>>(),
            expected
                .iter()
                .map(|(segment_type, logical_id)| (
                    (*segment_type).to_string(),
                    logical_id.clone()
                ))
                .collect::<Vec<_>>(),
            "case {case:?}: the run must generate the network component and one per source \
             configuration, got {listed:?}"
        );

        let network_segment = listed
            .iter()
            .find(|item| member(case, item, "segmentType") == SEGMENT_TYPE_NETWORK)
            .unwrap_or_else(|| panic!("case {case:?}: no network component in {listed:?}"));
        let network_segment_id = member(case, network_segment, "segmentID").to_string();

        let mut ids: BTreeSet<String> = BTreeSet::new();
        for item in &listed {
            let segment_id = member(case, item, "segmentID").to_string();
            assert!(
                is_uuid_shaped(&segment_id),
                "case {case:?}: segmentID must match the modelled SegmentID pattern, got \
                 {segment_id:?}"
            );
            assert!(
                ids.insert(segment_id.clone()),
                "case {case:?}: every generated segment must carry its own id, {segment_id:?} \
                 repeats in {listed:?}"
            );
            assert_eq!(
                (
                    item["networkMigrationDefinitionID"].as_str(),
                    item["networkMigrationExecutionID"].as_str(),
                ),
                (Some(definition_id.as_str()), Some(execution_id.as_str())),
                "case {case:?}: the segment must name the run's definition and execution, got \
                 {item:?}"
            );
            assert!(
                is_uuid_shaped(member(case, item, "jobID")),
                "case {case:?}: the segment must name the run that generated it, got {item:?}"
            );
            assert!(
                is_reported_instant(&item["createdAt"]),
                "case {case:?}: createdAt must be an epoch-seconds number, got {item:?}"
            );
            // The components of the plan are generated INTO the run's network, and the
            // network into none of them.
            let referenced = item["referencedSegments"].as_array().cloned();
            if segment_id == network_segment_id {
                assert!(
                    referenced.is_none(),
                    "case {case:?}: the network component references no segment, got {item:?}"
                );
            } else {
                assert_eq!(
                    referenced,
                    Some(vec![json!(network_segment_id)]),
                    "case {case:?}: a component must reference the network it is generated \
                     into, got {item:?}"
                );
            }
            // No mapper segment is recorded by this service, so no id that resolves to
            // nothing is reported for one.
            assert!(
                item["mapperSegmentID"].is_null(),
                "case {case:?}: mapperSegmentID must be absent, got {item:?}"
            );
        }

        // A read changes nothing a later caller sees.
        let again = segments(&mgn, case, &definition_id, &execution_id, json!({})).await;
        assert_eq!(
            again, listed,
            "case {case:?}: a second listing must answer the same page, got {again:?}"
        );
    }
}

/// A run generates its segments at the instant its completion is owed: until then it has
/// generated nothing, and a run of ANOTHER execution's or another definition's plan is never
/// this one's.
#[tokio::test]
async fn the_listing_reports_a_runs_segments_only_once_it_has_generated_them() {
    let case = "a run in flight and then generated";
    let mgn = Mgn::new();
    let definition_id =
        create_definition(&mgn, case, "code-generation-segments-timing", &["VSPHERE"]).await;
    let execution_id = mapped_execution(&mgn, case, &definition_id).await;
    let job_id =
        start_code_generation(&mgn, case, &definition_id, &execution_id, &["TERRAFORM"]).await;

    assert!(
        segments(&mgn, case, &definition_id, &execution_id, json!({}))
            .await
            .is_empty(),
        "case {case:?}: a run still generating has generated no segment"
    );

    finish_code_generation_run(&mgn, &job_id, &execution_id);
    let listed = segments(&mgn, case, &definition_id, &execution_id, json!({})).await;
    assert_eq!(
        listed.len(),
        2,
        "case {case:?}: the finished run must report the components it generated, got {listed:?}"
    );
    assert!(
        listed
            .iter()
            .all(|item| member(case, item, "jobID") == job_id),
        "case {case:?}: every segment must name the run that generated it, got {listed:?}"
    );

    // Another definition's run is not this one's, however many segments it generated.
    let other_case = "another definition's run";
    let (other_definition, other_execution) = generated_run(
        &mgn,
        other_case,
        "code-generation-segments-other",
        &["NSX", "VSPHERE"],
        &["LZA"],
    )
    .await;
    let other = segments(
        &mgn,
        other_case,
        &other_definition,
        &other_execution,
        json!({}),
    )
    .await;
    assert_eq!(
        other.len(),
        3,
        "case {other_case:?}: the other run reports its own components, got {other:?}"
    );
    let mine: BTreeSet<String> = listed
        .iter()
        .map(|item| member(case, item, "segmentID").to_string())
        .collect();
    assert!(
        other
            .iter()
            .all(|item| !mine.contains(member(other_case, item, "segmentID"))),
        "case {other_case:?}: one run's segments are never another's, got {other:?}"
    );
}

/// Each generated segment carries one artifact per output format the run generates code in,
/// in the form that format's toolchain takes and as what the generated code IS within the
/// run's output.
///
/// The rows span the modelled `CodeGenerationOutputFormatType` catalogue
/// (`smithy_query(query="shape",shape="CodeGenerationOutputFormatType")`: CDK_L1 | CDK_L2 |
/// TERRAFORM | LZA), a request naming two of them, and a request naming none.
#[tokio::test]
async fn each_segment_carries_one_artifact_per_output_format_the_run_generates() {
    // Each row: the formats the run generates in, and the artifact type each one's code
    // takes.
    let rows: [(&str, &[&str], &[&str]); 6] = [
        ("CDK_L1", &["CDK_L1"], &["CDK_TYPESCRIPT"]),
        ("CDK_L2", &["CDK_L2"], &["CDK_L2_TYPESCRIPT"]),
        ("TERRAFORM", &["TERRAFORM"], &["TERRAFORM_CONFIGURATION"]),
        ("LZA", &["LZA"], &["CLOUDFORMATION_TEMPLATE"]),
        (
            "two formats at once",
            &["LZA", "TERRAFORM"],
            // Stored in one order with no repeats, so the artifacts follow the formats as
            // the run holds them rather than as the request spelled them.
            &["CLOUDFORMATION_TEMPLATE", "TERRAFORM_CONFIGURATION"],
        ),
        ("no format named", &[], &[]),
    ];

    for (case, formats, artifact_types) in rows {
        let mgn = Mgn::new();
        let (definition_id, execution_id) = generated_run(
            &mgn,
            case,
            "code-generation-segments-artifacts",
            &["VSPHERE", "PALO_ALTO_FIREWALL"],
            formats,
        )
        .await;
        let listed = segments(&mgn, case, &definition_id, &execution_id, json!({})).await;

        let mut artifact_ids: BTreeSet<String> = BTreeSet::new();
        for item in &listed {
            let segment_type = member(case, item, "segmentType");
            let artifacts = item["artifacts"].as_array().cloned();
            if artifact_types.is_empty() {
                assert!(
                    artifacts.is_none(),
                    "case {case:?}: a run that generates no format generates no artifact, got \
                     {item:?}"
                );
                continue;
            }
            let artifacts = artifacts.unwrap_or_else(|| {
                panic!("case {case:?}: no artifacts for the generated segment {item:?}")
            });
            assert_eq!(
                artifacts
                    .iter()
                    .map(|artifact| member(case, artifact, "artifactType").to_string())
                    .collect::<Vec<_>>(),
                artifact_types
                    .iter()
                    .map(|artifact_type| (*artifact_type).to_string())
                    .collect::<Vec<_>>(),
                "case {case:?}: the artifacts must be the code the named formats take, got \
                 {artifacts:?}"
            );
            let expected_sub_type = match segment_type {
                SEGMENT_TYPE_NETWORK => SUB_TYPE_STACK,
                SEGMENT_TYPE_APPLIANCE => SUB_TYPE_NESTED_STACK,
                _ => SUB_TYPE_APPLICATION,
            };
            for artifact in &artifacts {
                assert_eq!(
                    member(case, artifact, "artifactSubType"),
                    expected_sub_type,
                    "case {case:?}: a {segment_type} component's code is {expected_sub_type}, \
                     got {artifact:?}"
                );
                assert_eq!(
                    member(case, artifact, "logicalID"),
                    member(case, item, "logicalID"),
                    "case {case:?}: the artifact must carry the logical name of the component \
                     it is the code of, got {artifact:?}"
                );
                let artifact_id = member(case, artifact, "artifactID").to_string();
                assert!(
                    is_uuid_shaped(&artifact_id),
                    "case {case:?}: artifactID must match the modelled pattern, got \
                     {artifact_id:?}"
                );
                assert!(
                    artifact_ids.insert(artifact_id.clone()),
                    "case {case:?}: every artifact must carry its own id, {artifact_id:?} \
                     repeats in {listed:?}"
                );
                assert!(
                    is_reported_instant(&artifact["createdAt"]),
                    "case {case:?}: the artifact's createdAt must be an epoch-seconds number, \
                     got {artifact:?}"
                );
                // Nothing wrote an object for the artifact, so no location and no hash of
                // one is reported.
                assert!(
                    artifact["outputS3Configuration"].is_null()
                        && artifact["checksum"].is_null(),
                    "case {case:?}: no object was written, so none is reported, got {artifact:?}"
                );
            }
        }
    }
}

/// `filters.segmentIDs` narrows the selection to the ids it names; an absent filter, and a
/// present-but-empty list, select everything.
#[tokio::test]
async fn the_listing_honours_the_modelled_segment_id_filter() {
    let case = "filters";
    let mgn = Mgn::new();
    let (definition_id, execution_id) = generated_run(
        &mgn,
        case,
        "code-generation-segments-filters",
        &["VSPHERE", "F5_BIGIP"],
        &["CDK_L1"],
    )
    .await;
    let all: Vec<String> = segments(&mgn, case, &definition_id, &execution_id, json!({}))
        .await
        .iter()
        .map(|item| member(case, item, "segmentID").to_string())
        .collect();
    assert_eq!(
        all.len(),
        3,
        "case {case:?}: the run generated the network component and one per source, got {all:?}"
    );

    // Source of the filter member: `smithy_query(query="shape",
    // shape="ListNetworkMigrationCodeGenerationSegmentsFilters")` → `segmentIDs`.
    let rows: Vec<(String, Value, Vec<String>)> = vec![
        ("no filters".to_string(), json!({}), all.clone()),
        (
            "an empty filter structure".to_string(),
            json!({"filters": {}}),
            all.clone(),
        ),
        (
            "an empty segmentIDs list".to_string(),
            json!({"filters": {"segmentIDs": []}}),
            all.clone(),
        ),
        (
            "one segment named".to_string(),
            json!({"filters": {"segmentIDs": [all[1]]}}),
            vec![all[1].clone()],
        ),
        (
            "two segments named, in the other order".to_string(),
            json!({"filters": {"segmentIDs": [all[2], all[0]]}}),
            vec![all[0].clone(), all[2].clone()],
        ),
        (
            "a segment no run generated".to_string(),
            json!({"filters": {"segmentIDs": [uuid_shaped(0xfeed)]}}),
            Vec::new(),
        ),
    ];

    for (case, extra, expected) in rows {
        let case = case.as_str();
        let listed = segments(&mgn, case, &definition_id, &execution_id, extra).await;
        assert_eq!(
            listed
                .iter()
                .map(|item| member(case, item, "segmentID").to_string())
                .collect::<Vec<_>>(),
            expected,
            "case {case:?}: the filter must select exactly the named segments, in generation \
             order, got {listed:?}"
        );
    }
}

/// Following `nextToken` sees every segment exactly once, whatever page size the caller asks
/// for, and a token this service never issued is refused with the modelled 400.
#[tokio::test]
async fn the_listing_pages_without_repeating_or_dropping_segments() {
    let case = "paging";
    let mgn = Mgn::new();
    let (definition_id, execution_id) = generated_run(
        &mgn,
        case,
        "code-generation-segments-paging",
        &["VSPHERE", "NSX", "FORTIGATE_FIREWALL"],
        &["CDK_L2"],
    )
    .await;
    let all: Vec<String> = segments(&mgn, case, &definition_id, &execution_id, json!({}))
        .await
        .iter()
        .map(|item| member(case, item, "segmentID").to_string())
        .collect();
    assert_eq!(
        all.len(),
        4,
        "case {case:?}: the run generated four components, got {all:?}"
    );

    for page_size in 1..=5usize {
        let case = format!("maxResults {page_size}");
        let case = case.as_str();
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One request per page plus one: a page size that covers the selection answers no
        // token at all, so the loop cannot run away.
        for _ in 0..=all.len() {
            let mut extra = json!({"maxResults": page_size});
            if let Some(token) = token.as_deref() {
                extra["nextToken"] = json!(token);
            }
            let (status, body) =
                list_segments(&mgn, &definition_id, &execution_id, extra).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {body:?}"
            );
            let page = body["items"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
                .clone();
            assert!(
                page.len() <= page_size,
                "case {case:?}: a page must hold at most maxResults segments, got {page:?}"
            );
            seen.extend(
                page.iter()
                    .map(|item| member(case, item, "segmentID").to_string()),
            );
            token = body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: following the tokens must end, got {token:?}"
        );
        assert_eq!(
            seen, all,
            "case {case:?}: paging must see every segment exactly once, in generation order, \
             got {seen:?}"
        );
    }

    // Each published bound of the modelled `MaxResultsType` range (1..1000) is accepted: the
    // lower one is a page of one, the upper one more than the selection holds, so it answers
    // every segment at once with no token.
    for page_size in [1usize, 1000] {
        let case = format!("published bound maxResults {page_size}");
        let case = case.as_str();
        let (status, body) = list_segments(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"maxResults": page_size}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a maxResults on a published bound must be accepted, got {status} \
             with {body:?}"
        );
        let page = body["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            page.len(),
            page_size.min(all.len()),
            "case {case:?}: the page must hold as many segments as the smaller of the page \
             size and the selection, got {page:?}"
        );
        assert_eq!(
            body["nextToken"].as_str().is_some(),
            page_size < all.len(),
            "case {case:?}: a token is issued exactly when segments remain, got {:?}",
            body["nextToken"]
        );
    }

    // A value past a published bound is refused by the modelled constraint rather than
    // served as some other page size.
    for page_size in [0usize, 1001] {
        let case = format!("maxResults {page_size} past a published bound");
        let case = case.as_str();
        let (status, body) = list_segments(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"maxResults": page_size}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body:?}"
        );
    }

    // A string this service never issued is not a cursor, and neither is one another
    // listing of this service issued.
    for token in [
        "not-a-token",
        "mgn-network-migration-code-generations-whatever",
        "mgn-network-migration-code-generation-segments-00000000-0000-4000-8000-000000000000",
    ] {
        let (status, body) = list_segments(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"nextToken": token}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException"),
            "case {token:?}: an unresumable token must be refused, got {status} with {body:?}"
        );
    }
}

/// A listing that names a definition or an execution the account holds no record of is
/// refused with 404 `ResourceNotFoundException`, naming the kind and the id that was
/// missing — the execution of ANOTHER definition included, which is an execution this
/// definition does not hold.
#[tokio::test]
async fn the_listing_refuses_a_definition_or_execution_no_record_is_held_of() {
    let mgn = Mgn::new();
    let (first, first_execution) = generated_run(
        &mgn,
        "first definition",
        "code-generation-segments-a",
        &["VSPHERE"],
        &["CDK_L2"],
    )
    .await;
    let second = create_definition(
        &mgn,
        "second definition",
        "code-generation-segments-b",
        &["VSPHERE"],
    )
    .await;
    let second_execution = execution_id_of(
        "second definition",
        &staged_execution(&mgn, "second definition", &second).await,
    );

    let unknown_definition = "nmd-zzzzzzzzzzzzzzzzz";
    let unknown_execution = uuid_shaped(0xbeef);
    let rows = [
        (
            "a definition no account holds",
            unknown_definition.to_string(),
            first_execution.clone(),
            "NetworkMigrationDefinition",
            unknown_definition.to_string(),
        ),
        (
            "an execution no definition holds",
            first.clone(),
            unknown_execution.clone(),
            "NetworkMigrationExecution",
            unknown_execution.clone(),
        ),
        (
            "an execution of another definition of this account",
            first.clone(),
            second_execution.clone(),
            "NetworkMigrationExecution",
            second_execution.clone(),
        ),
    ];

    for (case, definition_id, execution_id, resource_type, resource_id) in rows {
        let (status, body) = list_segments(&mgn, &definition_id, &execution_id, json!({})).await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected a 404 ResourceNotFoundException, got {status} with {body:?}"
        );
        assert_eq!(
            body["resourceType"].as_str(),
            Some(resource_type),
            "case {case:?}: resourceType must name the missing kind, got {:?}",
            body["resourceType"]
        );
        assert_eq!(
            body["message"].as_str(),
            Some(format!("{resource_type} with Id: '{resource_id}' was not found").as_str()),
            "case {case:?}: message must name the kind and the id, got {:?}",
            body["message"]
        );
    }
}
