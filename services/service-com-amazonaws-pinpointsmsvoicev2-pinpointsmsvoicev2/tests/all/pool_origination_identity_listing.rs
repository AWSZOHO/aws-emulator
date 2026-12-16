// SPDX-License-Identifier: CC0-1.0

//! `ListPoolOriginationIdentities` reports the origination identities the pool really holds,
//! end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rules under test:
//!
//! * the report is the pool's CURRENT membership, read off the identities that point at the
//!   pool: an identity the pool was created around, every identity later associated with it,
//!   and none that was taken back out — with each identity's members read off its own stored
//!   record, as the matching `DescribePhoneNumbers` reports them;
//! * `Filters` narrows it, every filter having to match (AND) and any value within one filter
//!   matching (OR), over each attribute `PoolOriginationIdentitiesFilterName` declares;
//! * `MaxResults` and `NextToken` page the report over a stable order, so the pages
//!   concatenate to the whole membership exactly once, and a cursor this service did not
//!   issue is refused;
//! * a `PoolId` the account holds no pool under — in either of the forms a `PoolIdOrArn`
//!   takes — is the modelled not-found.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::collections::BTreeSet;
use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "eu-west-1";

/// The `MessageType` the numbers these tests lease carry, which is therefore the one a pool
/// created around one of them inherits — and the one every identity joining it must hold.
const MESSAGE_TYPE: &str = "TRANSACTIONAL";

/// One emulator: a router with only this service mounted.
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

    /// Lease one phone number for `iso_country_code` with `capabilities`, answering the
    /// `PhoneNumberId` it was minted under.
    async fn lease(&self, iso_country_code: &str, capabilities: &[&str]) -> String {
        let leased = self
            .ok(
                "RequestPhoneNumber",
                serde_json::json!({
                    "IsoCountryCode": iso_country_code,
                    "MessageType": MESSAGE_TYPE,
                    "NumberCapabilities": capabilities,
                    "NumberType": "SIMULATOR",
                }),
            )
            .await;
        member(&leased, "PhoneNumberId")
    }

    /// Open a pool around one origination identity, answering `(PoolId, PoolArn)`.
    async fn create_pool(&self, identity: &str) -> (String, String) {
        let created = self
            .ok(
                "CreatePool",
                serde_json::json!({
                    "OriginationIdentity": identity,
                    "MessageType": MESSAGE_TYPE,
                }),
            )
            .await;
        (member(&created, "PoolId"), member(&created, "PoolArn"))
    }

    /// Make one identity an origination identity of the pool.
    async fn associate(&self, pool_id: &str, identity: &str) {
        self.ok(
            "AssociateOriginationIdentity",
            serde_json::json!({"PoolId": pool_id, "OriginationIdentity": identity}),
        )
        .await;
    }

    /// Take one identity back out of the pool.
    async fn disassociate(&self, pool_id: &str, identity: &str) {
        self.ok(
            "DisassociateOriginationIdentity",
            serde_json::json!({"PoolId": pool_id, "OriginationIdentity": identity}),
        )
        .await;
    }

    /// List one pool's origination identities, answering `(http status, body)` either way.
    async fn list(&self, body: serde_json::Value) -> (u16, serde_json::Value) {
        self.call("ListPoolOriginationIdentities", body).await
    }

    /// One page of a pool's identities, requiring the read to be accepted.
    async fn listed_page(&self, body: serde_json::Value) -> serde_json::Value {
        self.ok("ListPoolOriginationIdentities", body).await
    }

    /// The identities the pool `pool_id` holds, as one unpaged read reports them.
    async fn listed(&self, pool_id: &str) -> serde_json::Value {
        self.ok(
            "ListPoolOriginationIdentities",
            serde_json::json!({"PoolId": pool_id}),
        )
        .await
    }

    /// One leased number as `DescribePhoneNumbers` reports it, which is the record every
    /// other read of that number has to agree with.
    async fn described_number(&self, phone_number_id: &str) -> serde_json::Value {
        let described = self
            .ok(
                "DescribePhoneNumbers",
                serde_json::json!({"PhoneNumberIds": [phone_number_id]}),
            )
            .await;
        let numbers = described
            .get("PhoneNumbers")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("expected a PhoneNumbers list in {described}"));
        assert_eq!(
            numbers.len(),
            1,
            "DescribePhoneNumbers of {phone_number_id} reports exactly that number, got \
             {described}"
        );
        numbers[0].clone()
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

/// The `OriginationIdentities` entries a report carries, in its order.
fn reported_identities(body: &serde_json::Value) -> Vec<serde_json::Value> {
    body.get("OriginationIdentities")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected an OriginationIdentities list in {body}"))
        .clone()
}

/// The `OriginationIdentity` of every entry a report carries, in its order.
fn reported_ids(body: &serde_json::Value) -> Vec<String> {
    reported_identities(body)
        .iter()
        .map(|entry| member(entry, "OriginationIdentity"))
        .collect()
}

/// The report's entries as a set, so a test can state WHICH identities are in a pool without
/// pinning the order the store happens to walk them in.
fn reported_id_set(body: &serde_json::Value) -> BTreeSet<String> {
    reported_ids(body).into_iter().collect()
}

/// A set of identity ids, for comparison against a report.
fn id_set(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| (*id).to_string()).collect()
}

/// The report is the pool's current membership, and every member of every entry is the
/// stored number's own.
#[tokio::test]
async fn a_pool_reports_the_origination_identities_it_holds() {
    let emulator = Emulator::new();
    let first = emulator.lease("US", &["SMS"]).await;
    let second = emulator.lease("CA", &["SMS", "VOICE"]).await;
    let third = emulator.lease("US", &["VOICE"]).await;
    let (pool_id, pool_arn) = emulator.create_pool(&first).await;

    // Rows differing along the membership the pool holds when it is read, which is what the
    // rule generalises over: the identity it was created around, identities associated
    // afterwards, and one taken back out again.
    let mut expected: Vec<String> = vec![first.clone()];
    let steps: &[(&str, &str, &str)] = &[
        ("the identity the pool was created around", "read", ""),
        ("one identity associated afterwards", "associate", &second),
        ("a second identity associated afterwards", "associate", &third),
        (
            "an identity taken back out of the pool",
            "disassociate",
            &second,
        ),
    ];
    for (case, step, identity) in steps {
        match *step {
            "associate" => {
                emulator.associate(&pool_id, identity).await;
                expected.push((*identity).to_string());
            }
            "disassociate" => {
                emulator.disassociate(&pool_id, identity).await;
                expected.retain(|held| held != identity);
            }
            _ => {}
        }
        let report = emulator.listed(&pool_id).await;
        let actual = reported_id_set(&report);
        let wanted: BTreeSet<String> = expected.iter().cloned().collect();
        assert_eq!(
            actual, wanted,
            "case {case:?}: expected the pool to report {wanted:?}, got {actual:?}"
        );
        assert_eq!(
            member(&report, "PoolId"),
            pool_id,
            "case {case:?}: expected the report to name the pool {pool_id}, got {report}"
        );
        assert_eq!(
            member(&report, "PoolArn"),
            pool_arn,
            "case {case:?}: expected the report to name the pool ARN {pool_arn}, got {report}"
        );
        assert!(
            report.get("NextToken").is_none(),
            "case {case:?}: an unpaged report of {} identities carries no cursor, got {report}",
            expected.len()
        );
    }

    // Every member of an entry is the stored number's own, so the report and the matching
    // describe cannot disagree.
    let report = emulator.listed(&pool_id).await;
    for identity in &expected {
        let described = emulator.described_number(identity).await;
        let entry = reported_identities(&report)
            .into_iter()
            .find(|entry| member(entry, "OriginationIdentity") == *identity)
            .unwrap_or_else(|| panic!("expected an entry for {identity} in {report}"));
        for (reported, described_as) in [
            ("OriginationIdentityArn", "PhoneNumberArn"),
            ("PhoneNumber", "PhoneNumber"),
            ("IsoCountryCode", "IsoCountryCode"),
        ] {
            let actual = member(&entry, reported);
            let expected_value = member(&described, described_as);
            assert_eq!(
                actual, expected_value,
                "case {identity:?}: expected {reported} to be the stored {described_as} \
                 {expected_value:?}, got {actual:?}"
            );
        }
        let capabilities = entry
            .get("NumberCapabilities")
            .unwrap_or_else(|| panic!("expected NumberCapabilities in {entry}"));
        let described_capabilities = described
            .get("NumberCapabilities")
            .unwrap_or_else(|| panic!("expected NumberCapabilities in {described}"));
        assert_eq!(
            capabilities, described_capabilities,
            "case {identity:?}: expected the stored capabilities {described_capabilities}, got \
             {capabilities}"
        );
    }

    // The pool is addressed by either of the forms a `PoolIdOrArn` takes, and both reach the
    // same pool, reporting the same membership.
    let by_id = reported_id_set(&emulator.listed(&pool_id).await);
    for (case, addressed) in [("by PoolId", &pool_id), ("by PoolArn", &pool_arn)] {
        let report = emulator.listed(addressed).await;
        let actual = reported_id_set(&report);
        assert_eq!(
            actual, by_id,
            "case {case:?}: expected the pool's membership {by_id:?}, got {actual:?}"
        );
    }
}

/// `Filters` narrows the report: every filter must match, any value within one filter does.
#[tokio::test]
async fn filters_narrow_the_reported_identities() {
    let emulator = Emulator::new();
    let sms_us = emulator.lease("US", &["SMS"]).await;
    let both_ca = emulator.lease("CA", &["SMS", "VOICE"]).await;
    let voice_us = emulator.lease("US", &["VOICE"]).await;
    let (pool_id, _) = emulator.create_pool(&sms_us).await;
    emulator.associate(&pool_id, &both_ca).await;
    emulator.associate(&pool_id, &voice_us).await;

    // The attributes a filter can name are exactly the model's
    // `PoolOriginationIdentitiesFilterName` enum, re-exported as
    // `crate::ops::types::POOL_ORIGINATION_IDENTITIES_FILTER_NAME_VALUES`; both of them are
    // exercised here, singly and together, including a value no identity carries.
    let cases: &[(&str, serde_json::Value, &[&str])] = &[
        (
            "one country",
            serde_json::json!([{"Name": "iso-country-code", "Values": ["US"]}]),
            &[&sms_us, &voice_us],
        ),
        (
            "the other country",
            serde_json::json!([{"Name": "iso-country-code", "Values": ["CA"]}]),
            &[&both_ca],
        ),
        (
            "either country (OR within one filter)",
            serde_json::json!([{"Name": "iso-country-code", "Values": ["US", "CA"]}]),
            &[&sms_us, &both_ca, &voice_us],
        ),
        (
            "a country no identity was leased for",
            serde_json::json!([{"Name": "iso-country-code", "Values": ["GB"]}]),
            &[],
        ),
        (
            "one capability",
            serde_json::json!([{"Name": "number-capability", "Values": ["SMS"]}]),
            &[&sms_us, &both_ca],
        ),
        (
            "the other capability",
            serde_json::json!([{"Name": "number-capability", "Values": ["VOICE"]}]),
            &[&both_ca, &voice_us],
        ),
        (
            "a capability no identity holds",
            serde_json::json!([{"Name": "number-capability", "Values": ["RCS"]}]),
            &[],
        ),
        (
            "country and capability (AND across filters)",
            serde_json::json!([
                {"Name": "iso-country-code", "Values": ["US"]},
                {"Name": "number-capability", "Values": ["VOICE"]},
            ]),
            &[&voice_us],
        ),
        (
            "two filters no identity satisfies together",
            serde_json::json!([
                {"Name": "iso-country-code", "Values": ["CA"]},
                {"Name": "number-capability", "Values": ["RCS"]},
            ]),
            &[],
        ),
    ];
    for (case, filters, wanted) in cases {
        let (status, report) = emulator
            .list(serde_json::json!({"PoolId": pool_id, "Filters": filters}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {report}"
        );
        let actual = reported_id_set(&report);
        let expected = id_set(wanted);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// `MaxResults` and `NextToken` page the report, and a cursor this service did not issue is
/// refused.
#[tokio::test]
async fn the_report_pages_over_the_pools_identities() {
    let emulator = Emulator::new();
    let first = emulator.lease("US", &["SMS"]).await;
    let (pool_id, _) = emulator.create_pool(&first).await;
    let mut held = vec![first];
    for _ in 0..3 {
        let identity = emulator.lease("US", &["SMS"]).await;
        emulator.associate(&pool_id, &identity).await;
        held.push(identity);
    }
    let whole: Vec<String> = reported_ids(&emulator.listed(&pool_id).await);
    assert_eq!(
        whole.len(),
        held.len(),
        "the unpaged report carries every identity in the pool, got {whole:?}"
    );

    // Rows differing along the page size, which is what paging generalises over: one entry
    // per page, several, and a page bigger than the whole membership.
    for page_size in [1_usize, 2, 3, 4, 5] {
        let mut walked: Vec<String> = Vec::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0_usize;
        loop {
            let mut body = serde_json::json!({"PoolId": pool_id, "MaxResults": page_size});
            if let Some(token) = cursor.as_deref() {
                body["NextToken"] = serde_json::json!(token);
            }
            let report = emulator.listed_page(body).await;
            let page = reported_ids(&report);
            assert!(
                page.len() <= page_size,
                "case {page_size:?} per page: expected at most {page_size} entries, got {page:?}"
            );
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= held.len() + 1,
                "case {page_size:?} per page: paging did not terminate, walked {walked:?}"
            );
            match report.get("NextToken").and_then(serde_json::Value::as_str) {
                Some(token) => cursor = Some(token.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, whole,
            "case {page_size:?} per page: expected the pages to concatenate to {whole:?}, got \
             {walked:?}"
        );
    }

    // A cursor this service did not issue drives no paging: it is refused as the invalid
    // member it is.
    for case in ["not-a-cursor", "poollist-00000000"] {
        let (status, body) = emulator
            .list(serde_json::json!({"PoolId": pool_id, "NextToken": case}))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected ValidationException, got {code} with {body}"
        );
    }
}

/// A `PoolId` the account holds no pool under is the modelled not-found, whichever form it
/// is named in.
#[tokio::test]
async fn a_pool_the_account_does_not_hold_is_not_found() {
    let emulator = Emulator::new();
    let identity = emulator.lease("US", &["SMS"]).await;
    let (pool_id, pool_arn) = emulator.create_pool(&identity).await;
    // The pool is removed, so every form that named it now names nothing.
    emulator
        .ok("DeletePool", serde_json::json!({"PoolId": pool_id}))
        .await;

    // Rows differing along the form the missing pool is named in, which is what
    // `PoolIdOrArn` generalises over.
    let cases: &[(&str, &str)] = &[
        ("a pool id nothing was ever minted under", "pool-0123456789abcdef0123456789abcdef"),
        ("the id of a pool that was deleted", &pool_id),
        ("the ARN of a pool that was deleted", &pool_arn),
        ("a phone number, which is not a pool", &identity),
    ];
    for (case, named) in cases {
        let (status, body) = emulator.list(serde_json::json!({"PoolId": named})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {code} with {body}"
        );
        let resource_id = member(&body, "ResourceId");
        assert_eq!(
            resource_id,
            named_resource(named),
            "case {case:?}: expected the refusal to name the resource the request named, got \
             {body}"
        );
    }
}

/// The `ResourceId` a refusal names the request's `PoolId` by: an ARN addresses a resource by
/// the id in its last path segment, a bare identifier is itself.
fn named_resource(named: &str) -> String {
    if named.starts_with("arn:") {
        named.rsplit('/').next().unwrap_or(named).to_string()
    } else {
        named.to_string()
    }
}
