// SPDX-License-Identifier: CC0-1.0

//! The skill package a read of a registry record points a caller at: the download URL it
//! announces, and the archive served at that address.
//!
//! THE RULE UNDER TEST: `RegistryRecordArtifactDownload` is "the skill package of a registry
//! record, as a short-lived download URL and the package's SHA-256 checksum", and
//! `downloadUrl` is "a presigned ... URL that downloads the package ... valid for up to 5
//! minutes". So a read of a record that carries a package announces BOTH, and the URL it
//! announces is one this emulator answers with the archive the write uploaded — an address
//! that leads back here rather than to a host only AWS serves. Only that address, presigned,
//! reaches an archive: a fetch that carries no presigned credential, one whose checksum or
//! record segment names another package, and one whose package an edit has since replaced each
//! reach nothing.
//!
//! The rows differ along the package's bytes (text, every byte value, a single byte, a
//! kibibyte), which is what the rule generalises over: whatever archive was uploaded is the
//! archive served back under the checksum of its own bytes.
//!
//! Everything is driven over HTTP through this service's own router, and every download is
//! fetched by dispatching the announced URL exactly as it was announced, so the address under
//! test is the one a client would follow. Every wait is a wait on the CONDITION — a poll loop
//! up to a generous deadline — so a loaded host only polls more times.
//!
//! This suite needs THIS service and nothing else: the archives are this service's, held with
//! the records that carry them, so it lives in this crate rather than in
//! `core/router/tests/all/`, where every service of the workspace is linked into one test
//! binary.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names this service's signing name.
/// The signature is never checked: this router runs with request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTAGENTREGISTRY/20260101/us-west-2/agent-registry/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// The host that names this service's endpoint — the `endpointPrefix` its model publishes.
const HOST: &str = "agent-registry-control.us-west-2.amazonaws.com";

/// How long a wait for a transition the clock owes may take before a test gives up. Generous
/// on purpose: the wait is on the CONDITION, so a loaded host only polls more times.
const TRANSITION_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll loop pauses between two looks at a record.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The media type an archive is served as.
const ARCHIVE_MEDIA_TYPE: &str = "application/zip";

/// The window a download URL is signed for, in seconds: the documented "valid for up to 5
/// minutes" of `PresignedDownloadUrl`.
const DOWNLOAD_URL_VALIDITY_SECONDS: &str = "300";

/// The signing name every Agent Registry request is signed under, which a presigned download
/// URL carries in its own credential scope.
const SIGNING_NAME: &str = "agent-registry";

/// One HTTP answer to an API call, reduced to what these tests assert on.
struct Reply {
    status: u16,
    code: String,
    body: Value,
}

impl Reply {
    fn str_field(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }

    fn field(&self, name: &str) -> &Value {
        &self.body[name]
    }

    /// The `downloadUrl` the answer's `artifact` announces, or the empty string where it
    /// announces none.
    fn download_url(&self) -> String {
        self.body["artifact"]["downloadUrl"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

/// What a fetch of an announced URL answered.
#[derive(Debug)]
struct Fetched {
    status: u16,
    media_type: String,
    body: Vec<u8>,
}

/// A router carrying this service over one shared engine.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Percent-encode a path segment the way an SDK encodes a non-greedy `@httpLabel`.
fn encode_label(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Option<Value>) -> Reply {
    let payload = match &body {
        Some(value) => Bytes::from(serde_json::to_vec(value).expect("serializable body")),
        None => Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{HOST}{path}"))
        .header("host", HOST)
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(payload)
        .expect("a valid request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response.into_body();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    let code = if header_code.is_empty() {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        header_code
    };
    Reply {
        status,
        code: code.rsplit(['#', '/']).next().unwrap_or_default().to_string(),
        body,
    }
}

/// Fetch one announced URL, exactly as it was announced. `authorized` adds the API call's own
/// SigV4 `Authorization` header, for an address fetched as an API request rather than through
/// the presigned URL a read announced.
async fn fetch(
    router: &MultiServiceRouter,
    method: &str,
    url: &str,
    authorized: bool,
) -> Fetched {
    let host = url
        .parse::<http::Uri>()
        .ok()
        .and_then(|uri| uri.authority().map(ToString::to_string))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(url)
        .header("host", host);
    if authorized {
        request = request.header("authorization", AUTHORIZATION);
    }
    let request = request.body(Bytes::new()).expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    Fetched {
        status,
        media_type,
        body: response.into_body().to_vec(),
    }
}

/// The id at the end of a minted ARN.
fn id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// The SHA-256 checksum of `content`, "as 64 lowercase hexadecimal characters" — the form
/// `Sha256Hash` declares.
fn checksum(content: &[u8]) -> String {
    hex::encode(Sha256::digest(content))
}

/// A package's bytes as a JSON request carries them: base64, which the AWS SDKs encode for the
/// caller.
fn encoded(content: &[u8]) -> Value {
    json!(::aws_smithy_types::base64::encode(content))
}

/// The value of one query field of an announced URL, percent-decoded.
fn query_field(url: &str, field: &str) -> Option<String> {
    let query = url.split_once('?').map(|(_, query)| query)?;
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == field).then(|| smithy_server_runtime::percent_decode(value))
    })
}

/// `url` with its path replaced by `path`, keeping the presigned query it carries: an address a
/// caller assembled out of one this emulator signed.
fn at_path(url: &str, path: &str) -> String {
    let (address, query) = url.split_once('?').unwrap_or((url, ""));
    format!("{}{path}?{query}", origin_of(address))
}

/// `url` with its presigned query dropped: the same address, fetched as a request this
/// emulator never signed for it.
fn without_query(url: &str) -> String {
    let address = url.split_once('?').map_or(url, |(address, _)| address);
    format!("{}{}", origin_of(address), path_of(url))
}

/// The `scheme://host[:port]` an address is served on, without its path.
fn origin_of(address: &str) -> &str {
    address
        .find("://")
        .and_then(|scheme_end| {
            address[scheme_end + 3..]
                .find('/')
                .map(|slash| scheme_end + 3 + slash)
        })
        .map_or(address, |path_start| &address[..path_start])
}

/// The path of an announced URL.
fn path_of(url: &str) -> String {
    url.parse::<http::Uri>()
        .ok()
        .map(|uri| uri.path().to_string())
        .unwrap_or_default()
}

/// The `descriptors` a `SKILL` record carries here: a custom descriptor, whose payload is the
/// JSON this service admits for one (`smithy_query(query="shape", shape="Descriptors")`).
fn descriptors() -> Value {
    json!({ "custom": { "data": "{\"skill\":\"checkout\"}" } })
}

/// Create a registry and wait for the creation the clock owes, so it is `READY`. Returns its id.
async fn ready_registry(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = call(router, "POST", "/registries", Some(json!({ "name": name }))).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistry answers 202, got {} {:?} with {:?}",
        created.status, created.code, created.body
    );
    let registry_id = id_of(created.str_field("registryArn")).to_string();

    let started = std::time::Instant::now();
    loop {
        let got = call(
            router,
            "GET",
            &format!("/registries/{}", encode_label(&registry_id)),
            None,
        )
        .await;
        if got.str_field("status") == "READY" {
            return registry_id;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: a created registry becomes READY, last answer {} {:?} with {:?}",
            got.status,
            got.code,
            got.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a record carrying `content` as its skill package. Returns its record id.
async fn packaged_record(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    name: &str,
    content: &[u8],
) -> String {
    let created = call(
        router,
        "POST",
        &format!("/registries/{}/records", encode_label(registry_id)),
        Some(json!({
            "name": name,
            "recordType": "SKILL",
            "descriptors": descriptors(),
            "artifact": { "content": encoded(content) },
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistryRecord answers 202 for a record carrying a package, got {} \
         {:?} with {:?}",
        created.status, created.code, created.body
    );
    id_of(created.str_field("recordArn")).to_string()
}

/// Read a record back.
async fn read_record(router: &MultiServiceRouter, registry_id: &str, record_id: &str) -> Reply {
    call(
        router,
        "GET",
        &format!(
            "/registries/{}/records/{}",
            encode_label(registry_id),
            encode_label(record_id)
        ),
        None,
    )
    .await
}

/// Look at a record until it reports `wanted`, or give up at the deadline. The wait is on the
/// CONDITION: a record carries `CREATING` while its create is in flight and `UPDATING` while an
/// edit is.
async fn record_reaching(
    router: &MultiServiceRouter,
    case: &str,
    registry_id: &str,
    record_id: &str,
    wanted: &str,
) -> Reply {
    let started = std::time::Instant::now();
    loop {
        let got = read_record(router, registry_id, record_id).await;
        if got.str_field("status") == wanted {
            return got;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: the record never reached {wanted}, last answer {} {:?} with {:?}",
            got.status,
            got.code,
            got.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_stored_skill_package_is_announced_at_a_url_this_emulator_serves_it_from() {
    let case = "announced download URLs";
    let router = router();
    let registry_id = ready_registry(&router, case, "package-download-urls").await;

    // The rows differ along the archive's bytes, which is everything the rule generalises
    // over: the address is the checksum of whatever was uploaded, and the answer at it is
    // those very bytes.
    let rows: Vec<(&str, Vec<u8>)> = vec![
        ("a short archive", b"PK\x03\x04 a tiny skill".to_vec()),
        ("bytes that are not text", (0_u8..=255).collect()),
        ("a single byte", vec![7]),
        ("a kibibyte of content", vec![b'z'; 1024]),
    ];

    for (index, (row, content)) in rows.into_iter().enumerate() {
        let record_id = packaged_record(
            &router,
            row,
            &registry_id,
            &format!("downloadable-skill-{index}"),
            &content,
        )
        .await;
        let got = read_record(&router, &registry_id, &record_id).await;
        assert_eq!(
            got.field("artifact")["sha256"].as_str().unwrap_or_default(),
            checksum(&content),
            "case {row:?}: the read reports the checksum of the archive it stored, got {:?}",
            got.body
        );

        // The announced location is a presigned URL on this emulator's own endpoint, signed
        // under the Agent Registry signing name for the documented window.
        let url = got.download_url();
        assert!(
            url.starts_with("https://") && query_field(&url, "X-Amz-Signature").is_some(),
            "case {row:?}: expected a presigned https URL, got {url:?}"
        );
        assert_eq!(
            query_field(&url, "X-Amz-Credential")
                .and_then(|credential| credential.split('/').nth(3).map(str::to_string)),
            Some(SIGNING_NAME.to_string()),
            "case {row:?}: the URL is signed for this service, got {url:?}"
        );
        assert_eq!(
            query_field(&url, "X-Amz-Expires").as_deref(),
            Some(DOWNLOAD_URL_VALIDITY_SECONDS),
            "case {row:?}: the URL is signed for the documented window, got {url:?}"
        );

        // And the archive is served at it: the very bytes the write uploaded, under the
        // checksum the read reported.
        let fetched = fetch(&router, "GET", &url, false).await;
        assert_eq!(
            (fetched.status, fetched.media_type.as_str()),
            (200, ARCHIVE_MEDIA_TYPE),
            "case {row:?}: expected the archive at {url:?}, got {} {:?}",
            fetched.status,
            String::from_utf8_lossy(&fetched.body)
        );
        assert_eq!(
            checksum(&fetched.body),
            checksum(&content),
            "case {row:?}: expected the uploaded archive back, got {} bytes",
            fetched.body.len()
        );
        assert_eq!(
            fetched.body, content,
            "case {row:?}: expected the uploaded archive back byte for byte"
        );

        // A download is a READ: fetching it again, and reading the record again, answer the
        // same archive at an address that is still served.
        let again = fetch(&router, "GET", &url, false).await;
        assert_eq!(
            (again.status, again.body.clone()),
            (200, content.clone()),
            "case {row:?}: a second fetch answers the same archive, got {}",
            again.status
        );
        let reread = read_record(&router, &registry_id, &record_id).await;
        let reannounced = fetch(&router, "GET", &reread.download_url(), false).await;
        assert_eq!(
            (reannounced.status, reannounced.body),
            (200, content),
            "case {row:?}: the URL a later read announces serves the same archive, got {}",
            reannounced.status
        );
    }
}

#[tokio::test]
async fn only_the_announced_address_of_a_held_package_serves_an_archive() {
    let case = "addresses that serve no archive";
    let router = router();
    let registry_id = ready_registry(&router, case, "package-download-refusals").await;

    let content = b"PK\x03\x04 the stored skill".to_vec();
    let other = b"PK\x03\x04 another skill".to_vec();
    let record_id = packaged_record(&router, case, &registry_id, "held-skill", &content).await;
    let other_id = packaged_record(&router, case, &registry_id, "other-skill", &other).await;
    let url = read_record(&router, &registry_id, &record_id)
        .await
        .download_url();
    let other_url = read_record(&router, &registry_id, &other_id)
        .await
        .download_url();
    assert!(
        !url.is_empty() && !other_url.is_empty(),
        "case {case:?}: both records announce a download location"
    );

    // Each row is an address a caller could try, the method and credential it tries it with,
    // and the status it is answered with: only the announced address of a package the store
    // holds, fetched as the presigned read it was signed for, serves an archive.
    let rows: Vec<(&str, String, &str, bool, u16)> = vec![
        ("the announced address", url.clone(), "GET", false, 200),
        (
            "the same address fetched as an API call rather than through the signed URL",
            without_query(&url),
            "GET",
            true,
            404,
        ),
        (
            "a checksum no record carries",
            at_path(
                &url,
                &format!(
                    "/skill-packages/{registry_id}/{record_id}/{}",
                    checksum(b"nothing was ever uploaded with these bytes")
                ),
            ),
            "GET",
            false,
            404,
        ),
        (
            "this package under another record's id",
            at_path(
                &url,
                &format!(
                    "/skill-packages/{registry_id}/{other_id}/{}",
                    checksum(&content)
                ),
            ),
            "GET",
            false,
            404,
        ),
        (
            "this package under a registry that holds no such record",
            at_path(
                &url,
                &format!(
                    "/skill-packages/aaaaaaaaaaaa/{record_id}/{}",
                    checksum(&content)
                ),
            ),
            "GET",
            false,
            404,
        ),
        (
            "an address that names no package at all",
            at_path(&url, "/skill-packages"),
            "GET",
            false,
            404,
        ),
        (
            "the announced address under a method a download does not answer",
            url.clone(),
            "POST",
            false,
            405,
        ),
    ];

    for (row, address, method, authorized, expected) in rows {
        let answered = fetch(&router, method, &address, authorized).await;
        assert_eq!(
            answered.status, expected,
            "case {row:?}: expected {expected} at {address:?}, got {} {:?}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        if expected != 200 {
            assert!(
                !answered.body.starts_with(b"PK"),
                "case {row:?}: no archive is served at {address:?}, got {} bytes",
                answered.body.len()
            );
        }
    }

    // Each record's own announced address serves its own archive, so the addresses are scoped
    // to the record that carries the package and not to the store at large.
    let served = fetch(&router, "GET", &other_url, false).await;
    assert_eq!(
        (served.status, served.body),
        (200, other),
        "case {case:?}: the other record's announced address serves its own archive, got {}",
        served.status
    );
}

#[tokio::test]
async fn an_address_stops_serving_the_package_the_record_no_longer_holds() {
    let case = "a replaced package";
    let router = router();
    let registry_id = ready_registry(&router, case, "package-download-after-an-edit").await;

    let first = b"PK\x03\x04 the first package".to_vec();
    let replacement = b"PK\x03\x04 the replacement package".to_vec();
    let record_id = packaged_record(&router, case, &registry_id, "edited-skill", &first).await;
    record_reaching(&router, case, &registry_id, &record_id, "DRAFT").await;
    let first_url = read_record(&router, &registry_id, &record_id)
        .await
        .download_url();

    let edited = call(
        &router,
        "PATCH",
        &format!(
            "/registries/{}/records/{}",
            encode_label(&registry_id),
            encode_label(&record_id)
        ),
        Some(json!({
            "artifact": { "optionalValue": { "content": encoded(&replacement) } }
        })),
    )
    .await;
    assert_eq!(
        edited.status, 202,
        "case {case:?}: UpdateRegistryRecord answers 202, got {} {:?} with {:?}",
        edited.status, edited.code, edited.body
    );
    let settled = record_reaching(&router, case, &registry_id, &record_id, "DRAFT").await;

    // The edit "replaces the record's current package", so the record holds the replacement
    // and no longer the archive the first URL addresses.
    assert_eq!(
        settled.field("artifact")["sha256"].as_str().unwrap_or_default(),
        checksum(&replacement),
        "case {case:?}: the record reports the package the edit left on it, got {:?}",
        settled.body
    );
    let replaced = fetch(&router, "GET", &first_url, false).await;
    assert_eq!(
        replaced.status, 404,
        "case {case:?}: the address of the replaced package serves nothing, got {} {:?}",
        replaced.status,
        String::from_utf8_lossy(&replaced.body)
    );
    let now = fetch(&router, "GET", &settled.download_url(), false).await;
    assert_eq!(
        (now.status, now.body),
        (200, replacement),
        "case {case:?}: the address the read announces now serves the replacement, got {}",
        now.status
    );

    // A record with no package at all announces no location, and the one its package was
    // announced at serves nothing once the record is gone.
    let removed = call(
        &router,
        "PATCH",
        &format!(
            "/registries/{}/records/{}",
            encode_label(&registry_id),
            encode_label(&record_id)
        ),
        Some(json!({ "artifact": {} })),
    )
    .await;
    assert_eq!(
        removed.status, 202,
        "case {case:?}: the edit that removes the package answers 202, got {} {:?} with {:?}",
        removed.status, removed.code, removed.body
    );
    let without = record_reaching(&router, case, &registry_id, &record_id, "DRAFT").await;
    assert!(
        without.field("artifact").is_null(),
        "case {case:?}: a record that carries no package announces none, got {:?}",
        without.body
    );
}
