// SPDX-License-Identifier: CC0-1.0

//! The continuation token the SCHEMA REGISTRY's paginated reads hand out, and what they make
//! of a value they did not hand out.
//!
//! RULE: a `NextToken` of this surface is an opaque handle the read ITSELF issued for one
//! position of one listing, so a value this endpoint did not issue for that listing names no
//! position and is refused with 400 `InvalidInputException` stating the registry's own
//! sentence, which names the token as submitted. A token the read did issue resumes exactly
//! where the page it was handed out with stopped.
//!
//! The rows differ along what the rule generalises over: which paginated read is called, and
//! what kind of value stands in for a token — a value a caller assembled, a plain name of a
//! listed record, a handle of the right shape, the empty string, and a handle another of these
//! reads issued.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{messages, DEFAULT_REGISTRY_NAME};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The registry whose schema sets and versions the listings below page over.
const REGISTRY: &str = "paged-registry";

/// The schema set whose versions and metadata they page over.
const SCHEMA: &str = "paged-schema";

/// Three Avro records, so one schema set holds three versions: each adds one optional field,
/// which the `NONE` compatibility mode admits whatever it is.
fn avro(version: usize) -> String {
    let mut fields = vec![r#"{"name":"id","type":"string"}"#.to_string()];
    for field in 1..version {
        fields.push(format!(
            r#"{{"name":"f{field}","type":["null","string"],"default":null}}"#
        ));
    }
    format!(
        r#"{{"type":"record","name":"User","fields":[{}]}}"#,
        fields.join(",")
    )
}

/// An emulator holding three registries, three schema sets in [`REGISTRY`], three versions of
/// [`SCHEMA`] and three metadata pairs on its first version — enough for every read below to
/// serve more than one page — and the `SchemaVersionId` of that first version.
async fn emulator_holding_three_of_everything() -> (MultiServiceRouter, String) {
    let router = emulator();
    for registry in ["aaa-registry", REGISTRY, "zzz-registry"] {
        ok(
            &router,
            "CreateRegistry",
            &json!({ "RegistryName": registry }),
        )
        .await;
    }
    let created = ok(
        &router,
        "CreateSchema",
        &json!({
            "RegistryId": { "RegistryName": REGISTRY },
            "SchemaName": SCHEMA,
            "DataFormat": "AVRO",
            "Compatibility": "NONE",
            "SchemaDefinition": avro(1),
        }),
    )
    .await;
    let version_id = created["SchemaVersionId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must report a version id, got {created}"))
        .to_string();
    for version in 2..=3 {
        ok(
            &router,
            "RegisterSchemaVersion",
            &json!({
                "SchemaId": { "RegistryName": REGISTRY, "SchemaName": SCHEMA },
                "SchemaDefinition": avro(version),
            }),
        )
        .await;
    }
    for other in ["aaa-schema", "zzz-schema"] {
        ok(
            &router,
            "CreateSchema",
            &json!({
                "RegistryId": { "RegistryName": REGISTRY },
                "SchemaName": other,
                "DataFormat": "AVRO",
                "Compatibility": "NONE",
                "SchemaDefinition": avro(1),
            }),
        )
        .await;
    }
    for (key, value) in [("owner", "orders"), ("steward", "analytics"), ("tier", "gold")] {
        ok(
            &router,
            "PutSchemaVersionMetadata",
            &json!({
                "SchemaVersionId": version_id,
                "MetadataKeyValue": { "MetadataKey": key, "MetadataValue": value },
            }),
        )
        .await;
    }
    (router, version_id)
}

/// The paginated reads of this surface, each with the members it needs beside its page size
/// and the member its page of records comes back under.
fn paginated_reads(version_id: &str) -> Vec<(&'static str, Value, &'static str)> {
    vec![
        ("ListRegistries", json!({}), "Registries"),
        ("ListSchemas", json!({}), "Schemas"),
        (
            "ListSchemaVersions",
            json!({ "SchemaId": { "RegistryName": REGISTRY, "SchemaName": SCHEMA } }),
            "Schemas",
        ),
        (
            "QuerySchemaVersionMetadata",
            json!({ "SchemaVersionId": version_id }),
            "MetadataInfoMap",
        ),
    ]
}

/// How many records one answer reports, whether the read's page comes back as a list or as a
/// map.
fn page_size(case: &str, page: &Value, member: &str) -> usize {
    let reported = page
        .get(member)
        .unwrap_or_else(|| panic!("case {case}: the read must report {member}, got {page}"));
    reported
        .as_array()
        .map(Vec::len)
        .or_else(|| reported.as_object().map(serde_json::Map::len))
        .unwrap_or_else(|| panic!("case {case}: {member} must be a list or a map, got {page}"))
}

/// A value this endpoint did not issue for a read names no position in it, whichever read is
/// asked and whatever the value looks like.
#[tokio::test]
async fn a_continuation_token_this_endpoint_did_not_issue_is_refused() {
    let (router, version_id) = emulator_holding_three_of_everything().await;
    let reads = paginated_reads(&version_id);

    // A token each read DID issue, so one read's own handle can stand in as another's forged
    // value: a handle is honoured only by the listing it was issued for.
    let mut issued: Vec<(&str, String)> = Vec::new();
    for (operation, base, member) in &reads {
        let mut request = base.clone();
        request["MaxResults"] = json!(1);
        let page = ok(&router, operation, &request).await;
        assert_eq!(
            page_size(operation, &page, member),
            1,
            "case {operation}: a page of one must hold one record, got {page}"
        );
        let token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {operation}: a truncated read carries a token, got {page}"))
            .to_string();
        issued.push((operation, token));
    }

    for (operation, base, _member) in &reads {
        // The rows differ in what stands in for a token: a value a caller assembled, a plain
        // name of a listed record, a base64-looking word, a handle of the right shape, and the
        // handles the OTHER reads issued.
        let mut forged: Vec<(String, String)> = vec![
            ("a plain name of a listed record".to_string(), REGISTRY.to_string()),
            (
                "a value a caller assembled".to_string(),
                "bm90LWEtcmVhbC10b2tlbg==".to_string(),
            ),
            ("a word".to_string(), "next".to_string()),
            ("the empty string".to_string(), String::new()),
            (
                "a handle of the shape this endpoint issues".to_string(),
                "0".repeat(32),
            ),
        ];
        for (issuer, token) in &issued {
            if issuer == operation {
                continue;
            }
            forged.push((format!("the token {issuer} issued"), token.clone()));
        }

        for (what, token) in &forged {
            let case = format!("{operation}: {what}");
            let mut request = base.clone();
            request["NextToken"] = json!(token);
            let (status, refused) = call(&router, operation, &request).await;
            assert_eq!(
                (status, error_code(&refused)),
                (400, "InvalidInputException".to_string()),
                "case {case}: expected 400 InvalidInputException, got {status} with {refused}"
            );
            assert_eq!(
                error_message(&refused),
                messages::pagination_token_not_valid(token),
                "case {case}: expected the registry's own sentence naming the token, got {}",
                error_message(&refused)
            );
        }
    }
}

/// A token one of these reads DID issue resumes where its page stopped.
#[tokio::test]
async fn a_token_a_read_issued_resumes_the_listing_it_was_issued_for() {
    let (router, version_id) = emulator_holding_three_of_everything().await;

    for (operation, base, member) in paginated_reads(&version_id) {
        // One record per page, so the walk is three pages long and each token is used.
        let mut seen = 0;
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut request = base.clone();
            request["MaxResults"] = json!(1);
            if let Some(token) = &token {
                request["NextToken"] = json!(token);
            }
            let page = ok(&router, operation, &request).await;
            seen += page_size(operation, &page, member);
            pages += 1;
            assert!(
                pages <= 4,
                "case {operation}: the walk must terminate, got {pages} pages for {seen} records"
            );
            match page.get("NextToken").and_then(Value::as_str) {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            (pages, seen),
            (3, 3),
            "case {operation}: the pages together must be the three records, once each"
        );
    }

    // The schema sets of the default registry are listed by the same read, so a token issued
    // for a listing of ONE registry names no position in the listing of every registry.
    ok(
        &router,
        "CreateSchema",
        &json!({
            "SchemaName": "default-registry-schema",
            "DataFormat": "AVRO",
            "Compatibility": "NONE",
            "SchemaDefinition": avro(1),
        }),
    )
    .await;
    let scoped = ok(
        &router,
        "ListSchemas",
        &json!({
            "RegistryId": { "RegistryName": REGISTRY },
            "MaxResults": 1,
        }),
    )
    .await;
    let token = scoped
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a truncated listing carries a token, got {scoped}"))
        .to_string();
    let (status, refused) = call(&router, "ListSchemas", &json!({ "NextToken": token })).await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "InvalidInputException".to_string()),
        "case a token issued for one registry's listing: expected 400, got {status} with \
         {refused}"
    );
    assert_eq!(
        error_message(&refused),
        messages::pagination_token_not_valid(&token),
        "case a token issued for one registry's listing: expected the registry's own sentence, \
         got {}",
        error_message(&refused)
    );
    // And the listing of that one registry still resumes under it.
    let resumed = ok(
        &router,
        "ListSchemas",
        &json!({
            "RegistryId": { "RegistryName": DEFAULT_REGISTRY_NAME },
        }),
    )
    .await;
    assert_eq!(
        page_size("the default registry", &resumed, "Schemas"),
        1,
        "the default registry holds the one set created in it, got {resumed}"
    );
}
