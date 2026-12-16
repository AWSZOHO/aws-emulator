// SPDX-License-Identifier: CC0-1.0

//! The media type an asset file's served `metadata` reports, and what the file's PATH has
//! to do with it: the path's suffix is what names it.
//!
//! THE RULE: `AssetFile$metadata` is an open `Document`, and the one member this service
//! maintains in it — `mimeType` — describes the individual file: it is the media type the
//! file's own NAME identifies, and only where the name identifies none does the service
//! fall back on the form the content was stored in (text, the markdown this plane's assets
//! are authored in; opaque bytes, a binary stream). A media
//! type the caller wrote into the file's own metadata document is the file's declared type
//! and is reported instead of it.
//!
//! The suffix catalog below is written out here rather than read off the service: each row
//! names the media type the IANA media-type registry publishes for that suffix — the value a
//! reader of the file's NAME reports, and which this service reports for each of these
//! files. The rows
//! span suffixes the asset plane's other suites store files under (`.md`, `.json`) beside
//! ones they do not (`.txt`, `.html`, `.csv`, `.png`, `.pdf`, `.svg`, `.zip`, `.gif`), a
//! suffix written in upper case, a suffix the registry publishes nothing for, and no
//! suffix at all — so both the reading of the name and the fallback are exercised.
//!
//! Every case drives `CreateAssetFile`, `GetAssetFile`, `ListAssetFiles` and
//! `UpdateAssetFile` through the same router the emulator serves, so the routes, status
//! codes, protocol envelope and state are all exercised.

use std::io::Write;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_devopsagent_devopsagent::state::{
    MEDIA_TYPE_MARKDOWN, MEDIA_TYPE_OCTET_STREAM,
};

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is how
/// the router resolves which service claims a request. Signature verification is switched
/// off for these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// One emulator: a single shared engine behind the production router.
fn new_router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(Arc::new(
            engine::InMemoryEngine::new(),
        )),
    );
    router
}

/// Send one request and return its status and parsed body (`Value::Null` for an empty
/// body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|value| Bytes::from(serde_json::to_vec(value).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "aidevops.us-west-2.amazonaws.com")
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "response body is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// Create an agent space and return its id.
async fn create_space(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(router, "POST", "/v1/agentspaces", Some(json!({"name": name}))).await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected 201 from CreateAgentSpace, got {status}: {body}"
    );
    body["agentSpace"]["agentSpaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no agentSpaceId in {body}"))
        .to_string()
}

/// Create an asset that holds a SET of files, so each case's file can be added to it, and
/// return its id.
async fn create_multi_file_asset(router: &MultiServiceRouter, space: &str, name: &str) -> String {
    let (status, created) = call(
        router,
        "POST",
        &format!("/asset/agent-space/{space}/assets"),
        Some(json!({
            "assetType": "skill",
            "metadata": {"name": name},
            "content": {"file": {"path": "docs/guide.md", "body": {"text": "# guide"}}},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected 201 from CreateAsset, got {status}: {created}"
    );
    created["asset"]["assetId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no assetId in {created}"))
        .to_string()
}

/// A zip archive carrying `entries`, which is one of the forms an asset's content arrives
/// in: every entry becomes a file of the asset, stored as the bytes the archive holds.
fn zip_bundle(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        for (path, content) in entries {
            writer
                .start_file(*path, zip::write::SimpleFileOptions::default())
                .expect("start zip entry");
            writer.write_all(content).expect("write zip entry");
        }
        writer.finish().expect("finish zip");
    }
    buffer.into_inner()
}

fn asset_file_uri(space: &str, asset: &str, path: &str) -> String {
    format!("/asset/agent-space/{space}/assets/{asset}/files/{path}")
}

/// The `metadata` document `ListAssetFiles` reports for the file stored at `path`.
async fn listed_metadata(
    router: &MultiServiceRouter,
    space: &str,
    asset: &str,
    case: &str,
    path: &str,
) -> Value {
    let (status, listed) = call(
        router,
        "GET",
        &format!("/asset/agent-space/{space}/assets/{asset}/files"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListAssetFiles, got {status}: {listed}"
    );
    listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items in {listed}"))
        .iter()
        .find(|item| item["path"] == json!(path))
        .map(|item| item["metadata"].clone())
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {path:?} in {listed}"))
}

/// One row: a path suffix, and the media type the IANA media-type registry publishes for
/// it — `None` for a suffix it publishes none for. The published type is what a reader of the
/// file's name reports, and is what this service reports for a file stored under it.
struct SuffixRow {
    /// The suffix, without its dot; the empty string for a path that has none.
    suffix: &'static str,
    /// The media type the registry publishes for that suffix, where it publishes one.
    named_by_the_registry: Option<&'static str>,
}
/// The suffixes this suite spans, each with the media type the IANA media-type registry
/// publishes for it. The last two name none: one suffix the registry does not carry, and
/// no suffix at all.
const SUFFIX_ROWS: &[SuffixRow] = &[
    SuffixRow {
        suffix: "md",
        named_by_the_registry: Some("text/markdown"),
    },
    SuffixRow {
        suffix: "json",
        named_by_the_registry: Some("application/json"),
    },
    SuffixRow {
        // The same suffix written in upper case: a file name says what it says however it
        // is capitalised.
        suffix: "JSON",
        named_by_the_registry: Some("application/json"),
    },
    SuffixRow {
        suffix: "txt",
        named_by_the_registry: Some("text/plain"),
    },
    SuffixRow {
        suffix: "html",
        named_by_the_registry: Some("text/html"),
    },
    SuffixRow {
        suffix: "csv",
        named_by_the_registry: Some("text/csv"),
    },
    SuffixRow {
        suffix: "png",
        named_by_the_registry: Some("image/png"),
    },
    SuffixRow {
        suffix: "pdf",
        named_by_the_registry: Some("application/pdf"),
    },
    SuffixRow {
        suffix: "svg",
        named_by_the_registry: Some("image/svg+xml"),
    },
    SuffixRow {
        suffix: "zip",
        named_by_the_registry: Some("application/zip"),
    },
    SuffixRow {
        suffix: "gif",
        named_by_the_registry: Some("image/gif"),
    },
    SuffixRow {
        suffix: "not-a-media-type",
        named_by_the_registry: None,
    },
    SuffixRow {
        suffix: "",
        named_by_the_registry: None,
    },
];

/// The path one row's file is stored at, under `prefix`.
fn row_path(prefix: &str, row: &SuffixRow) -> String {
    match row.suffix {
        "" => format!("{prefix}/no-suffix"),
        suffix => format!("{prefix}/file.{suffix}"),
    }
}

/// The media type a file stored at a row's path with the given form must report: the type the
/// path's suffix publishes, and the generic media type of the stored form only where it
/// publishes none.
fn expected_media_type(row: &SuffixRow, text_body: bool) -> &'static str {
    match row.named_by_the_registry {
        Some(published) => published,
        None if text_body => MEDIA_TYPE_MARKDOWN,
        None => MEDIA_TYPE_OCTET_STREAM,
    }
}

/// RULE: every operation that serves a stored file's `metadata` — the create that wrote it,
/// a read of it, the listing it appears in, and the update that rewrote it — reports the
/// media type the file's own path names, falling back on the form the content was stored in
/// only where the path names none.
#[tokio::test]
async fn a_files_reported_media_type_is_the_one_its_path_names() {
    let router = new_router();
    let space = create_space(&router, "media-type-by-name").await;
    let asset = create_multi_file_asset(&router, &space, "media type by name").await;

    // The rows are discriminating: the registry publishes several DIFFERENT media types
    // for these suffixes, so a service that ignored the name could not answer them all.
    let named: std::collections::BTreeSet<&str> = SUFFIX_ROWS
        .iter()
        .filter_map(|row| row.named_by_the_registry)
        .collect();
    assert!(
        named.len() > 1,
        "the suffix catalog publishes only {named:?}, so it cannot tell a suffix reader apart"
    );

    for row in SUFFIX_ROWS {
        let path = row_path("named", row);
        let uri = asset_file_uri(&space, &asset, &path);

        // CREATE: the content arrives as TEXT whose syntax is a JSON document, so the
        // syntax it parses as cannot be read as the reason a row reports the type it does —
        // every row but the two the registry publishes nothing for is answered from the name.
        let case = format!("{path} created as text");
        let as_text = expected_media_type(row, true);
        let (status, created) = call(
            &router,
            "POST",
            &uri,
            Some(json!({"content": {"text": "{\"typed\": \"by its stored form\"}"}})),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
        );
        assert_eq!(
            created["file"]["metadata"],
            json!({"mimeType": as_text}),
            "case {case:?}: CreateAssetFile served {:?}, expected mimeType {as_text:?}",
            created["file"]["metadata"]
        );

        // READ: the stored file reports what the create served.
        let (status, read) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"],
            json!({"mimeType": as_text}),
            "case {case:?}: GetAssetFile served {:?}, expected mimeType {as_text:?}",
            read["file"]["metadata"]
        );

        // LIST: the summary of the same file carries the same document.
        let listed = listed_metadata(&router, &space, &asset, &case, &path).await;
        assert_eq!(
            listed,
            json!({"mimeType": as_text}),
            "case {case:?}: ListAssetFiles served {listed:?}, expected mimeType {as_text:?}"
        );

        // UPDATE: the same file rewritten as BYTES. The name still names the type, so only
        // the rows whose suffix publishes nothing move with the form.
        let case = format!("{path} rewritten as bytes");
        let as_bytes = expected_media_type(row, false);
        let (status, updated) = call(
            &router,
            "PATCH",
            &uri,
            Some(json!({"content": {"bytes": "AAECAw=="}})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateAssetFile, got {status}: {updated}"
        );
        assert_eq!(
            updated["file"]["metadata"],
            json!({"mimeType": as_bytes}),
            "case {case:?}: UpdateAssetFile served {:?}, expected mimeType {as_bytes:?}",
            updated["file"]["metadata"]
        );

        let (status, read) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"],
            json!({"mimeType": as_bytes}),
            "case {case:?}: GetAssetFile served {:?}, expected mimeType {as_bytes:?}",
            read["file"]["metadata"]
        );

        let listed = listed_metadata(&router, &space, &asset, &case, &path).await;
        assert_eq!(
            listed,
            json!({"mimeType": as_bytes}),
            "case {case:?}: ListAssetFiles served {listed:?}, expected mimeType {as_bytes:?}"
        );
    }
}

/// RULE (what it means for the value to be per-file): files of ONE asset are each reported as
/// the media type their OWN path names — whichever write put
/// them there, the create an asset's content arrives on, a bundle entry, or the file plane's
/// own create — so two files of one asset differ in the reported type exactly when what their
/// own names identify differs.
#[tokio::test]
async fn files_of_one_asset_are_reported_as_their_own_names() {
    let router = new_router();
    let space = create_space(&router, "per-file-media-types").await;

    // An asset whose content arrives as a BUNDLE: every entry is stored as the bytes the
    // archive carried, and each is reported as the media type its own name identifies — the
    // entry named after no published suffix is the one left with its stored form.
    let (status, bundle) = call(
        &router,
        "POST",
        &format!("/asset/agent-space/{space}/assets"),
        Some(json!({
            "assetType": "skill",
            "metadata": {"name": "bundled files"},
            "content": {"zip": {
                "zipFile": aws_smithy_types::base64::encode(zip_bundle(&[
                    ("bundled/guide.md", b"# guide"),
                    ("bundled/config.json", b"{\"stage\": \"published\"}"),
                    ("bundled/payload", b"\x00\x01\x02"),
                ])),
            }},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "the bundle: expected 201 from CreateAsset, got {status}: {bundle}"
    );
    let bundled_asset = bundle["asset"]["assetId"]
        .as_str()
        .unwrap_or_else(|| panic!("the bundle: no assetId in {bundle}"))
        .to_string();

    // The entries' names name three different things, two of them a registered media type,
    // and all three are stored as the archive's BYTES — so the two that name a type are
    // reported as it and only the third is reported as the stream of bytes it is held as.
    let bundled: &[(&str, &str)] = &[
        ("bundled/guide.md", MEDIA_TYPE_MARKDOWN),
        ("bundled/config.json", "application/json"),
        ("bundled/payload", MEDIA_TYPE_OCTET_STREAM),
    ];
    for (path, expected) in bundled {
        let case = format!("bundle entry {path}");
        let (status, read) = call(
            &router,
            "GET",
            &asset_file_uri(&space, &bundled_asset, path),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"],
            json!({"mimeType": expected}),
            "case {case:?}: GetAssetFile served {:?}, expected mimeType {expected:?}",
            read["file"]["metadata"]
        );
        let listed = listed_metadata(&router, &space, &bundled_asset, &case, path).await;
        assert_eq!(
            listed,
            json!({"mimeType": expected}),
            "case {case:?}: ListAssetFiles served {listed:?}, expected mimeType {expected:?}"
        );
    }

    // A TEXT file written into the SAME asset, at a name that reads as nothing: the name
    // names no type, so this one is reported as the markdown form it is held in — beside the
    // bundle entries, which are reported as what their own names name.
    let text_in_the_bundle_asset = "bundled/notes";
    let (status, written) = call(
        &router,
        "POST",
        &asset_file_uri(&space, &bundled_asset, text_in_the_bundle_asset),
        Some(json!({"content": {"text": "# notes"}})),
    )
    .await;
    assert_eq!(
        status, 201,
        "the text file beside the bundle: expected 201 from CreateAssetFile, got {status}: \
         {written}"
    );
    assert_eq!(
        written["file"]["metadata"],
        json!({"mimeType": MEDIA_TYPE_MARKDOWN}),
        "the text file beside the bundle: CreateAssetFile served {:?}, expected mimeType {:?}",
        written["file"]["metadata"],
        MEDIA_TYPE_MARKDOWN
    );
    let listed = listed_metadata(
        &router,
        &space,
        &bundled_asset,
        "the text file beside the bundle",
        text_in_the_bundle_asset,
    )
    .await;
    assert_eq!(
        listed,
        json!({"mimeType": MEDIA_TYPE_MARKDOWN}),
        "the text file beside the bundle: ListAssetFiles served {listed:?}, expected mimeType \
         {MEDIA_TYPE_MARKDOWN:?}"
    );

    // An asset whose content IS one file, written as text at a name that names a data
    // format: the file is reported as the type that name identifies, whichever of the
    // model's two transport forms carried it.
    let (status, one_file) = call(
        &router,
        "POST",
        &format!("/asset/agent-space/{space}/assets"),
        Some(json!({
            "assetType": "artifact",
            "metadata": {"title": "one file"},
            "content": {"file": {"path": "whole.json", "body": {"text": "{\"whole\": true}"}}},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "the one-file asset: expected 201 from CreateAsset, got {status}: {one_file}"
    );
    let one_file_asset = one_file["asset"]["assetId"]
        .as_str()
        .unwrap_or_else(|| panic!("the one-file asset: no assetId in {one_file}"))
        .to_string();
    let (status, whole) = call(
        &router,
        "GET",
        &asset_file_uri(&space, &one_file_asset, "whole.json"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the one-file asset: expected 200 from GetAssetFile, got {status}: {whole}"
    );
    assert_eq!(
        whole["file"]["metadata"],
        json!({"mimeType": "application/json"}),
        "the one-file asset: GetAssetFile served {:?}, expected mimeType {:?}",
        whole["file"]["metadata"],
        "application/json"
    );
}

/// RULE (what the maintained value never does): a media type the caller declared in the
/// file's own metadata document is reported for every one of these paths and both stored
/// forms, so the maintained value only ever COMPLETES a document — including after a write
/// that changes the form the content is carried in.
#[tokio::test]
async fn a_declared_media_type_is_reported_whatever_the_file_holds() {
    let router = new_router();
    let space = create_space(&router, "declared-beats-the-form").await;
    let asset = create_multi_file_asset(&router, &space, "declared beats the form").await;

    // A type the registry publishes for none of the suffixes below and the service
    // maintains for no stored file, so a row reporting it can only have come from the
    // caller's own document.
    let declared = "application/vnd.sim2real.probe";
    let described = json!({"mimeType": declared, "reviewed": true});
    for row in SUFFIX_ROWS {
        let path = row_path("declared", row);
        let case = format!("{path} declared as {declared}");
        let uri = asset_file_uri(&space, &asset, &path);
        let (status, created) = call(
            &router,
            "POST",
            &uri,
            Some(json!({
                "content": {"text": "# content"},
                "metadata": described.clone(),
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAssetFile, got {status}: {created}"
        );
        assert_eq!(
            created["file"]["metadata"], described,
            "case {case:?}: expected the declared document back, got {:?}",
            created["file"]["metadata"]
        );

        let (status, updated) = call(
            &router,
            "PATCH",
            &uri,
            Some(json!({"content": {"bytes": "AAECAw=="}})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateAssetFile, got {status}: {updated}"
        );
        assert_eq!(
            updated["file"]["metadata"], described,
            "case {case:?}: UpdateAssetFile served {:?}, expected {described:?}",
            updated["file"]["metadata"]
        );

        let (status, read) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAssetFile, got {status}: {read}"
        );
        assert_eq!(
            read["file"]["metadata"], described,
            "case {case:?}: GetAssetFile served {:?}, expected {described:?}",
            read["file"]["metadata"]
        );
    }
}
