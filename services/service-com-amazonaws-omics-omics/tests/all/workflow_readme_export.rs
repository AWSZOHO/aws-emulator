// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the README content of a workflow and of its versions: what the
//! write operations hand this service, and what a read's README export then serves.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what
//! a signed AWS SDK request observes, including the fetch of the address a read reports, which
//! is dispatched at the router exactly as a caller following that URL reaches it. The HTTP
//! harness is the one `private_workflow_runs` owns.
//!
//! The rule under test: the README content a write operation names (`readmeMarkdown` on
//! `CreateWorkflow`, `UpdateWorkflow`, `CreateWorkflowVersion` and `UpdateWorkflowVersion`) is
//! held on the one record it was given for, and a read of that record asking for the README
//! export reports the address this emulator serves that very content at; a write that names no
//! README content leaves what the record held, and a record given none reports no address at
//! all.
//!
//! Asserted over the class rather than over one request:
//!
//! * one table of README contents, whose rows vary the markdown's length, line count,
//!   punctuation and script, and which write operation supplied it;
//! * every writer of a record is read back through that record's own reader, and the content
//!   through the address that reader reported;
//! * successive updates accumulate: the address serves the content the last write naming it
//!   carried, and an update silent about the README changes nothing about it;
//! * an address whose record holds no README content is the object-store 404 the address's own
//!   form implies, and a method other than a read of it is refused as that method.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    assert_absent, call, create_workflow, created_id, emulator, error_code,
};

/// The media type the modelled `ReadmeMarkdown` shape declares
/// (`smithy_query(query="shape",shape="ReadmeMarkdown")` -> `mediaType: text/markdown`), and
/// so the one a fetch of the content is labelled with.
const README_MEDIA_TYPE: &str = "text/markdown";

/// One README content a write may carry.
struct Content {
    case: &'static str,
    markdown: &'static str,
}

/// The README contents every table below spans: the markdown's length, its line count, the
/// punctuation and symbols it carries and the script it is written in all vary, because the
/// rule is about holding and serving the content rather than about any shape of it.
const CONTENTS: &[Content] = &[
    Content {
        case: "one line",
        markdown: "# Emulated workflow",
    },
    Content {
        case: "several lines with markdown structure",
        markdown: "# Title\n\n## Usage\n\n```bash\naws omics start-run --workflow-id 1\n```\n\n\
                   * a bullet\n* another\n",
    },
    Content {
        case: "punctuation and symbols",
        markdown: "Inputs: `sample.fastq.gz` (<= 100%) — see [docs](https://example.test/a?b=c)",
    },
    Content {
        case: "non-latin script",
        markdown: "# ワークフロー\n\nこのワークフローはテスト用です。\n",
    },
    Content {
        case: "a single character",
        markdown: "x",
    },
];

/// `POST /workflow/{id}` — the modelled `UpdateWorkflow` binding.
async fn update_workflow(router: &MultiServiceRouter, id: &str, body: &Value) -> (u16, Value) {
    call(router, "POST", &format!("/workflow/{id}"), Some(body)).await
}

/// `GET /workflow/{id}?export=README`.
async fn get_workflow_exporting_readme(
    router: &MultiServiceRouter,
    id: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/workflow/{id}?export=README"),
        None,
    )
    .await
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

/// `GET /workflow/{workflowId}/version/{versionName}?export=README`.
async fn get_version_exporting_readme(
    router: &MultiServiceRouter,
    workflow_id: &str,
    version_name: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/workflow/{workflow_id}/version/{version_name}?export=README"),
        None,
    )
    .await
}

/// The `readme` address a read reported, after asserting the read succeeded and that the
/// address is a presigned URL rather than bare text.
fn reported_address(case: &str, status: u16, body: &Value) -> String {
    assert_eq!(status, 200, "case {case:?}: expected 200, got {body:?}");
    let address = body
        .get("readme")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a readme address, got {body:?}"))
        .to_string();
    assert!(
        address.starts_with("http"),
        "case {case:?}: expected an address a caller can follow, got {address:?}"
    );
    assert!(
        address.contains("X-Amz-Signature"),
        "case {case:?}: expected a presigned address, got {address:?}"
    );
    address
}

/// The request line a caller following `url` sends: everything from the path on, so the
/// address is fetched exactly as it was minted — its query, and the SigV4 credential in it
/// the router routes the fetch by, included.
fn request_target(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    match after_scheme.find('/') {
        Some(at) => after_scheme[at..].to_string(),
        None => "/".to_string(),
    }
}

/// One fetch of an address a read reported: its status, its `content-type` and its body.
///
/// No `Authorization` header: a presigned URL carries its SigV4 credential in the QUERY, which
/// is the signal the router routes such a fetch by, so this is the request a caller following
/// the address actually makes.
async fn fetch(
    router: &MultiServiceRouter,
    method: &str,
    url: &str,
) -> (u16, String, Vec<u8>) {
    let request = ::http::Request::builder()
        .method(method)
        .uri(request_target(url))
        .header("host", "omics.us-east-1.amazonaws.com")
        .body(bytes::Bytes::new())
        .expect("a well-formed fetch of the reported address");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    (status, media_type, response.into_body().to_vec())
}

/// Assert the address serves exactly `markdown`, under the media type the content's modelled
/// shape declares.
async fn assert_serves(router: &MultiServiceRouter, case: &str, url: &str, markdown: &str) {
    let (status, media_type, body) = fetch(router, "GET", url).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the address to serve the content, got {status} with {:?}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(
        media_type, README_MEDIA_TYPE,
        "case {case:?}: expected the content labelled {README_MEDIA_TYPE}, got {media_type:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&body),
        markdown,
        "case {case:?}: expected the content last written, got {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// The error body a refused fetch of an address carries, parsed.
fn fetch_error(case: &str, body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: expected an error document, got {:?} ({error})",
            String::from_utf8_lossy(body)
        )
    })
}

#[tokio::test]
async fn a_created_workflows_readme_is_served_at_the_address_its_read_reports() {
    let router = emulator();
    for (index, content) in CONTENTS.iter().enumerate() {
        let (status, body) = create_workflow(
            &router,
            &json!({
                "requestId": format!("create-readme-{index}"),
                "name": format!("readme-{index}"),
                "readmeMarkdown": content.markdown,
            }),
        )
        .await;
        let workflow_id = created_id(content.case, status, &body);

        // A read that asks for no export reports no address: the export is what asks for one.
        let (status, body) = call(&router, "GET", &format!("/workflow/{workflow_id}"), None).await;
        assert_eq!(status, 200, "case {:?}: expected 200, got {body:?}", content.case);
        assert_absent(content.case, &["readme"], &body);

        let (status, body) = get_workflow_exporting_readme(&router, &workflow_id).await;
        let address = reported_address(content.case, status, &body);
        assert_serves(&router, content.case, &address, content.markdown).await;
    }
}

#[tokio::test]
async fn an_update_writes_the_readme_content_through_and_leaves_it_when_silent() {
    let router = emulator();
    for (index, content) in CONTENTS.iter().enumerate() {
        // The workflow starts with no README content at all, so what the address serves can
        // only be what the UPDATE wrote.
        let (status, body) = create_workflow(
            &router,
            &json!({ "requestId": format!("update-readme-{index}") }),
        )
        .await;
        let workflow_id = created_id(content.case, status, &body);

        let (status, body) = update_workflow(
            &router,
            &workflow_id,
            &json!({ "readmeMarkdown": content.markdown }),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {:?}: expected the update accepted, got {body:?}",
            content.case
        );
        let (status, body) = get_workflow_exporting_readme(&router, &workflow_id).await;
        let address = reported_address(content.case, status, &body);
        assert_serves(&router, content.case, &address, content.markdown).await;

        // An update that says nothing about the README is not an instruction to drop it.
        let (status, body) = update_workflow(
            &router,
            &workflow_id,
            &json!({ "description": "left alone" }),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {:?}: expected the second update accepted, got {body:?}",
            content.case
        );
        let (status, body) = get_workflow_exporting_readme(&router, &workflow_id).await;
        let address = reported_address(content.case, status, &body);
        assert_serves(&router, content.case, &address, content.markdown).await;

        // And the content a later update DOES name replaces it, at the same address.
        let replacement = format!("{}\n\nrevised\n", content.markdown);
        let (status, body) = update_workflow(
            &router,
            &workflow_id,
            &json!({ "readmeMarkdown": replacement }),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {:?}: expected the third update accepted, got {body:?}",
            content.case
        );
        let (status, body) = get_workflow_exporting_readme(&router, &workflow_id).await;
        let address = reported_address(content.case, status, &body);
        assert_serves(&router, content.case, &address, &replacement).await;
    }
}

#[tokio::test]
async fn a_version_holds_and_serves_its_own_readme_content() {
    let router = emulator();
    let (status, body) = create_workflow(
        &router,
        &json!({
            "requestId": "version-readme",
            "readmeMarkdown": "# the workflow's own README",
        }),
    )
    .await;
    let workflow_id = created_id("version readme", status, &body);

    for (index, content) in CONTENTS.iter().enumerate() {
        let version_name = format!("v{index}");
        let (status, body) = create_version(
            &router,
            &workflow_id,
            &json!({
                "versionName": version_name,
                "requestId": format!("version-readme-{index}"),
                "readmeMarkdown": content.markdown,
                // A version create names one of the definition sources the service requires;
                // this suite is about the README it carries beside it.
                "definitionUri": "s3://omics-emulator-bucket/version.zip",
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {:?}: expected the version created, got {body:?}",
            content.case
        );

        let (status, body) =
            get_version_exporting_readme(&router, &workflow_id, &version_name).await;
        let address = reported_address(content.case, status, &body);
        assert_serves(&router, content.case, &address, content.markdown).await;

        // The version's README is its own: the workflow's address keeps serving the
        // workflow's content, which a version create carries nothing into.
        let (status, body) = get_workflow_exporting_readme(&router, &workflow_id).await;
        let workflow_address = reported_address(content.case, status, &body);
        assert_ne!(
            workflow_address, address,
            "case {:?}: expected the version's README at an address of its own",
            content.case
        );
        assert_serves(
            &router,
            content.case,
            &workflow_address,
            "# the workflow's own README",
        )
        .await;

        // And an update of the version writes its README content through, as the workflow's
        // own update does.
        let revised = format!("{}\n\nversion revised\n", content.markdown);
        let (status, body) = update_version(
            &router,
            &workflow_id,
            &version_name,
            &json!({ "readmeMarkdown": revised }),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {:?}: expected the version update accepted, got {body:?}",
            content.case
        );
        let (status, body) =
            get_version_exporting_readme(&router, &workflow_id, &version_name).await;
        let address = reported_address(content.case, status, &body);
        assert_serves(&router, content.case, &address, &revised).await;
    }
}

#[tokio::test]
async fn readme_content_past_the_published_maximum_is_refused() {
    // The published bound on a README's content, from the `readmeUri` member's own
    // documentation on `CreateWorkflow`: "The max README content length is 500 KiB."
    const MAX_README_BYTES: usize = 500 * 1024;

    let router = emulator();
    // Both sides of the published bound: the longest content it admits, and one byte past it.
    let rows: &[(&str, usize, bool)] = &[
        ("one byte", 1, true),
        ("at the maximum", MAX_README_BYTES, true),
        ("one byte past the maximum", MAX_README_BYTES + 1, false),
    ];
    for (index, (case, length, admitted)) in rows.iter().enumerate() {
        let markdown = "a".repeat(*length);
        let (status, body) = create_workflow(
            &router,
            &json!({
                "requestId": format!("bound-create-{index}"),
                "readmeMarkdown": markdown,
            }),
        )
        .await;
        if *admitted {
            let workflow_id = created_id(case, status, &body);
            let (status, body) = get_workflow_exporting_readme(&router, &workflow_id).await;
            let address = reported_address(case, status, &body);
            assert_serves(&router, case, &address, &markdown).await;
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create refused, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body:?}"
        );
    }

    // And an update past the bound is refused too, leaving the content the record held.
    let (status, body) = create_workflow(
        &router,
        &json!({ "requestId": "bound-update", "readmeMarkdown": "# held" }),
    )
    .await;
    let workflow_id = created_id("bound update", status, &body);
    let (status, body) = update_workflow(
        &router,
        &workflow_id,
        &json!({ "readmeMarkdown": "a".repeat(MAX_README_BYTES + 1) }),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected an update past the bound refused, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "expected ValidationException, got {body:?}"
    );
    let (status, body) = get_workflow_exporting_readme(&router, &workflow_id).await;
    let address = reported_address("bound update", status, &body);
    assert_serves(&router, "bound update", &address, "# held").await;
}

#[tokio::test]
async fn an_address_whose_record_holds_no_readme_content_serves_nothing() {
    let router = emulator();
    let (status, body) = create_workflow(
        &router,
        &json!({ "requestId": "gone", "readmeMarkdown": "# held for now" }),
    )
    .await;
    let workflow_id = created_id("gone", status, &body);
    let (status, body) = get_workflow_exporting_readme(&router, &workflow_id).await;
    let address = reported_address("gone", status, &body);
    assert_serves(&router, "gone", &address, "# held for now").await;

    // A method other than a read of the content is refused as the method it is, before any
    // record is looked at.
    for method in ["PUT", "DELETE", "POST"] {
        let (status, _, body) = fetch(&router, method, &address).await;
        assert_eq!(
            status, 405,
            "case {method:?}: expected the method refused, got {status} with {:?}",
            String::from_utf8_lossy(&body)
        );
        assert_eq!(
            error_code(&fetch_error(method, &body)),
            "MethodNotAllowed",
            "case {method:?}: expected MethodNotAllowed, got {:?}",
            String::from_utf8_lossy(&body)
        );
    }

    // A `HEAD` reports the content's media type without the content itself.
    let (status, media_type, body) = fetch(&router, "HEAD", &address).await;
    assert_eq!(status, 200, "expected a HEAD of the address to answer 200");
    assert_eq!(
        media_type, README_MEDIA_TYPE,
        "expected a HEAD labelled {README_MEDIA_TYPE}, got {media_type:?}"
    );
    assert!(
        body.is_empty(),
        "expected a HEAD to carry no content, got {:?}",
        String::from_utf8_lossy(&body)
    );

    // Once the record is gone, so is the content: the address serves nothing rather than the
    // README of whatever workflow the id is next minted for.
    let (status, body) = call(
        &router,
        "DELETE",
        &format!("/workflow/{workflow_id}"),
        None,
    )
    .await;
    assert_eq!(status, 202, "expected the workflow deleted, got {body:?}");
    let (status, _, body) = fetch(&router, "GET", &address).await;
    assert_eq!(
        status, 404,
        "expected the address of a deleted workflow to serve nothing, got {status} with {:?}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(
        error_code(&fetch_error("deleted workflow", &body)),
        "NoSuchKey",
        "expected NoSuchKey, got {:?}",
        String::from_utf8_lossy(&body)
    );

    // And an address naming a record this store never held is the same answer, whatever the
    // address names: an id no workflow carries, a version no workflow holds, and an id that
    // is not one this service mints at all.
    let rows: &[(&str, String)] = &[
        (
            "an id no workflow carries",
            request_target(&address).replace(&workflow_id, "9999999"),
        ),
        (
            "a version no workflow holds",
            format!(
                "{}/version/absent/README.md",
                request_target(&address)
                    .split('?')
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches("/README.md")
            ),
        ),
        (
            "an id this service does not mint",
            request_target(&address).replace(&workflow_id, "not-a-number"),
        ),
    ];
    for (case, target) in rows {
        let (status, _, body) = fetch(&router, "GET", target).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected no content at {target}, got {status} with {:?}",
            String::from_utf8_lossy(&body)
        );
    }
}
