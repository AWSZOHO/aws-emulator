// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two things the recommender-schema surface says about the
//! DOMAIN a recommender resource is asked for under.
//!
//! The rules under test:
//!
//! 1. A recommender is trained on the domain's own data, and that data lives under the key
//!    the domain was configured with (`Domain$DefaultEncryptionKey`), so a domain carrying
//!    none cannot back a recommender resource at all: `CreateRecommenderSchema` is refused
//!    `BadRequestException` (400) with the service's fixed sentence for that precondition,
//!    nothing is persisted, and the refusal is answered BEFORE anything about the schema
//!    itself — including the domain's data tables — is examined. Configure the key and the
//!    very same request is admitted.
//! 2. The operations under `/domains/{DomainName}/recommender-schemas` report a domain the
//!    service does not hold with `ResourceNotFoundException` (404) whose `Message` names
//!    the input MEMBER and the account the lookup ran in; its variable parts are the
//!    `DomainName` the request carried and the emulator's own account id.
//!
//! Each rule is asserted over a SET of inputs — the dataset types the schema covers,
//! whether the domain holds the data tables, whether the request carries tags, and domain
//! names spanning the modelled `name` length and charset — rather than for one recorded
//! request. Every case goes through the real router, so what is asserted is the wire
//! behaviour a client sees; the HTTP plumbing and the create helpers are this crate's one
//! test harness, in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The service's refusal for a recommender resource asked for under a domain with no
/// default encryption key: fixed text, naming neither the domain nor the schema. Written
/// out here rather than taken from the handler's own constant, so a change to the wording
/// has to be made in both places deliberately.
const ENCRYPTION_KEY_REQUIRED: &str = "Domain DefaultEncryptionKey is required to create Recommender";

/// The key an update configures a domain with, so it can back a recommender resource.
const ENCRYPTION_KEY: &str = "arn:aws:kms:us-east-1:111122223333:key/recommender";

/// The longest `DomainName` the model admits: `name` is `@length(min: 1, max: 64)`.
const MAX_DOMAIN_NAME: usize = 64;

/// `CreateRecommenderSchema` over the wire:
/// `POST /domains/{DomainName}/recommender-schemas/{RecommenderSchemaName}`.
async fn create_schema(
    emulator: &Emulator,
    domain: &str,
    name: &str,
    body: Value,
) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/recommender-schemas/{name}"),
            body,
        )
        .await
}

/// `GetRecommenderSchema` over the wire:
/// `GET /domains/{DomainName}/recommender-schemas/{RecommenderSchemaName}`.
async fn get_schema(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/recommender-schemas/{name}"),
            None,
        )
        .await
}

/// `ListRecommenderSchemas` over the wire: `GET /domains/{DomainName}/recommender-schemas`.
async fn list_schemas(emulator: &Emulator, domain: &str) -> (u16, Value) {
    emulator
        .send("GET", &format!("/domains/{domain}/recommender-schemas"), None)
        .await
}

/// Define the domain's data table for `dataset_type` — the object type it ingests that
/// data through.
async fn define_data_table(emulator: &Emulator, domain: &str, dataset_type: &str) {
    let (status, body) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/object-types/{dataset_type}"),
            Some(json!({ "Description": format!("the {dataset_type} data table") })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {dataset_type:?}: expected PutProfileObjectType 200, got {status} {body:?}"
    );
}

/// `UpdateDomain`, configuring the domain's `DefaultEncryptionKey`.
async fn set_encryption_key(emulator: &Emulator, domain: &str) {
    let (status, body) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}"),
            Some(json!({ "DefaultEncryptionKey": ENCRYPTION_KEY })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {domain:?}: expected UpdateDomain 200, got {status} {body:?}"
    );
}

/// The sentence every operation of this surface words an absent domain with: the member
/// name, the requested `DomainName`, and the account the lookup ran in. The account comes
/// from the emulator's own account contract, never from a literal.
fn expected_absent_domain_message(domain_name: &str) -> String {
    format!(
        "DomainName {domain_name} is not found in account {}",
        engine::emulator_account_id()
    )
}

/// Rule 1, over a table whose rows differ along which dataset types the schema covers, how
/// many columns they carry, whether the domain already holds the data tables for them, and
/// whether the request carries tags. Every row is refused for the one reason the domain
/// gives — it has no key — and the row that holds no data table either shows the ORDER:
/// the key is answered first, and the data-table refusal only once a key is configured.
#[tokio::test]
async fn a_domain_with_no_default_encryption_key_cannot_back_a_recommender_schema() {
    let emulator = Emulator::new();

    // (case, the schema name, the request body, the data tables the domain holds)
    let rows: Vec<(&str, &str, Value, &[&str])> = vec![
        (
            "one dataset type, the domain holding its data table",
            "WebOnly",
            json!({
                "Fields": { "_webAnalytics": [{ "TargetFieldName": "Attributes.PageUrl" }] },
            }),
            &["_webAnalytics"],
        ),
        (
            "the other dataset type, with several columns and tags",
            "catalog_only-1",
            json!({
                "Fields": {
                    "_catalogItem": [
                        { "TargetFieldName": "Attributes.Sku" },
                        { "TargetFieldName": "Attributes.Price", "ContentType": "NUMBER" },
                    ],
                },
                "Tags": { "env": "dev" },
            }),
            &["_catalogItem"],
        ),
        (
            "both dataset types, the domain holding both data tables",
            "BothDatasets",
            json!({
                "Fields": {
                    "_webAnalytics": [{ "TargetFieldName": "Attributes.PageUrl" }],
                    "_catalogItem": [{ "TargetFieldName": "Attributes.Sku" }],
                },
            }),
            &["_webAnalytics", "_catalogItem"],
        ),
        (
            "a domain holding no data table at all",
            "NoTables",
            json!({
                "Fields": { "_webAnalytics": [{ "TargetFieldName": "Attributes.PageUrl" }] },
            }),
            &[],
        ),
    ];

    for (index, (case, name, request, data_tables)) in rows.iter().enumerate() {
        let domain = format!("keyless{index}");
        emulator.create_domain(&domain, 90).await;
        for dataset_type in data_tables.iter() {
            define_data_table(&emulator, &domain, dataset_type).await;
        }

        let (status, body) = create_schema(&emulator, &domain, name, request.clone()).await;
        assert_eq!(
            (status, error_code(&body), error_message(&body)),
            (400, "BadRequestException", ENCRYPTION_KEY_REQUIRED),
            "case {case:?}: expected the encryption-key refusal, got {status} {body:?}"
        );

        // Nothing was persisted by the refusal: the schema is absent and the domain lists
        // none.
        let (status, read) = get_schema(&emulator, &domain, name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the refused schema to be absent, got {status} {read:?}"
        );
        let (status, listed) = list_schemas(&emulator, &domain).await;
        assert_eq!(
            (
                status,
                listed
                    .get("RecommenderSchemas")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or_default()
            ),
            (200, 0),
            "case {case:?}: expected the domain to list no schema, got {status} {listed:?}"
        );

        // With the key configured the very same request is admitted — unless the domain
        // still holds no data table for what the schema covers, which is the NEXT
        // precondition and a different sentence.
        set_encryption_key(&emulator, &domain).await;
        let (status, body) = create_schema(&emulator, &domain, name, request.clone()).await;
        if data_tables.is_empty() {
            assert_eq!(
                (status, error_code(&body)),
                (400, "BadRequestException"),
                "case {case:?}: expected the data-table refusal once a key is set, \
                 got {status} {body:?}"
            );
            assert_ne!(
                error_message(&body),
                ENCRYPTION_KEY_REQUIRED,
                "case {case:?}: expected a refusal about the data table rather than the \
                 key, got {body:?}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateRecommenderSchema 200 once a key is set, \
             got {status} {body:?}"
        );
        let (status, read) = get_schema(&emulator, &domain, name).await;
        assert_eq!(
            (status, read.get("Fields")),
            (200, request.get("Fields")),
            "case {case:?}: expected the stored schema to read back, got {status} {read:?}"
        );
    }
}

/// Rule 2, over a table of absent domain names whose rows differ along what the rule
/// generalises over: the name's length at both modelled bounds, its charset, a name that
/// differs from a held domain only in case, and a name the store held until it was deleted.
/// Every operation of the surface is asked for each of them.
#[tokio::test]
async fn an_absent_domain_is_refused_with_the_account_bearing_sentence() {
    let emulator = Emulator::new();
    emulator.create_domain("recheld", 90).await;

    // A domain the store held and no longer holds: its absence is the same absence as a
    // name nothing ever created.
    emulator.create_domain("recgone", 90).await;
    let (status, body) = emulator.send("DELETE", "/domains/recgone", None).await;
    assert_eq!(
        status, 200,
        "setup: expected DeleteDomain 200 for recgone, got {status} {body:?}"
    );

    let rows: Vec<(&str, String)> = vec![
        ("the shortest name the model allows", "a".to_string()),
        (
            "the longest name the model allows",
            "d".repeat(MAX_DOMAIN_NAME),
        ),
        (
            "a name using the charset's underscore and hyphen",
            "absent_rec-domain_7".to_string(),
        ),
        (
            "a name differing from a held domain only in case",
            "RECHELD".to_string(),
        ),
        (
            "a name the store held until it was deleted",
            "recgone".to_string(),
        ),
    ];

    let request = json!({
        "Fields": { "_webAnalytics": [{ "TargetFieldName": "Attributes.PageUrl" }] },
    });
    for (case, domain) in &rows {
        let lookups = vec![
            (
                "CreateRecommenderSchema",
                create_schema(&emulator, domain, "Schema", request.clone()).await,
            ),
            (
                "GetRecommenderSchema",
                get_schema(&emulator, domain, "Schema").await,
            ),
            ("ListRecommenderSchemas", list_schemas(&emulator, domain).await),
        ];
        for (operation, (status, body)) in lookups {
            assert_eq!(
                (status, error_code(&body)),
                (404, "ResourceNotFoundException"),
                "case {case:?} on {operation}: expected 404 ResourceNotFoundException, \
                 got {status} {body:?}"
            );
            let message = error_message(&body);
            assert_eq!(
                message,
                expected_absent_domain_message(domain),
                "case {case:?} on {operation}: expected the account-bearing \
                 domain-not-found sentence, got {message:?}"
            );
            assert!(
                message.ends_with(engine::emulator_account_id())
                    && engine::emulator_account_id().len() == 12,
                "case {case:?} on {operation}: expected the refusal to end in the 12-digit \
                 account id, got {message:?}"
            );
        }
    }

    // The refusals conjured nothing: the held domain still lists no schema.
    let (status, listed) = list_schemas(&emulator, "recheld").await;
    assert_eq!(
        (
            status,
            listed
                .get("RecommenderSchemas")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or_default()
        ),
        (200, 0),
        "after the refusals: expected the held domain to list no schema, \
         got {status} {listed:?}"
    );
}
