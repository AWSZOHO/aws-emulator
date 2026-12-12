// SPDX-License-Identifier: CC0-1.0

//! Opted-out destination numbers in an opt-out list, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rule under test: an opted-out destination number is a sub-resource of ONE opt-out
//! list the account holds, addressed by its E.164 number without regard to the optional
//! leading `+`, so `PutOptedOutNumber` persists it on that list and answers from what it
//! wrote, every later read of that list reports it unchanged and no other list reports it,
//! and a put naming a list the account does not hold persists nothing.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::ops::types::OPTED_OUT_FILTER_NAME_VALUES;
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "eu-west-1";

/// The account id every emulated ARN carries.
const ACCOUNT_ID: &str = emulator_server::EMULATOR_ACCOUNT_ID;

/// One opted-out number as a read reports it:
/// `(OptedOutNumber, OptedOutTimestamp, EndUserOptedOut)`.
type ReportedNumber = (String, i64, bool);

/// One emulator: the shared engine plus a router with only this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(sms_voice::EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and answer `(http status, parsed JSON body)`.
    async fn call(&self, operation: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            // The SigV4 credential scope is what routes the request to this service and
            // what names the region its ARNs carry.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation and require HTTP 200, reporting the body when it is not.
    async fn ok(&self, operation: &str, body: serde_json::Value) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// Create one opt-out list and answer its `OptOutListArn`.
    async fn create_list(&self, name: &str) -> String {
        let created = self
            .ok(
                "CreateOptOutList",
                serde_json::json!({"OptOutListName": name}),
            )
            .await;
        member(&created, "OptOutListArn")
    }

    /// Put one destination number on one opt-out list and require HTTP 200.
    async fn put_ok(&self, list: &str, number: &str) -> serde_json::Value {
        self.ok(
            "PutOptedOutNumber",
            serde_json::json!({"OptOutListName": list, "OptedOutNumber": number}),
        )
        .await
    }

    /// The whole unpaged `OptedOutNumbers` of one list, as it reports them.
    async fn described(&self, list: &str) -> Vec<ReportedNumber> {
        let body = self
            .ok(
                "DescribeOptedOutNumbers",
                serde_json::json!({"OptOutListName": list}),
            )
            .await;
        reported_numbers(&body)
    }
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// The wire error code of a failed call (`__type`, with any namespace prefix dropped).
fn error_code(body: &serde_json::Value) -> String {
    let raw = body
        .get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// One `OptedOutNumberInformation`-shaped object as this suite compares them.
fn reported_number(record: &serde_json::Value) -> ReportedNumber {
    (
        member(record, "OptedOutNumber"),
        record
            .get("OptedOutTimestamp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| panic!("expected an epoch-second OptedOutTimestamp in {record}")),
        record
            .get("EndUserOptedOut")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or_else(|| panic!("expected a boolean EndUserOptedOut in {record}")),
    )
}

/// The `OptedOutNumbers` list of a `DescribeOptedOutNumbers` response, in the order it
/// reports them.
fn reported_numbers(body: &serde_json::Value) -> Vec<ReportedNumber> {
    body.get("OptedOutNumbers")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected an OptedOutNumbers list in {body}"))
        .iter()
        .map(reported_number)
        .collect()
}

/// The destination numbers under test, spanning what `PhoneNumber`
/// (`smithy_query(query="shape",shape="PhoneNumber")`: `len 1..20`,
/// `^\+?[1-9][0-9]{1,18}$`) accepts: both spellings of the optional `+`, the shortest
/// number the pattern allows (two digits), the longest (nineteen), and ordinary E.164
/// numbers of several country codes.
const NUMBERS: &[(&str, &str)] = &[
    ("an E.164 number with the leading plus", "+12065550100"),
    ("the same shape without the plus", "447700900123"),
    ("the shortest number the pattern allows", "12"),
    (
        "the longest number the pattern allows",
        "+1234567890123456789",
    ),
    ("a number of another country code", "+5511987654321"),
];

/// Every number put on a list is persisted on it and read back as written: the put answers
/// from the record it wrote, and the unpaged read reports the same values afterwards.
#[tokio::test]
async fn every_put_number_is_read_back_as_written() {
    let emulator = Emulator::new();
    let list = "OptOuts";
    let arn = emulator.create_list(list).await;
    assert_eq!(
        arn,
        format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:opt-out-list/{list}"),
        "the list under test is addressed by this ARN"
    );

    let mut expected: Vec<ReportedNumber> = Vec::new();
    for (case, number) in NUMBERS {
        let answered = emulator.put_ok(list, number).await;
        let reported = reported_number(&answered);
        assert_eq!(
            (
                reported.0.as_str(),
                reported.2,
                member(&answered, "OptOutListName"),
                member(&answered, "OptOutListArn"),
            ),
            (*number, false, list.to_string(), arn.clone()),
            "case {case:?}: the put answers the number it stored on the named list, got \
             {answered}"
        );
        assert!(
            reported.1 > 0,
            "case {case:?}: expected an epoch-second OptedOutTimestamp, got {:?}",
            reported.1
        );
        expected.push(reported);
    }

    // The store is keyed by the number without its optional `+`, which is the order a read
    // reports them in.
    expected.sort_by_key(|reported| key_of(&reported.0));

    let described = emulator.described(list).await;
    assert_eq!(
        described, expected,
        "the read reports every stored number as the put wrote it, got {described:?}"
    );

    // The read reports the list it was asked about, by both of the list's own members.
    let body = emulator
        .ok(
            "DescribeOptedOutNumbers",
            serde_json::json!({"OptOutListName": &arn}),
        )
        .await;
    assert_eq!(
        (
            member(&body, "OptOutListName"),
            member(&body, "OptOutListArn"),
            reported_numbers(&body),
        ),
        (list.to_string(), arn.clone(), expected.clone()),
        "the list named by ARN reports the same numbers, got {body}"
    );
}

/// The optional leading `+` is not part of a number's identity: a second put of the same
/// number in the other spelling creates nothing further, so the list keeps one record with
/// the instant and the spelling the first put wrote.
#[tokio::test]
async fn the_optional_plus_is_not_part_of_a_numbers_identity() {
    let emulator = Emulator::new();
    let list = "OptOuts";
    emulator.create_list(list).await;

    // (case, as the first put spells it, as the second put spells it)
    let cases: &[(&str, &str, &str)] = &[
        ("plus then bare", "+12065550101", "12065550101"),
        ("bare then plus", "12065550102", "+12065550102"),
        ("the same spelling twice", "+12065550103", "+12065550103"),
    ];

    let mut expected: Vec<ReportedNumber> = Vec::new();
    for (case, first, second) in cases {
        let stored = reported_number(&emulator.put_ok(list, first).await);
        let again = reported_number(&emulator.put_ok(list, second).await);
        assert_eq!(
            again, stored,
            "case {case:?}: the second put reports the record the first one wrote, got \
             {again:?}"
        );
        expected.push(stored);
    }
    expected.sort_by_key(|reported| key_of(&reported.0));

    let described = emulator.described(list).await;
    assert_eq!(
        described, expected,
        "each number is held once however it is spelled, got {described:?}"
    );

    // Either spelling SELECTS the one record.
    for (case, first, second) in cases {
        for named in [first, second] {
            let body = emulator
                .ok(
                    "DescribeOptedOutNumbers",
                    serde_json::json!({"OptOutListName": list, "OptedOutNumbers": [named]}),
                )
                .await;
            let selected = reported_numbers(&body);
            let wanted: Vec<ReportedNumber> = expected
                .iter()
                .filter(|(number, _, _)| key_of(number) == key_of(named))
                .cloned()
                .collect();
            assert_eq!(
                selected, wanted,
                "case {case:?} selected by {named:?}: expected {wanted:?}, got {body}"
            );
        }
    }
}

/// An opted-out number belongs to the ONE list it was put on: another list of the same
/// account reports none of it.
#[tokio::test]
async fn numbers_are_scoped_to_the_list_they_were_put_on() {
    let emulator = Emulator::new();
    let first = "Promotions";
    let second = "Transactional";
    let first_arn = emulator.create_list(first).await;
    emulator.create_list(second).await;

    // The list is addressed by name on one put and by ARN on the other: both name the same
    // list, so both numbers land on it.
    let on_first = reported_number(&emulator.put_ok(first, "+12065550110").await);
    let on_first_by_arn = reported_number(&emulator.put_ok(&first_arn, "+12065550111").await);
    let on_second = reported_number(&emulator.put_ok(second, "+12065550112").await);

    let mut wanted = vec![on_first, on_first_by_arn];
    wanted.sort_by_key(|reported| key_of(&reported.0));
    assert_eq!(
        emulator.described(first).await,
        wanted,
        "the first list holds only the numbers put on it"
    );
    assert_eq!(
        emulator.described(second).await,
        vec![on_second],
        "the second list holds only the number put on it"
    );

    // A number of the other list is not one this list holds, so selecting it is the
    // modelled not-found.
    let (status, body) = emulator
        .call(
            "DescribeOptedOutNumbers",
            serde_json::json!({"OptOutListName": second, "OptedOutNumbers": ["+12065550110"]}),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ResourceNotFoundException"),
        "a number of another list is not found here, got {status} with {body}"
    );
}

/// `DescribeOptedOutNumbers` narrows what it reports: `OptedOutNumbers` selects in the
/// order named, `Filters` narrows on the record's own attribute, a page carries at most
/// `MaxResults` records and the pages concatenate to the unpaged list.
#[tokio::test]
async fn the_read_selects_filters_and_pages() {
    let emulator = Emulator::new();
    let list = "OptOuts";
    emulator.create_list(list).await;
    for (_, number) in NUMBERS {
        emulator.put_ok(list, number).await;
    }
    let all = emulator.described(list).await;
    assert_eq!(
        all.len(),
        NUMBERS.len(),
        "the list holds every number that was put on it, got {all:?}"
    );

    // `OptedOutNumbers` SELECTS, in the order the request names them.
    let selections: &[&[&str]] = &[
        &["12"],
        &["+12065550100", "12"],
        &["5511987654321", "447700900123", "+12"],
    ];
    for selection in selections {
        let body = emulator
            .ok(
                "DescribeOptedOutNumbers",
                serde_json::json!({"OptOutListName": list, "OptedOutNumbers": selection}),
            )
            .await;
        let wanted: Vec<ReportedNumber> = selection
            .iter()
            .map(|asked| {
                all.iter()
                    .find(|(number, _, _)| key_of(number) == key_of(asked))
                    .cloned()
                    .unwrap_or_else(|| panic!("the list holds a record for {asked:?}"))
            })
            .collect();
        assert_eq!(
            reported_numbers(&body),
            wanted,
            "selection {selection:?}: expected the named numbers in the order named, got {body}"
        );
    }

    // A selection naming a number the list does not hold is the modelled not-found, which
    // names the number the request named.
    for absent in ["+19995550123", "13"] {
        let (status, body) = emulator
            .call(
                "DescribeOptedOutNumbers",
                serde_json::json!({"OptOutListName": list, "OptedOutNumbers": [absent]}),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFoundException"),
            "selection {absent:?}: expected the modelled not-found, got {status} with {body}"
        );
        assert_eq!(
            (
                member(&body, "Message"),
                member(&body, "ResourceType"),
                member(&body, "ResourceId"),
            ),
            (
                format!(
                    "Resource Not Found - ResourceType=\"opted-out-number\" ResourceId=\"{absent}\""
                ),
                "opted-out-number".to_string(),
                absent.to_string(),
            ),
            "selection {absent:?}: the refusal names the number the request named, got {body}"
        );
    }

    // `Filters` narrows on the record's own attribute; the one filter name is the model's
    // `OptedOutFilterName` enum (`smithy_query(query="shape",shape="OptedOutFilterName")`),
    // re-exported as `OPTED_OUT_FILTER_NAME_VALUES`. A number the ACCOUNT opted out is not
    // one the end user asked to be removed, so only `false` selects these records.
    assert_eq!(
        OPTED_OUT_FILTER_NAME_VALUES,
        &["end-user-opted-out"],
        "this read filters on the modelled filter names"
    );
    for (value, wanted) in [("false", all.clone()), ("true", Vec::new())] {
        let body = emulator
            .ok(
                "DescribeOptedOutNumbers",
                serde_json::json!({
                    "OptOutListName": list,
                    "Filters": [{"Name": OPTED_OUT_FILTER_NAME_VALUES[0], "Values": [value]}],
                }),
            )
            .await;
        assert_eq!(
            reported_numbers(&body),
            wanted,
            "filter end-user-opted-out={value}: expected {wanted:?}, got {body}"
        );
    }

    // Pages of any size concatenate to the unpaged list, and the last page carries no
    // cursor. `MaxResults` is modelled range 1..100.
    for page_size in [1_usize, 2, 4, 100] {
        let mut walked: Vec<ReportedNumber> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut request = serde_json::json!({
                "OptOutListName": list,
                "MaxResults": page_size,
            });
            if let Some(cursor) = &token {
                request["NextToken"] = serde_json::json!(cursor);
            }
            let body = emulator.ok("DescribeOptedOutNumbers", request).await;
            let page = reported_numbers(&body);
            assert!(
                page.len() <= page_size,
                "page size {page_size}: a page holds at most that many, got {page:?}"
            );
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= all.len() + 1,
                "page size {page_size}: paging must terminate, walked {walked:?}"
            );
            match body.get("NextToken").and_then(serde_json::Value::as_str) {
                Some(cursor) => token = Some(cursor.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, all,
            "page size {page_size}: the pages concatenate to the unpaged list, got {walked:?}"
        );
    }

    // A cursor this service did not issue is refused rather than silently driving paging.
    let (status, body) = emulator
        .call(
            "DescribeOptedOutNumbers",
            serde_json::json!({"OptOutListName": list, "NextToken": "not-a-cursor"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str(), member(&body, "Reason")),
        (400, "ValidationException", "INVALID_NEXT_TOKEN".to_string()),
        "a made-up NextToken is refused, got {status} with {body}"
    );
}

/// A put or a read naming an opt-out list the account does not hold is the modelled
/// not-found, in both forms the member accepts, and the refusal persists nothing.
#[tokio::test]
async fn a_call_naming_a_list_the_account_does_not_hold_is_not_found() {
    let emulator = Emulator::new();
    // A list with a number on it throughout, so the refusals are about the list named
    // rather than about an empty store.
    let held = "OptOuts";
    emulator.create_list(held).await;
    let before = vec![reported_number(&emulator.put_ok(held, "+12065550120").await)];

    let absent = "Unused";
    // (case, how the request names the list). An `OptOutListNameOrArn` names a list by
    // name or by the ARN built around that name; both name the same missing list.
    let cases: &[(&str, String)] = &[
        ("a bare list name", absent.to_string()),
        (
            "an opt-out list ARN",
            format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:opt-out-list/{absent}"),
        ),
    ];
    for (case, named) in cases {
        let requests = [
            (
                "PutOptedOutNumber",
                serde_json::json!({
                    "OptOutListName": named,
                    "OptedOutNumber": "+12065550121",
                }),
            ),
            (
                "DescribeOptedOutNumbers",
                serde_json::json!({"OptOutListName": named}),
            ),
        ];
        for (operation, request) in requests {
            let (status, body) = emulator.call(operation, request).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case:?} on {operation}: expected the modelled not-found, got {status} \
                 with {body}"
            );
            assert_eq!(
                (
                    member(&body, "Message"),
                    member(&body, "ResourceType"),
                    member(&body, "ResourceId"),
                ),
                (
                    format!(
                        "Resource Not Found - ResourceType=\"opt-out-list\" ResourceId=\"{absent}\""
                    ),
                    "opt-out-list".to_string(),
                    absent.to_string(),
                ),
                "case {case:?} on {operation}: the refusal names the list the request named, \
                 got {body}"
            );
        }
    }

    // Nothing was written: the list the account does hold is as it was, and creating the
    // list the refusals named finds it empty.
    assert_eq!(
        emulator.described(held).await,
        before,
        "a refused put leaves the account's own list as it was"
    );
    emulator.create_list(absent).await;
    assert_eq!(
        emulator.described(absent).await,
        Vec::new(),
        "the refused puts persisted nothing under the list they named"
    );
}

/// The key one record is held under: the number without its optional leading `+`, which is
/// also the order a read reports a list's records in.
fn key_of(number: &str) -> String {
    number.strip_prefix('+').unwrap_or(number).to_string()
}
