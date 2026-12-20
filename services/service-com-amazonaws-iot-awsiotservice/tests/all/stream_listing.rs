// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of `ListStreams`: the paginated reader over the account's
//! STREAMS, driven against the `CreateStream` writer, the `UpdateStream` writer and the
//! `DescribeStream` reader of the same ids, so a listing entry is compared with what the
//! single-stream reader reports for it.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! `GET /streams` request signed for the `iot` signing name — so what is asserted is what
//! an AWS SDK client would see, not an internal function's return value.
//!
//! The rules under test, none of them specific to one stream:
//!
//! * the listing reports ONE PAGE of the streams the account holds — "Lists all of the
//!   streams in your Amazon Web Services account" — each projected from the record the
//!   writers persisted as the stream's IDENTITY and the version it stands at: `streamId`,
//!   `streamArn` and `streamVersion`, and nothing beside them, so the files, the role, the
//!   instants and the description stay with `DescribeStream`; an account holding no
//!   stream is answered an empty list rather than an absent one;
//! * the order is the stream's ID, in the direction `ascendingOrder` names ("Set to true
//!   to return the list of streams in ascending order"), which is what makes the
//!   `@paginated` page boundary meaningful;
//! * `maxResults` bounds one page — "The maximum number of results to return at a time",
//!   modelled `range 1..250` — and `nextToken` resumes the SAME listing exactly where the
//!   page stopped, so the pages of a token chain concatenate into the whole listing, each
//!   stream once, and the last page carries no token; a token this listing did not issue —
//!   including one the OTHER direction of this same listing, or another listing of this
//!   service, issued — is refused `InvalidRequestException` (400), in the one sentence
//!   that refusal states;
//! * the listing projects the store as it IS and changes nothing a later caller sees: two
//!   identical reads answer identically, and every entry still agrees with
//!   `DescribeStream` for that id on every member it reports, including after an
//!   `UpdateStream` moved the stream's description and version.
//!
//! The tables span what those rules generalise over rather than one recorded request: ids
//! across the modelled `StreamId` (`length 1..128`, `pattern ^[a-zA-Z0-9_-]+$`) — the
//! shortest, mixed case, both admitted separators, a leading digit, one id a prefix of
//! another and the longest — created in an order that is neither direction's listing
//! order, streams with and without a description, both directions, and every page size
//! from one to past the number of streams held plus the modelled maximum and the absent
//! member.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_iot_awsiotservice::state::MAX_LIST_PAGE_SIZE;
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";

/// The region this suite signs for; the ARN assertions read it back.
const REGION: &str = "ap-south-1";

/// The role IoT reads a stream's S3 files under: its form is the caller's, so one
/// well-formed ARN serves every row.
const STREAM_ROLE: &str = "arn:aws:iam::000000000000:role/IoTStreamRole";

/// One stream the tables below create.
struct Row {
    /// The `streamId` the request line carries, also the listing's ordering key.
    id: &'static str,
    /// The `description` the create carries, where the row has one.
    description: Option<&'static str>,
}

/// The streams each table creates, in the order they are created — which is NEITHER
/// direction's listing order, so an order that holds by accident is caught.
///
/// The ids span the modelled `StreamId`: the shortest, mixed case, both separators its
/// pattern admits, a leading digit, and one id that is another's prefix.
const ROWS: [Row; 6] = [
    Row {
        id: "firmware",
        description: Some("the first firmware release"),
    },
    Row {
        id: "Firmware_v2-RC",
        description: None,
    },
    Row {
        id: "0-boot",
        description: Some("the boot loader"),
    },
    Row {
        id: "s",
        description: None,
    },
    Row {
        id: "firmware-extra",
        description: Some("the firmware overlay"),
    },
    Row {
        id: "zeta99",
        description: None,
    },
];

/// The ARN this plane mints for `stream_id`.
fn expected_arn(stream_id: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:stream/{stream_id}")
}

/// The ids [`ROWS`] must be listed in for `ascending_order`: the stream's id, in that
/// direction.
fn expected_order(ascending_order: bool) -> Vec<String> {
    let mut ids: Vec<String> = ROWS.iter().map(|row| row.id.to_string()).collect();
    ids.sort();
    if !ascending_order {
        ids.reverse();
    }
    ids
}

/// One emulator: the shared engine plus a router with this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// An emulator whose account holds every stream of [`ROWS`].
    async fn with_every_row() -> Self {
        let emulator = Self::new();
        for row in &ROWS {
            emulator.create(row.id, row.description).await;
        }
        emulator
    }

    async fn dispatch(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let host = format!("iot.{REGION}.amazonaws.com");
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("content-type", "application/json")
            // The credential scope names the `iot` signing name the model's
            // `aws.auth#sigv4` trait declares, which is what routes the request.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iot/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(payload)
            .expect("the stream request is well formed");
        Reply::of(self.router.dispatch(request).await)
    }

    /// Create the stream `stream_id` serves one file, and require it to succeed.
    async fn create(&self, stream_id: &str, description: Option<&str>) {
        let mut body = Map::new();
        body.insert(
            "files".to_string(),
            json!([{
                "fileId": 0,
                "s3Location": { "bucket": "firmware-images", "key": format!("{stream_id}.bin") },
            }]),
        );
        body.insert("roleArn".to_string(), json!(STREAM_ROLE));
        if let Some(description) = description {
            body.insert("description".to_string(), json!(description));
        }
        let reply = self
            .dispatch(
                "POST",
                &format!("/streams/{stream_id}"),
                Some(&Value::Object(body)),
            )
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {stream_id}: expected CreateStream to answer 200, got {} body {}",
            reply.status,
            reply.text()
        );
    }

    /// Apply one `UpdateStream` to `stream_id`, and require it to succeed.
    async fn update(&self, stream_id: &str, body: &Value) {
        let reply = self
            .dispatch("PUT", &format!("/streams/{stream_id}"), Some(body))
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {stream_id}: expected UpdateStream to answer 200, got {} body {}",
            reply.status,
            reply.text()
        );
    }

    /// One page of the listing: `GET /streams` with the query members the caller names.
    async fn list(
        &self,
        ascending_order: bool,
        max_results: Option<i32>,
        next_token: Option<&str>,
    ) -> Reply {
        let mut query = ::form_urlencoded::Serializer::new(String::new());
        query.append_pair(
            "isAscendingOrder",
            if ascending_order { "true" } else { "false" },
        );
        if let Some(max_results) = max_results {
            query.append_pair("maxResults", &max_results.to_string());
        }
        if let Some(next_token) = next_token {
            query.append_pair("nextToken", next_token);
        }
        self.dispatch("GET", &format!("/streams?{}", query.finish()), None)
            .await
    }

    /// One page of the listing, required to succeed: its entries and the token it issued.
    async fn page(
        &self,
        case: &str,
        ascending_order: bool,
        max_results: Option<i32>,
        next_token: Option<&str>,
    ) -> (Vec<Value>, Option<String>) {
        let reply = self.list(ascending_order, max_results, next_token).await;
        assert_eq!(
            reply.status,
            200,
            "case {case}: expected ListStreams to answer 200, got {} body {}",
            reply.status,
            reply.text()
        );
        let body = reply.json();
        let entries = body["streams"].as_array().cloned().unwrap_or_else(|| {
            panic!(
                "case {case}: expected a streams list, got {}",
                reply.text()
            )
        });
        let token = body["nextToken"].as_str().map(str::to_string);
        (entries, token)
    }

    /// Walk the whole listing at `max_results` per page, answering every entry in the
    /// order the pages reported them and the length of each page.
    async fn walk(
        &self,
        case: &str,
        ascending_order: bool,
        max_results: Option<i32>,
    ) -> (Vec<Value>, Vec<usize>) {
        let mut entries = Vec::new();
        let mut lengths = Vec::new();
        let mut token: Option<String> = None;
        // A listing of a bounded store terminates; the bound keeps a token chain that
        // never ends from looping forever.
        for _ in 0..ROWS.len().saturating_add(8) {
            let (page, next) = self
                .page(case, ascending_order, max_results, token.as_deref())
                .await;
            lengths.push(page.len());
            entries.extend(page);
            match next {
                None => return (entries, lengths),
                Some(next) => token = Some(next),
            }
        }
        panic!("case {case}: the token chain did not end after {lengths:?}");
    }

    /// What `DescribeStream` reports for `stream_id`.
    async fn describe(&self, case: &str, stream_id: &str) -> Value {
        let reply = self
            .dispatch("GET", &format!("/streams/{stream_id}"), None)
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {case}: expected DescribeStream to answer 200, got {} body {}",
            reply.status,
            reply.text()
        );
        reply.json()["streamInfo"].clone()
    }

    /// A `nextToken` ANOTHER listing of this service issued: the thing registry's, over a
    /// store holding more things than one page.
    async fn foreign_next_token(&self) -> String {
        for thing_name in ["thing-one", "thing-two"] {
            let reply = self
                .dispatch("POST", &format!("/things/{thing_name}"), Some(&json!({})))
                .await;
            assert_eq!(
                reply.status,
                200,
                "case setup: expected CreateThing to answer 200 for {thing_name}, got {} body {}",
                reply.status,
                reply.text()
            );
        }
        let reply = self.dispatch("GET", "/things?maxResults=1", None).await;
        assert_eq!(
            reply.status,
            200,
            "case setup: expected ListThings to answer 200, got {} body {}",
            reply.status,
            reply.text()
        );
        reply.json()["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case setup: ListThings issued no nextToken: {}", reply.text())
            })
            .to_string()
    }
}

/// A dispatched response, reduced to what the assertions read.
struct Reply {
    status: u16,
    body: Bytes,
}

impl Reply {
    fn of(response: http::Response<Bytes>) -> Self {
        Self {
            status: response.status().as_u16(),
            body: response.into_body(),
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("response body is not JSON ({e}): {}", self.text()))
    }

    /// The error code a restJson1 error response carries.
    fn error_code(&self) -> String {
        self.json()["__type"]
            .as_str()
            .unwrap_or_else(|| panic!("no __type in {}", self.text()))
            .to_string()
    }

    /// The message a restJson1 error response carries.
    fn error_message(&self) -> String {
        self.json()["message"]
            .as_str()
            .unwrap_or_else(|| panic!("no message in {}", self.text()))
            .to_string()
    }
}

/// The ids a page of entries reports, in the order it reported them.
fn listed_ids(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| entry["streamId"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[tokio::test]
async fn an_account_holding_no_stream_is_listed_empty() {
    let emulator = Emulator::new();

    for ascending_order in [true, false] {
        let case = format!("no stream, ascending={ascending_order}");
        let (entries, token) = emulator.page(&case, ascending_order, None, None).await;
        assert!(
            entries.is_empty(),
            "case {case}: expected an empty list, got {entries:?}"
        );
        assert_eq!(
            token, None,
            "case {case}: expected no nextToken, got {token:?}"
        );
    }
}

#[tokio::test]
async fn the_listing_reports_every_stream_as_its_summary_in_id_order() {
    let emulator = Emulator::with_every_row().await;

    for ascending_order in [true, false] {
        let case = format!("every row, ascending={ascending_order}");
        let (entries, token) = emulator.page(&case, ascending_order, None, None).await;
        assert_eq!(
            token, None,
            "case {case}: {} streams fit one page, so expected no nextToken, got {token:?}",
            ROWS.len()
        );

        // Each entry is the stream's identity and the version it stands at, projected from
        // the record the create persisted — and nothing beside them, whether or not the
        // stream carries a description.
        let expected: Vec<Value> = expected_order(ascending_order)
            .iter()
            .map(|stream_id| {
                json!({
                    "streamId": stream_id,
                    "streamArn": expected_arn(stream_id),
                    "streamVersion": 1,
                })
            })
            .collect();
        assert_eq!(
            entries, expected,
            "case {case}: expected the account's streams as StreamSummary in id order {:?}, \
             got {entries:?}",
            expected_order(ascending_order)
        );

        // The files, the role, the instants and the description stay with the
        // single-stream reader.
        for entry in &entries {
            let members: Vec<&String> = entry
                .as_object()
                .unwrap_or_else(|| panic!("case {case}: expected an object, got {entry:?}"))
                .keys()
                .collect();
            for absent in [
                "files",
                "roleArn",
                "createdAt",
                "lastUpdatedAt",
                "description",
            ] {
                assert!(
                    !members.iter().any(|member| *member == absent),
                    "case {case}: a listing entry reports only the summary members, got \
                     {members:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn every_page_size_walks_every_stream_exactly_once() {
    let emulator = Emulator::with_every_row().await;

    // Every page size from one to past the number of streams held, plus both published
    // bounds of the modelled `MaxResults` (range 1..250) and the absent member.
    let page_sizes: Vec<Option<i32>> = vec![
        Some(1),
        Some(2),
        Some(ROWS.len() as i32 - 1),
        Some(ROWS.len() as i32),
        Some(ROWS.len() as i32 + 1),
        Some(MAX_LIST_PAGE_SIZE),
        None,
    ];
    for ascending_order in [true, false] {
        for max_results in &page_sizes {
            let case = format!("maxResults={max_results:?} ascending={ascending_order}");
            let (entries, lengths) = emulator.walk(&case, ascending_order, *max_results).await;
            assert_eq!(
                listed_ids(&entries),
                expected_order(ascending_order),
                "case {case}: the pages must concatenate into the listing's order, each \
                 stream once, got pages of {lengths:?}"
            );

            let bound = max_results.unwrap_or(MAX_LIST_PAGE_SIZE) as usize;
            for (page_number, length) in lengths.iter().enumerate() {
                assert!(
                    *length <= bound,
                    "case {case}: page {page_number} holds {length} entries, more than the \
                     page bound {bound}"
                );
            }
            // Only the LAST page of a listing may be short: a token is issued while
            // streams remain, not instead of filling a page.
            for (page_number, length) in lengths
                .iter()
                .enumerate()
                .take(lengths.len().saturating_sub(1))
            {
                assert_eq!(
                    *length, bound,
                    "case {case}: page {page_number} is short at {length} entries while the \
                     listing continues"
                );
            }
        }
    }
}

#[tokio::test]
async fn every_listed_summary_agrees_with_describe_stream_after_an_update() {
    let emulator = Emulator::with_every_row().await;

    // The updates span what `UpdateStream` may move about a stream: the description alone,
    // the files alone (which the summary does not report, though the version it bumps is),
    // a stream given a description it did not have, and a stream left untouched.
    let updates: Vec<(&str, Value)> = vec![
        (
            "firmware",
            json!({ "description": "the first firmware release, revised" }),
        ),
        (
            "0-boot",
            json!({
                "files": [{
                    "fileId": 1,
                    "s3Location": { "bucket": "firmware-images", "key": "boot-v2.bin" },
                }],
            }),
        ),
        (
            "Firmware_v2-RC",
            json!({ "description": "a description this stream did not have" }),
        ),
    ];
    for (stream_id, body) in &updates {
        emulator.update(stream_id, body).await;
    }
    // One stream updated twice, so a version past the first increment is listed too.
    emulator
        .update("firmware", &json!({ "roleArn": STREAM_ROLE }))
        .await;

    for ascending_order in [true, false] {
        let case = format!("after the updates, ascending={ascending_order}");
        let (entries, _) = emulator.page(&case, ascending_order, None, None).await;
        assert_eq!(
            listed_ids(&entries),
            expected_order(ascending_order),
            "case {case}: an update moves no stream's place in the listing"
        );
        for entry in &entries {
            let stream_id = entry["streamId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: expected a streamId, got {entry:?}"))
                .to_string();
            let described = emulator.describe(&case, &stream_id).await;
            for member in ["streamId", "streamArn", "streamVersion"] {
                assert_eq!(
                    entry.get(member),
                    described.get(member),
                    "case {case} {stream_id}: the listing and DescribeStream must agree on \
                     {member}, got {:?} and {:?}",
                    entry.get(member),
                    described.get(member)
                );
            }
            // The description is the single-stream reader's to report, so a stream that
            // carries one after the update is still listed without it.
            assert_eq!(
                entry.get("description"),
                None,
                "case {case} {stream_id}: a listing entry reports no description, got {entry:?}"
            );
        }
    }

    // The updated streams are listed at the versions their writes left them at: two
    // updates on one, one on each of the others, none on the rest.
    let (entries, _) = emulator.page("versions", true, None, None).await;
    let listed_version = |stream_id: &str| -> i64 {
        entries
            .iter()
            .find(|entry| entry["streamId"].as_str() == Some(stream_id))
            .and_then(|entry| entry["streamVersion"].as_i64())
            .unwrap_or_else(|| panic!("case versions: {stream_id} is not listed: {entries:?}"))
    };
    for (stream_id, expected) in [
        ("firmware", 3),
        ("0-boot", 2),
        ("Firmware_v2-RC", 2),
        ("s", 1),
        ("zeta99", 1),
    ] {
        assert_eq!(
            listed_version(stream_id),
            expected,
            "case versions: expected {stream_id} at version {expected}, got {}",
            listed_version(stream_id)
        );
    }

    // The description the update wrote is still the stream's: the listing does not report
    // it, and the single-stream reader does.
    for (stream_id, description) in [
        ("firmware", "the first firmware release, revised"),
        ("Firmware_v2-RC", "a description this stream did not have"),
    ] {
        let described = emulator.describe("descriptions", stream_id).await;
        assert_eq!(
            described["description"].as_str(),
            Some(description),
            "case descriptions: expected DescribeStream to report {stream_id}'s stored \
             description, got {described:?}"
        );
    }
}

#[tokio::test]
async fn a_token_this_listing_did_not_issue_is_refused() {
    let emulator = Emulator::with_every_row().await;

    // A token of THIS listing, to alter: the one its first ascending page issues.
    let (_, issued) = emulator.page("issued", true, Some(1), None).await;
    let issued = issued.expect("case issued: expected a nextToken on a page of one");
    let mut flipped: Vec<char> = issued.chars().collect();
    flipped[0] = if flipped[0] == 'a' { 'b' } else { 'a' };
    let flipped: String = flipped.into_iter().collect();

    // A token the OTHER direction of this same listing issued: it names a position that
    // means something else there, so it resumes nothing.
    let (_, descending) = emulator.page("issued descending", false, Some(1), None).await;
    let descending = descending.expect("case issued descending: expected a nextToken");

    let cases: Vec<(&str, String)> = vec![
        ("not a token at all", "not-a-token".to_string()),
        ("an empty token", String::new()),
        // Hex of a payload with no listing scope in it, so the token decodes and still
        // names no listing.
        ("a token with no scope", ::hex::encode("firmware")),
        ("an altered token of this listing", flipped),
        ("the other direction's token", descending),
        // A token another listing of this service issued: the thing registry's.
        ("another listing's token", emulator.foreign_next_token().await),
    ];

    for (case, token) in cases {
        let reply = emulator.list(true, None, Some(&token)).await;
        assert_eq!(
            reply.status,
            400,
            "case {case}: expected ListStreams to refuse the token with 400, got {} body {}",
            reply.status,
            reply.text()
        );
        assert_eq!(
            reply.error_code(),
            "InvalidRequestException",
            "case {case}: expected the modelled InvalidRequestException, got {}",
            reply.text()
        );
        assert_eq!(
            reply.error_message(),
            "Invalid Token",
            "case {case}: expected the sentence this refusal states, got {}",
            reply.text()
        );
    }

    // The token THIS listing issued still resumes it, after every refusal.
    let (resumed, _) = emulator
        .page("the issued token", true, Some(1), Some(&issued))
        .await;
    assert_eq!(
        listed_ids(&resumed),
        vec![expected_order(true)[1].clone()],
        "case the issued token: expected the page after the first entry, got {resumed:?}"
    );
}

#[tokio::test]
async fn reading_the_listing_changes_nothing_a_later_caller_sees() {
    let emulator = Emulator::with_every_row().await;

    let (first, first_token) = emulator.page("first read", true, Some(2), None).await;
    let (second, second_token) = emulator.page("second read", true, Some(2), None).await;
    assert_eq!(
        (first, first_token),
        (second, second_token),
        "case repeated read: two identical listings must answer identically"
    );

    // And every stream is still readable, member for member, after the reads.
    for row in &ROWS {
        let described = emulator.describe(row.id, row.id).await;
        assert_eq!(
            described["streamArn"].as_str(),
            Some(expected_arn(row.id).as_str()),
            "case {}: expected the ARN the create minted after the listings, got {described:?}",
            row.id
        );
        assert_eq!(
            described["streamVersion"],
            json!(1),
            "case {}: a listing is no write, so the stream stays at version 1, got \
             {described:?}",
            row.id
        );
    }
}
