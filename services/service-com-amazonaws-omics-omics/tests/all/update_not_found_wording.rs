// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for how the settings UPDATES of this service word the
//! `ResourceNotFoundException` they answer when the path labels a request carries reach no
//! resource this emulator holds.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns.
//!
//! The rule under test: each refusal is the sentence this service words that operation's
//! not-found with, reproduced as fixed text with ONLY the request's path labels filled in —
//! never a label the request did not carry, never the operation's own name, and never a
//! rewording of the service's text. The two updates addressed here word it in the plain
//! `<kind> <label> not found` form:
//!
//! * `UpdateRunCache` (`POST /runCache/{id}`, success 202) answers `Run cache <id> not
//!   found`, while the cache's own readers (`GetRunCache`, `DeleteRunCache`) keep their own
//!   wording for the same condition — so the sentence belongs to the operation, not to the
//!   resource kind alone;
//! * `UpdateWorkflowVersion` (`POST /workflow/{workflowId}/version/{versionName}`, success
//!   202) answers `Workflow <workflowId> version <versionName> not found`, the wording it
//!   shares with `DeleteWorkflowVersion`, the other operation that WRITES a version through
//!   that pair, while `GetWorkflowVersion` words the same condition its own way.
//!
//! Source for the bindings and the modelled 404:
//! `smithy_query(query="operation",operation="UpdateRunCache,UpdateWorkflowVersion")`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{call, create_workflow, created_id, emulator, error_code};

/// The published width of the modelled `RunCacheId` and `WorkflowId` (`@length(1..18)`,
/// `^[0-9]+$`), so each row presents a label the centralized constraint walk admits and the
/// handler really answers for, and the row one past the top can be asserted to be refused
/// before the lookup.
/// Source: `smithy_query(query="shape",shape="RunCacheId,WorkflowId")`.
const NUMERIC_ID_WIDTH: (usize, usize) = (1, 18);

/// The published width of the modelled `WorkflowVersionName` (`@length(1..64)`,
/// `^[A-Za-z0-9][A-Za-z0-9\-\._]*$`), for the same reason.
/// Source: `smithy_query(query="shape",shape="WorkflowVersionName")`.
const VERSION_NAME_WIDTH: (usize, usize) = (1, 64);

/// `POST /runCache/{id}` — the modelled `UpdateRunCache` binding.
async fn update_cache(router: &MultiServiceRouter, id: &str, body: &Value) -> (u16, Value) {
    call(router, "POST", &format!("/runCache/{id}"), Some(body)).await
}

/// `GET /runCache/{id}`.
async fn get_cache(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "GET", &format!("/runCache/{id}"), None).await
}

/// `DELETE /runCache/{id}`.
async fn delete_cache(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "DELETE", &format!("/runCache/{id}"), None).await
}

/// `POST /workflow/{workflowId}/version/{versionName}` — the modelled
/// `UpdateWorkflowVersion` binding.
async fn update_version(
    router: &MultiServiceRouter,
    workflow_id: &str,
    version_name: &str,
    body: &Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/workflow/{workflow_id}/version/{version_name}"),
        Some(body),
    )
    .await
}

/// `GET /workflow/{workflowId}/version/{versionName}`.
async fn get_version(
    router: &MultiServiceRouter,
    workflow_id: &str,
    version_name: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/workflow/{workflow_id}/version/{version_name}"),
        None,
    )
    .await
}

/// `DELETE /workflow/{workflowId}/version/{versionName}`.
async fn delete_version(
    router: &MultiServiceRouter,
    workflow_id: &str,
    version_name: &str,
) -> (u16, Value) {
    call(
        router,
        "DELETE",
        &format!("/workflow/{workflow_id}/version/{version_name}"),
        None,
    )
    .await
}

/// Assert one refusal: the modelled status, the modelled error shape, and the message
/// verbatim.
fn assert_not_found(case: &str, expected_message: &str, answer: (u16, Value)) {
    let (status, body) = answer;
    assert_eq!(
        status, 404,
        "case {case:?}: expected HTTP 404, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {body:?}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(expected_message),
        "case {case:?}: expected the message {expected_message:?}, got {body:?}"
    );
}

/// Assert `id` is one the modelled `^[0-9]+$` ids of this API admit, so the row reaches the
/// handler's lookup rather than being refused by the constraint walk.
fn assert_modelled_numeric_id(case: &str, id: &str) {
    let (min, max) = NUMERIC_ID_WIDTH;
    assert!(
        id.len() >= min && id.len() <= max && id.bytes().all(|byte| byte.is_ascii_digit()),
        "case {case:?}: expected a {min}..{max} digit decimal id, got {id:?}"
    );
}

/// A run cache to keep, so every refusal below is about the label the request named and not
/// about an empty store.
async fn cache_to_keep(router: &MultiServiceRouter, request_id: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        "/runCache",
        Some(&json!({
            "requestId": request_id,
            "cacheS3Location": "s3://omics-emulator-cache/kept/",
        })),
    )
    .await;
    created_id(request_id, status, &body)
}

#[tokio::test]
async fn update_run_cache_words_an_id_no_cache_holds_as_the_service_does() {
    let router = emulator();
    let minted = cache_to_keep(&router, "update-not-found-wording").await;
    let next: u64 = minted.parse::<u64>().expect("a minted id is a number") + 1;

    // The rows differ along what makes an id one no cache carries: its value, its width at
    // each published bound of the modelled `RunCacheId`, and how a `^[0-9]+$` id is spelled.
    let ids = [
        ("the narrowest id the model admits", "1".to_string()),
        (
            "the widest id the model admits",
            "9".repeat(NUMERIC_ID_WIDTH.1),
        ),
        (
            "the id one past the cache this suite kept",
            next.to_string(),
        ),
        (
            "that same unminted id spelled with leading zeros",
            format!("000{next}"),
        ),
        ("an id this emulator has not minted", "424242".to_string()),
    ];
    // The settings a row asks to change: the sentence states the id and nothing else of the
    // request, so which members the body carried never enters it.
    // Source: the `name`, `description` and `cacheBehavior` members of `UpdateRunCacheRequest`.
    let updates = [
        ("a name", json!({ "name": "nobody" })),
        ("a description", json!({ "description": "nobody" })),
        (
            "every settable member",
            json!({
                "name": "nobody",
                "description": "nobody",
                "cacheBehavior": "CACHE_ALWAYS",
            }),
        ),
    ];

    for (row, id) in &ids {
        assert_modelled_numeric_id(row, id);
        let expected = format!("Run cache {id} not found");
        for (settings, body) in &updates {
            let case = format!("{row}, updating {settings}");
            assert_not_found(&case, &expected, update_cache(&router, id, body).await);
        }

        // The same id through the cache's own readers: those operations word this condition
        // their own way, so the update's sentence is the update's and not one form the whole
        // resource kind is reported by.
        let reader_sentence = format!("Run Cache {id} was not found");
        assert_not_found(
            &format!("{row} on GetRunCache"),
            &reader_sentence,
            get_cache(&router, id).await,
        );
        assert_not_found(
            &format!("{row} on DeleteRunCache"),
            &reader_sentence,
            delete_cache(&router, id).await,
        );
    }

    // An id one digit past the modelled width never reaches a lookup: the constraint walk
    // refuses it as the modelled 400, so the not-found sentence is not its answer.
    let too_wide = "9".repeat(NUMERIC_ID_WIDTH.1 + 1);
    let (status, body) = update_cache(&router, &too_wide, &json!({ "name": "nobody" })).await;
    assert_eq!(
        status, 400,
        "case {too_wide:?}: an id wider than the model admits must be the modelled 400, \
         got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case {too_wide:?}: expected ValidationException, got {body:?}"
    );

    // The cache this suite really kept is still updated and still read back, so the wording
    // above answers an UNRESOLVED id and not every id.
    let (status, body) = update_cache(&router, &minted, &json!({ "name": "kept" })).await;
    assert_eq!(
        status, 202,
        "the kept cache must still accept an update, got {status} with {body:?}"
    );
    let (status, body) = get_cache(&router, &minted).await;
    assert_eq!(
        status, 200,
        "the kept cache must still be served, got {body:?}"
    );
    assert_eq!(
        body.get("name").and_then(Value::as_str),
        Some("kept"),
        "GetRunCache must report the name the update wrote, got {body:?}"
    );
}

#[tokio::test]
async fn update_workflow_version_words_an_unresolved_pair_as_the_service_does() {
    let router = emulator();
    let (status, body) = create_workflow(&router, &json!({ "requestId": "wf-update-wording" })).await;
    let workflow_id = created_id("a workflow to keep", status, &body);
    let (status, body) = call(
        &router,
        "POST",
        &format!("/workflow/{workflow_id}/version"),
        Some(&json!({
            "versionName": "present",
            "requestId": "version-update-wording",
            "definitionUri": "s3://omics-emulator-bucket/version.zip",
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "the one real version must exist, got {status} with {body:?}"
    );

    // The rows differ along which half of the pair fails to resolve and along the shape of
    // the label that does not: a name the workflow does not hold (plain, dotted, the widest
    // the model admits, and the held name in another case, since a version name identifies
    // a version exactly), and a workflow id no workflow carries at each published bound.
    let widest_name = format!("v{}", "9".repeat(VERSION_NAME_WIDTH.1 - 1));
    let rows = [
        ("an unheld name", workflow_id.clone(), "nope".to_string()),
        (
            "an unheld dotted name",
            workflow_id.clone(),
            "1.0.0".to_string(),
        ),
        (
            "an unheld name at the widest the model admits",
            workflow_id.clone(),
            widest_name.clone(),
        ),
        (
            "the held name in another case",
            workflow_id.clone(),
            "PRESENT".to_string(),
        ),
        (
            "the narrowest workflow id the model admits",
            "1".to_string(),
            "present".to_string(),
        ),
        (
            "the widest workflow id the model admits",
            "9".repeat(NUMERIC_ID_WIDTH.1),
            "present".to_string(),
        ),
        (
            "a workflow id this emulator has not minted",
            "424242".to_string(),
            "nope".to_string(),
        ),
    ];

    for (row, workflow, name) in &rows {
        assert_modelled_numeric_id(row, workflow);
        assert!(
            name.len() >= VERSION_NAME_WIDTH.0 && name.len() <= VERSION_NAME_WIDTH.1,
            "case {row:?}: expected a {}..{} character version name, got {name:?}",
            VERSION_NAME_WIDTH.0,
            VERSION_NAME_WIDTH.1
        );
        let expected = format!("Workflow {workflow} version {name} not found");
        assert_not_found(
            &format!("{row} on UpdateWorkflowVersion"),
            &expected,
            update_version(&router, workflow, name, &json!({ "description": "nobody" })).await,
        );
        // The other operation that writes a version through the same pair words it the same
        // way, and the read words it its own way.
        assert_not_found(
            &format!("{row} on GetWorkflowVersion"),
            &format!("Workflow {workflow} with version name {name} not found"),
            get_version(&router, workflow, name).await,
        );
        assert_not_found(
            &format!("{row} on DeleteWorkflowVersion"),
            &expected,
            delete_version(&router, workflow, name).await,
        );
    }

    // A version name one character past the modelled width never reaches a lookup.
    let too_wide = format!("v{}", "9".repeat(VERSION_NAME_WIDTH.1));
    let (status, body) = update_version(
        &router,
        &workflow_id,
        &too_wide,
        &json!({ "description": "nobody" }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {too_wide:?}: a versionName wider than the model admits must be the modelled \
         400, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case {too_wide:?}: expected ValidationException, got {body:?}"
    );

    // The version this suite really created is still updated and still read back.
    let (status, body) = update_version(
        &router,
        &workflow_id,
        "present",
        &json!({ "description": "kept" }),
    )
    .await;
    assert_eq!(
        status, 202,
        "the real version must still accept an update, got {status} with {body:?}"
    );
    let (status, body) = get_version(&router, &workflow_id, "present").await;
    assert_eq!(
        status, 200,
        "the real version must still be served, got {body:?}"
    );
    assert_eq!(
        body.get("description").and_then(Value::as_str),
        Some("kept"),
        "GetWorkflowVersion must report the description the update wrote, got {body:?}"
    );
}
