// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the TEXT every identifier this service mints takes.
//!
//! The rule under test: an identifier the service mints for a caller — the id segment of
//! an `exportArn`, and the `clientToken` a request that names none is answered with — is
//! the sixteen bytes the store derived rendered as UUID text by the one shared renderer
//! ([`service_common::uuid_from_random_bytes`]), on every shape of request and however
//! many identifiers one emulator mints.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! the text a signed AWS SDK request observes, for both of the operation's minted values
//! and for the one a read reports back.
//!
//! What this suite adds beside [`crate::domain_export_lifecycle`], which already pins that
//! rendering for `StartDomainExport` with a layout check written out by hand
//! (`is_minted_id`) and asserts that no two starts mint the same identifier: the text is
//! compared against the SHARED renderer's own output rather than against a second
//! hand-written copy of the group lengths and nibble ranges, so no assertion here can agree
//! with a drifted copy of the layout. Migrating that sibling's checker onto the renderer
//! would mean editing an existing test, which this refactor may not do; it is left to a
//! change of its own.

use serde_json::{json, Value};

use service_com_amazonaws_simpledbv2_simpledbv2::state::UUID_LEN;

use crate::domain_export_lifecycle::{emulator_with_domains, member, ok_call};

/// The bucket every start below exports to — a name the modelled `S3BucketName` pattern
/// `^[a-z0-9A-Z]+[\.\-\w]*[a-z0-9A-Z]+$` admits, so no row is refused on it.
const BUCKET: &str = "minted-identifier-bucket";

/// One request `StartDomainExport` is driven with: the domain it exports, the optional
/// members it carries, and whether it names a `clientToken` of its own.
#[derive(Debug, Clone, Copy)]
struct Row {
    name: &'static str,
    domain_name: &'static str,
    /// A `clientToken` the CALLER supplies, which the service echoes instead of minting.
    client_token: Option<&'static str>,
    s3_key_prefix: Option<&'static str>,
    s3_sse_algorithm: Option<&'static str>,
}

impl Row {
    /// The request body, carrying only the members this row supplies.
    fn body(&self) -> Value {
        let mut request = json!({
            "domainName": self.domain_name,
            "s3Bucket": BUCKET,
        });
        let object = request.as_object_mut().expect("a JSON object");
        for (name, value) in [
            ("clientToken", self.client_token),
            ("s3KeyPrefix", self.s3_key_prefix),
            ("s3SseAlgorithm", self.s3_sse_algorithm),
        ] {
            if let Some(value) = value {
                object.insert(name.to_string(), Value::String(value.to_string()));
            }
        }
        request
    }
}

/// The rows the rule is asserted over: they differ in the optional members the request
/// carries, in whether the `clientToken` is the caller's or minted, and — through the
/// repeated domain — in how many identifiers one store has already minted when the row
/// runs. The `s3SseAlgorithm` values are the modelled `S3SseAlgorithm` enum's own
/// (source: `smithy_query(query="shape",shape="S3SseAlgorithm")`).
const ROWS: &[Row] = &[
    Row {
        name: "only the required members",
        domain_name: "minted-first",
        client_token: None,
        s3_key_prefix: None,
        s3_sse_algorithm: None,
    },
    Row {
        name: "a second export of the same domain",
        domain_name: "minted-first",
        client_token: None,
        s3_key_prefix: Some("dumps/"),
        s3_sse_algorithm: None,
    },
    Row {
        name: "SSE-S3",
        domain_name: "minted.second",
        client_token: None,
        s3_key_prefix: None,
        s3_sse_algorithm: Some("AES256"),
    },
    Row {
        name: "SSE-KMS and a key prefix",
        domain_name: "minted_third",
        client_token: None,
        s3_key_prefix: Some("tenant/7/"),
        s3_sse_algorithm: Some("KMS"),
    },
    Row {
        name: "a clientToken the caller supplies",
        domain_name: "minted-fourth",
        client_token: Some("caller-chosen-token"),
        s3_key_prefix: None,
        s3_sse_algorithm: None,
    },
];

/// Assert that `identifier` is what the ONE shared renderer makes of sixteen bytes: take
/// the identifier's own hexadecimal digits back to those bytes and render them again
/// through [`service_common::uuid_from_random_bytes`], which must reproduce the very text
/// the service put on the wire.
///
/// That single comparison pins every half of the layout at once — the version-4 and RFC
/// 4122 variant bits (bytes whose bits differ render differently), the `8-4-4-4-12` group
/// boundaries and the lower case, because the renderer writes exactly one text for any
/// sixteen bytes. Nothing here spells out a bit mask or a group boundary of its own, so
/// the assertion cannot agree with a drifted copy of the layout.
fn assert_minted_uuid(case: &str, what: &str, identifier: &str) {
    assert_eq!(
        identifier.len(),
        UUID_LEN,
        "case {case:?}: expected a {UUID_LEN}-character {what}, got {identifier:?}"
    );
    let digits = identifier.replace('-', "");
    let decoded = ::hex::decode(&digits).unwrap_or_else(|error| {
        panic!("case {case:?}: {what} {identifier:?} is not hexadecimal: {error}")
    });
    let bytes: [u8; 16] = decoded.as_slice().try_into().unwrap_or_else(|_| {
        panic!(
            "case {case:?}: expected 16 bytes of hexadecimal in {what} {identifier:?}, got {}",
            decoded.len()
        )
    });
    let rendered = ::service_common::uuid_from_random_bytes(bytes);
    assert_eq!(
        rendered, identifier,
        "case {case:?}: the {what} on the wire must be what the shared renderer makes of \
         its own bytes; expected {rendered:?}, got {identifier:?}"
    );
}

/// Every identifier `StartDomainExport` mints — the `exportArn`'s id segment and a
/// generated `clientToken` — is what the shared renderer makes of its own sixteen bytes, and
/// the read reports back exactly the text the start answered.
#[tokio::test]
async fn every_minted_identifier_is_a_version_4_uuid() {
    let domains: Vec<&str> = ROWS.iter().map(|row| row.domain_name).collect();
    let router = emulator_with_domains(&domains);

    for row in ROWS {
        let case = row.name;
        let started = ok_call(&router, "StartDomainExport", &row.body()).await;

        let export_arn = member(&started, "exportArn")
            .unwrap_or_else(|| panic!("case {case:?}: no exportArn in {started:?}"));
        // The id is the ARN's last path segment, read here rather than through the sibling
        // suite's private reader of the same segment.
        let export_id = export_arn
            .rsplit_once('/')
            .map_or_else(|| export_arn.clone(), |(_, id)| id.to_string());
        assert_minted_uuid(case, "export id", &export_id);

        let client_token = member(&started, "clientToken")
            .unwrap_or_else(|| panic!("case {case:?}: no clientToken in {started:?}"));
        match row.client_token {
            // A caller's own token is ECHOED, never replaced by a minted one.
            Some(supplied) => assert_eq!(
                client_token, supplied,
                "case {case:?}: a request naming a clientToken keeps it; expected \
                 {supplied:?}, got {client_token:?}"
            ),
            None => {
                assert_minted_uuid(case, "clientToken", &client_token);
            }
        }

        // The round trip: the read reports the identifiers the start answered, verbatim.
        let fetched = ok_call(&router, "GetExport", &json!({ "exportArn": export_arn })).await;
        for (name, expected) in [
            ("exportArn", export_arn.clone()),
            ("clientToken", client_token.clone()),
        ] {
            let actual = member(&fetched, name);
            assert_eq!(
                actual.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: GetExport's {name} must be the stored text; expected \
                 {expected:?}, got {actual:?} in {fetched:?}"
            );
        }
    }
}
