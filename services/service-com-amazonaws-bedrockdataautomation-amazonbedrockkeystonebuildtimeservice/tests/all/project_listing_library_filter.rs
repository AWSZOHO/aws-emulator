// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of how `ListDataAutomationProjects` RESOLVES the library its
//! `libraryFilter` names.
//!
//! THE RULE under test: a listing filter that names a resource of this service by ARN is a
//! reference to that resource, resolved against what the store holds as of the call — so
//! when the listing models `ResourceNotFoundException` and the store holds no such resource,
//! the call is refused with that modelled 404 and the service's fixed sentence for the
//! resource kind, never answered as a page the filter narrowed to nothing. A caller that
//! mistypes a `libraryArn`, or names one whose delete has settled, is told the reference is
//! not there, exactly as the sibling `blueprintFilter` of the same operation and the
//! `projectFilter` of `ListBlueprints` already are.
//!
//! The suites are TABLE-driven along what the rule generalises over: the ARN's account
//! field, its partition, the length of its resource id at both published bounds
//! of the modelled `@pattern`, and how the library the ARN names stands with the store (never
//! minted, held, its delete in flight, its delete settled). An ARN whose Region label is not
//! the one the request is signed for says nothing about the store: this endpoint does not
//! admit it at all, so it is refused on the input (`state::library_arn`), which a row below
//! pins too. Nothing here asserts on elapsed
//! time: the one case that waits for a settling polls the CONDITION under a deadline far
//! larger than the span, and the in-flight case is STAGED rather than raced.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state::ComAmazonawsBedrockdataautomationAmazonbedrockkeystonebuildtimeserviceState as ServiceState;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, error_code, string_at};

/// The Region every case signs for.
const REGION: &str = "us-east-1";

/// How long a case is willing to wait for the removal an accepted delete owes, and how often
/// it looks again. The deadline is far larger than the service's deletion span, so a loaded
/// host cannot fail a case a fast one passes; what is asserted is the CONDITION, never the
/// time it took.
const SETTLING_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// A SigV4 `Authorization` header for this service's signing name (`bedrock`, per
/// `OPERATIONS.md`).
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/bedrock/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// The emulator under test, with a handle on the shared engine so one case can STAGE a
/// library whose delete is still in flight instead of racing the clock for it.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header("authorization", authorization())
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let decoded = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, decoded)
}

/// `ListDataAutomationProjects`, per its modelled `@http`
/// `{method: POST, uri: /data-automation-projects/, code: 200}`.
async fn list_projects(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/data-automation-projects/", body).await
}

/// One library's path, as every operation of the library's own URI space binds it.
fn library_uri(arn: &str) -> String {
    format!("/data-automation-libraries/{}/", encode_label(arn))
}

/// `CreateDataAutomationLibrary` -> the `libraryArn` it minted.
async fn create_library(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, payload) = call(
        router,
        "PUT",
        "/data-automation-libraries/",
        &json!({ "libraryName": name }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateDataAutomationLibrary 201, got {status} with {payload:?}"
    );
    string_at(&payload, "libraryArn", case)
}

/// `CreateDataAutomationProject` -> the `projectArn` it minted, referencing `libraries`.
async fn create_project(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    libraries: &[&str],
) -> String {
    let mut body = json!({
        "projectName": name,
        "standardOutputConfiguration": {},
    });
    if !libraries.is_empty() {
        let items: Vec<Value> = libraries
            .iter()
            .map(|arn| json!({"libraryArn": arn}))
            .collect();
        body["dataAutomationLibraryConfiguration"] = json!({"libraries": items});
    }
    let (status, payload) = call(router, "PUT", "/data-automation-projects/", &body).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected CreateDataAutomationProject 201, got {status} with {payload:?}"
    );
    string_at(&payload, "projectArn", case)
}

/// The `projectArn`s of one answered page.
fn arns_of(payload: &Value, case: &str) -> Vec<String> {
    payload
        .get("projects")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the listing carried no projects member: {payload:?}")
        })
        .iter()
        .map(|summary| string_at(summary, "projectArn", case))
        .collect()
}

/// Assert that one listing was refused the way an unresolvable library reference is.
fn assert_library_not_found(case: &str, status: u16, payload: &Value) {
    assert_eq!(
        status, 404,
        "case {case:?}: a filter naming a library that is not there must be HTTP 404, got \
         {status} with {payload:?}"
    );
    assert_eq!(
        error_code(payload),
        "ResourceNotFoundException",
        "case {case:?}: expected a ResourceNotFoundException, got {payload:?}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(state::LIBRARY_ARN_NOT_FOUND_MESSAGE),
        "case {case:?}: expected {:?}, got {payload:?}",
        state::LIBRARY_ARN_NOT_FOUND_MESSAGE
    );
    assert!(
        payload.get("projects").is_none(),
        "case {case:?}: the refusal must not carry a page: {payload:?}"
    );
}

/// Assert that one listing was refused the way an ARN of another Region is: on the INPUT,
/// before any lookup (`state::library_arn`).
fn assert_wrong_region(case: &str, status: u16, payload: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: a filter naming another Region's library must be HTTP 400, got \
         {status} with {payload:?}"
    );
    assert_eq!(
        error_code(payload),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {payload:?}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(state::library_arn::WRONG_REGION_MESSAGE),
        "case {case:?}: expected {:?}, got {payload:?}",
        state::library_arn::WRONG_REGION_MESSAGE
    );
    assert!(
        payload.get("projects").is_none(),
        "case {case:?}: the refusal must not carry a page: {payload:?}"
    );
}

/// RULE: a `libraryFilter` whose `libraryArn` names no library of this store is refused with
/// the modelled 404 and the service's fixed sentence — whatever well-formed value it is.
#[tokio::test]
async fn a_library_filter_naming_no_library_of_this_store_is_refused() {
    let (router, _engine) = emulator();

    // A project the listing would otherwise report, so a refusal is not mistaken for an
    // empty store, and a library that IS there, so the refusals below are about the ARN they
    // name and not about the filter member as such.
    let held = create_library(&router, "the fixture", "filter_fixture_library").await;
    let project = create_project(&router, "the fixture", "filter_fixture", &[&held]).await;

    // The rows span the modelled `DataAutomationLibraryArn` `@pattern`
    // `^arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:[a-zA-Z0-9-]*:[0-9]{12}:data-automation-library/[a-zA-Z0-9-]{12,36}$`
    // (source: `smithy_query(shape="DataAutomationLibraryFilter")`): this account's field and
    // another account's, two partitions the pattern admits, and a resource id at each
    // published bound of `{12,36}` — none of them minted by any create. Every row names the
    // Region the request is signed for, because that is the only ARN whose answer is about
    // the store at all; one of another Region follows below.
    let unminted = [
        (
            "this-region",
            "arn:aws:bedrock:us-east-1:123456789012:data-automation-library/000000000000",
        ),
        (
            "another-account",
            "arn:aws:bedrock:us-east-1:210987654321:data-automation-library/000000000000",
        ),
        (
            "another-partition",
            "arn:aws-cn:bedrock:us-east-1:123456789012:data-automation-library/000000000000",
        ),
        (
            "shortest-id",
            "arn:aws:bedrock:us-east-1:123456789012:data-automation-library/abcdefabcdef",
        ),
        (
            "longest-id",
            "arn:aws:bedrock:us-east-1:123456789012:data-automation-library/\
             abcdefabcdef-abcdefabcdef-abcdefabcd",
        ),
    ];

    for (case, arn) in unminted {
        let (status, payload) =
            list_projects(&router, &json!({"libraryFilter": {"libraryArn": arn}})).await;
        assert_library_not_found(case, status, &payload);
    }

    // An ARN the same pattern admits but whose Region label is not the one the request is
    // signed for addresses nothing this endpoint can serve, which is decided on the INPUT: it
    // draws the modelled 400 rather than the store's 404, exactly as it does on every other
    // operation handed a `libraryArn` (`library_arn_region_admission`).
    let another_region = [
        (
            "another-region",
            "arn:aws:bedrock:eu-west-2:123456789012:data-automation-library/000000000000",
        ),
        (
            "another-region, another partition",
            "arn:aws-cn:bedrock:cn-north-1:123456789012:data-automation-library/000000000000",
        ),
    ];
    for (case, arn) in another_region {
        let (status, payload) =
            list_projects(&router, &json!({"libraryFilter": {"libraryArn": arn}})).await;
        assert_wrong_region(case, status, &payload);
    }

    // The library this store DOES hold is the contrast: the same filter member, resolved,
    // narrows the listing to the project that references it.
    let (status, payload) = list_projects(&router, &json!({"libraryFilter": {"libraryArn": held}}))
        .await;
    assert_eq!(
        status, 200,
        "case \"a held library\": expected HTTP 200, got {status} with {payload:?}"
    );
    assert_eq!(
        arns_of(&payload, "a held library"),
        vec![project],
        "case \"a held library\": the resolved filter must narrow to the referring project, \
         got {payload:?}"
    );
}

/// RULE: the reference is resolved AS OF THE CALL — a library whose delete is still in flight
/// is there and only narrows the listing, and from the instant its removal falls due the same
/// filter is the modelled 404.
#[tokio::test]
async fn a_library_filter_follows_the_libraries_lifecycle() {
    let (router, engine) = emulator();

    let staged = create_library(&router, "the in-flight delete", "filter_deleting_library").await;
    let released = create_library(&router, "the settled delete", "filter_released_library").await;

    // A filter naming either library resolves while both are held.
    for (case, arn) in [("the in-flight delete", &staged), ("the settled delete", &released)] {
        let (status, payload) =
            list_projects(&router, &json!({"libraryFilter": {"libraryArn": arn}})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a held library must resolve, got {status} with {payload:?}"
        );
        assert!(
            arns_of(&payload, case).is_empty(),
            "case {case:?}: no project references it, so the page must be empty: {payload:?}"
        );
    }

    // A library whose delete has been accepted but whose removal is not due yet. The due
    // instant is written straight into the store, far out of reach, so what the case tests is
    // the in-flight state itself rather than how fast the host gets through a request: this
    // is exactly the state an accepted delete leaves — which the read below confirms, by
    // reporting the non-terminal status for it.
    {
        let store = engine.state::<ServiceState>();
        let mut held = store.lock();
        let record = held
            .libraries
            .get_mut(&staged)
            .expect("case \"the in-flight delete\": the created library must be held");
        record.deletion_due = Some(SystemTime::now() + SETTLING_DEADLINE * 60);
    }
    let (status, read) = call(&router, "POST", &library_uri(&staged), &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"the in-flight delete\": a library whose removal is not due is still read, got \
         {status} with {read:?}"
    );
    let library = read.get("library").unwrap_or_else(|| {
        panic!("case \"the in-flight delete\": the read carried no library: {read:?}")
    });
    assert_eq!(
        string_at(library, "status", "the in-flight delete"),
        state::library_deletion::LIBRARY_DELETING,
        "case \"the in-flight delete\": the staged state must be the one a delete leaves, got \
         {library:?}"
    );
    let (status, payload) =
        list_projects(&router, &json!({"libraryFilter": {"libraryArn": staged}})).await;
    assert_eq!(
        status, 200,
        "case \"the in-flight delete\": a library whose delete has not settled is still there, \
         got {status} with {payload:?}"
    );
    assert!(
        arns_of(&payload, "the in-flight delete").is_empty(),
        "case \"the in-flight delete\": the page must be empty, got {payload:?}"
    );

    // The other library's delete is left to settle on its own: the case polls for the
    // condition — the read's 404 — and only then asserts what the filter answers.
    let (status, payload) = call(&router, "DELETE", &library_uri(&released), &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"the settled delete\": expected DeleteDataAutomationLibrary 200, got {status} \
         with {payload:?}"
    );
    let deadline = Instant::now() + SETTLING_DEADLINE;
    loop {
        let (status, payload) = call(&router, "POST", &library_uri(&released), &json!({})).await;
        if status == 404 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case \"the settled delete\": the removal never settled; the last read answered \
             {status} with {payload:?}"
        );
        std::thread::sleep(LOOK_AGAIN_AFTER);
    }

    let (status, payload) =
        list_projects(&router, &json!({"libraryFilter": {"libraryArn": released}})).await;
    assert_library_not_found("the settled delete", status, &payload);
}
