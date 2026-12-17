// SPDX-License-Identifier: CC0-1.0

//! `ListSpaces`: which spaces a listing answers, in which order, and how it pages.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk (deserialize → validate → handle →
//! serialize) over the awsJson1_0 wire. Nothing here waits on the clock: the status move
//! the store owes (`CREATING` -> `ACTIVE`) is brought due through the store itself.
//!
//! The rule under test: a listing answers the stored spaces of this account in one
//! deterministic order, each entry rendered off the same record `GetSpace` reports, in
//! pages of at most `maxResults` (100 when the request names none) followed by a cursor
//! that resumes strictly after the page's last space — and it refuses a `nextToken` this
//! service did not issue for that listing. Each table row below is one input the rule
//! covers; the recorded case is the single-space-page row.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for. Deliberately NOT the emulator's
/// `us-east-1` fallback, so a stored ARN proves it came from the request.
const REGION: &str = "us-west-2";

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

/// One answered request.
struct Call {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not under test here; the request still carries a SigV4
        // credential scope, because that is what routes it and names its region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, operation: &str, body: Value) -> Call {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("OpenSearchMemory.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTOPENSEARCHMEMORY/20261127/{REGION}/osm/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("serialize the request body"),
            ))
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type_header = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let payload = response.body();
        let body = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        Call {
            status,
            body,
            error_type_header,
        }
    }

    /// Bring the status move the clock owes due, the way the passage of time would: the
    /// due instant lives on the record, so moving it into the past is exactly what the
    /// clock reaching it does.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    /// A fresh space, answered with the `spaceId` the service minted for it, left in the
    /// `CREATING` status the create reports.
    async fn create_space(&self, case: &str, name: &str) -> String {
        let created = self.call("CreateSpace", json!({"name": name})).await;
        created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// `count` fresh `ACTIVE` spaces, in the order they were created.
    async fn active_spaces(&self, case: &str, count: usize) -> Vec<String> {
        let mut ids = Vec::new();
        for index in 0..count {
            ids.push(self.create_space(case, &format!("space-{index}")).await);
        }
        self.bring_pending_due();
        ids
    }

    async fn list(&self, request: Value) -> Call {
        self.call("ListSpaces", request).await
    }

    /// Every `spaceId` a listing answers, paging with `max_results` until the cursor is
    /// gone. Also checks the shape of every page: a page before the last holds exactly
    /// `max_results` entries, and only a non-final page carries a cursor.
    async fn page_through(&self, case: &str, max_results: Option<i32>) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // Far more pages than any case below needs, so a cursor that never retired fails
        // the assertion rather than looping forever.
        for _ in 0..64 {
            let mut request = json!({});
            if let Some(max_results) = max_results {
                request["maxResults"] = json!(max_results);
            }
            if let Some(token) = token.as_deref() {
                request["nextToken"] = json!(token);
            }
            let page = self.list(request).await;
            let body = page.ok(case).clone();
            let entries = body["spaces"].as_array().cloned().unwrap_or_default();
            token = body["nextToken"].as_str().map(str::to_string);
            if let (Some(max_results), true) = (max_results, token.is_some()) {
                assert_eq!(
                    i32::try_from(entries.len()).unwrap_or(i32::MAX),
                    max_results,
                    "case {case:?}: a page followed by a cursor must hold maxResults \
                     entries, got {}",
                    body
                );
            }
            for entry in entries {
                ids.push(
                    entry["spaceId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                );
            }
            if token.is_none() {
                return ids;
            }
        }
        panic!("case {case:?}: the listing never ran out of cursors, collected {ids:?}");
    }
}

impl Call {
    fn ok(&self, case: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            self.status, self.body
        );
        &self.body
    }

    /// The wire error code, from the body's `__type` or the error-type header.
    fn code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .or(self.error_type_header.as_deref())
            .map(|wire| wire.split('#').next_back().unwrap_or(wire).to_string())
            .unwrap_or_default()
    }
}

/// An empty account lists no space and hands out no cursor.
#[tokio::test]
async fn a_listing_of_an_account_with_no_space_is_empty() {
    let case = "no spaces";
    let emulator = Emulator::new();

    let listed = emulator.list(json!({})).await;
    let body = listed.ok(case).clone();
    assert_eq!(
        body["spaces"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: expected no space, got {body}"
    );
    assert!(
        body["nextToken"].is_null(),
        "case {case:?}: an exhausted listing hands out no cursor, got {body}"
    );
}

/// Every page size covers the same spaces in the same order as the unpaged listing.
///
/// The rows span the page sizes the rule generalises over: the default the request names
/// nothing for, the smallest page (the recorded case), sizes that divide the listing and
/// sizes that do not, and the modelled bounds 1 and 100 (`MaxResults`, range 1..100).
#[tokio::test]
async fn pages_of_every_size_cover_the_unpaged_listing_in_order() {
    let case = "paging";
    let emulator = Emulator::new();
    let created = emulator.active_spaces(case, 7).await;

    let unpaged = emulator.page_through(case, None).await;
    let mut sorted = unpaged.clone();
    sorted.sort();
    assert_eq!(
        unpaged, sorted,
        "case {case:?}: the listing must be ordered by spaceId, got {unpaged:?}"
    );
    let mut expected = created.clone();
    expected.sort();
    assert_eq!(
        unpaged, expected,
        "case {case:?}: expected every created space, got {unpaged:?}"
    );

    for max_results in [1, 2, 3, 6, 7, 8, 100] {
        let row = format!("{case} maxResults={max_results}");
        let paged = emulator.page_through(&row, Some(max_results)).await;
        assert_eq!(
            paged, unpaged,
            "case {row:?}: expected the pages to cover the unpaged listing, got {paged:?}"
        );
    }
}

/// Each entry of a listing reports exactly what `GetSpace` reports for that space, so the
/// summary is a projection of the stored record and not of a request.
#[tokio::test]
async fn every_entry_agrees_with_get_space() {
    let case = "agrees with GetSpace";
    let emulator = Emulator::new();
    // Names differing in the characters `SpaceName`'s modelled pattern
    // `^[a-zA-Z][a-zA-Z0-9 _-]*$` allows, so an entry's `name` is read off its record.
    for name in ["Alpha", "beta space", "gamma_1", "Delta-2"] {
        emulator.create_space(case, name).await;
    }
    emulator.bring_pending_due();

    let listed = emulator.list(json!({})).await;
    let entries = listed.ok(case)["spaces"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        4,
        "case {case:?}: expected every created space, got {}",
        listed.body
    );

    for entry in entries {
        let space_id = entry["spaceId"].as_str().unwrap_or_default().to_string();
        let described = emulator.call("GetSpace", json!({"spaceId": space_id})).await;
        let described = described.ok(case).clone();
        // Every member `SpaceSummary` declares, against the record `GetSpace` renders.
        for member in ["spaceId", "arn", "name", "status", "createdAt"] {
            assert_eq!(
                entry[member], described[member],
                "case {case:?}: entry member {member} must agree with GetSpace; \
                 entry {entry}, GetSpace {described}"
            );
        }
        assert_eq!(
            entry["arn"].as_str(),
            Some(
                format!(
                    "arn:aws:osm:{REGION}:{}:space/{space_id}",
                    engine::EMULATOR_ACCOUNT_ID
                )
                .as_str()
            ),
            "case {case:?}: expected the stored ARN, got {entry}"
        );
    }
}

/// A listing reports the status each space holds right now — the transient one included —
/// and drops a space the clock has purged.
#[tokio::test]
async fn a_listing_reports_the_status_each_space_holds_now() {
    let case = "statuses";
    let emulator = Emulator::new();

    let creating = emulator.create_space(case, "still-creating").await;
    let status_of = |body: &Value, wanted: &str| -> Option<String> {
        body["spaces"]
            .as_array()?
            .iter()
            .find(|entry| entry["spaceId"].as_str() == Some(wanted))
            .map(|entry| entry["status"].as_str().unwrap_or_default().to_string())
    };

    let listed = emulator.list(json!({})).await;
    assert_eq!(
        status_of(listed.ok(case), &creating).as_deref(),
        Some("CREATING"),
        "case {case:?}: a space that has not finished provisioning lists as CREATING, \
         got {}",
        listed.body
    );

    emulator.bring_pending_due();
    let listed = emulator.list(json!({})).await;
    assert_eq!(
        status_of(listed.ok(case), &creating).as_deref(),
        Some("ACTIVE"),
        "case {case:?}: a provisioned space lists as ACTIVE, got {}",
        listed.body
    );

    let deleted = emulator.call("DeleteSpace", json!({"spaceId": creating})).await;
    deleted.ok(case);
    let listed = emulator.list(json!({})).await;
    assert_eq!(
        status_of(listed.ok(case), &creating).as_deref(),
        Some("DELETING"),
        "case {case:?}: a space being deleted still lists, as DELETING, got {}",
        listed.body
    );

    emulator.bring_pending_due();
    let listed = emulator.list(json!({})).await;
    assert_eq!(
        status_of(listed.ok(case), &creating),
        None,
        "case {case:?}: a purged space lists no longer, got {}",
        listed.body
    );
}

/// Listing changes nothing a later caller sees: the same request answers the same page
/// however often it is made, and a cursor can be replayed.
#[tokio::test]
async fn listing_is_a_read_and_leaves_the_listing_alone() {
    let case = "repeat";
    let emulator = Emulator::new();
    emulator.active_spaces(case, 3).await;

    let first = emulator.list(json!({"maxResults": 2})).await;
    let first_body = first.ok(case).clone();
    let again = emulator.list(json!({"maxResults": 2})).await;
    assert_eq!(
        &first_body,
        again.ok(case),
        "case {case:?}: a repeated listing must answer the same page"
    );

    let token = first_body["nextToken"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let second = emulator
        .list(json!({"maxResults": 2, "nextToken": token}))
        .await;
    let second_body = second.ok(case).clone();
    let second_again = emulator
        .list(json!({"maxResults": 2, "nextToken": token}))
        .await;
    assert_eq!(
        &second_body,
        second_again.ok(case),
        "case {case:?}: a replayed cursor must answer the same page"
    );
    assert!(
        second_body["nextToken"].is_null(),
        "case {case:?}: the last page hands out no cursor, got {second_body}"
    );
}

/// A `nextToken` this service did not issue for this listing is refused with the modelled
/// client error, whatever it is a copy of.
#[tokio::test]
async fn a_token_this_listing_never_issued_is_refused() {
    let case = "foreign cursor";
    let emulator = Emulator::new();
    emulator.active_spaces(case, 2).await;

    let issued = emulator.list(json!({"maxResults": 1})).await;
    let issued = issued.ok(case)["nextToken"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !issued.is_empty(),
        "case {case:?}: the first of two pages must carry a cursor"
    );

    let rows: Vec<(&str, String)> = vec![
        ("not hex at all", "next-page-please".to_string()),
        ("hex of a plaintext position", ::hex::encode("sp-000000000001")),
        (
            "a cursor of this service's event listing",
            osm_state::encode_page_token(
                &osm_state::list_events_scope("sp-000000000001", "actor", "session", "DESC"),
                (1, 1),
            ),
        ),
        ("a re-cased copy of an issued cursor", issued.to_uppercase()),
        (
            "hex of another collection's scope",
            ::hex::encode("memories|sp-000000000001"),
        ),
    ];

    for (row, token) in rows {
        let refused = emulator.list(json!({"nextToken": token})).await;
        assert_eq!(
            (refused.status, refused.code().as_str()),
            (400, "ValidationException"),
            "case {row:?}: expected HTTP 400 ValidationException, got HTTP {} {:?} with \
             body {}",
            refused.status,
            refused.code(),
            refused.body
        );
        assert_eq!(
            refused.body["message"].as_str(),
            Some("Invalid nextToken: Invalid pagination token"),
            "case {row:?}: expected the service's wording for an invalid cursor, got {}",
            refused.body
        );
        assert_eq!(
            refused.body["reason"].as_str(),
            Some("invalidNextToken"),
            "case {row:?}: expected reason invalidNextToken, got {}",
            refused.body
        );
        assert_eq!(
            refused.body["fieldList"][0]["name"].as_str(),
            Some("nextToken"),
            "case {row:?}: the refusal must name the member that was wrong, got {}",
            refused.body
        );
    }

    // The cursor this service DID issue still resumes the listing it was issued for.
    let resumed = emulator.list(json!({"nextToken": issued})).await;
    assert_eq!(
        resumed.ok(case)["spaces"].as_array().map(Vec::len),
        Some(1),
        "case {case:?}: the issued cursor must serve the rest of the listing, got {}",
        resumed.body
    );
}
