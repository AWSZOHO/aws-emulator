// SPDX-License-Identifier: CC0-1.0

//! What the SCHEMA VERSION METADATA surface — `PutSchemaVersionMetadata`,
//! `RemoveSchemaVersionMetadata` and `QuerySchemaVersionMetadata` — makes of the members a
//! request addresses a version and asks for a page by.
//!
//! The rules under test:
//!
//! 1. The surface decides WHETHER a request addresses a schema version from the PRESENCE of
//!    the identity attributes alone — the version's own `SchemaVersionId`, or a schema set (its
//!    registry-and-schema name pair, or its ARN) together with a selector naming the latest
//!    version or a version number — and refuses a request whose attributes form none of those
//!    with 400 `InvalidInputException` stating the three addresses, naming each attribute as
//!    the WIRE spells it, and reporting the presence of every one of them as the request
//!    carried it. A request whose attributes DO form one of them is served, including one
//!    carrying more than one of the accepted forms.
//! 2. A put of a key value pair the addressed version already holds is the collision stated
//!    over the resource a pair is: the version id it is recorded under, then the key and the
//!    value, all three read off the request and the store.
//! 3. The read judges its own `MaxResults`: a page LARGER than the maximum its member declares
//!    is this operation's own `InvalidInputException` naming the parameter, while a value below
//!    the smallest page it admits names no page size and is served the documented default.
//! 4. The read judges its own `SchemaVersionId`: a value outside the grammar of an id this
//!    service mints is a bad parameter naming that member, while a well-formed id this endpoint
//!    holds no version under is a miss of the version.
//!
//! The suites are TABLES whose rows differ along what the rules generalise over: which
//! attributes the request carries, which operation reads them, which pair collides, the page
//! size asked for, and the shape of the id supplied. Every call goes over the wire through the
//! shared [`crate::wire`] harness.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{messages, DEFAULT_REGISTRY_NAME};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID, REGION};

/// The registry every suite here addresses.
const REGISTRY: &str = "metadata-input-registry";

/// The schema set it holds.
const SCHEMA: &str = "metadata-input-schema";

/// The first version of that set: the smallest Avro record the `AVRO` data format accepts.
const AVRO: &str = r#"{"type":"record","name":"User","fields":[{"name":"id","type":"string"}]}"#;

/// The published bounds of the read's page size: `QuerySchemaVersionMetadataMaxResults`,
/// range 1..50 (`smithy_query operation=QuerySchemaVersionMetadata`).
const MIN_MAX_RESULTS: i32 = 1;
const MAX_MAX_RESULTS: i32 = 50;

/// An emulator holding [`REGISTRY`] with [`SCHEMA`] in it, one version registered, and the
/// `SchemaVersionId` of that version.
async fn emulator_holding_a_version() -> (MultiServiceRouter, String) {
    let router = emulator();
    ok(&router, "CreateRegistry", &json!({ "RegistryName": REGISTRY })).await;
    let created = ok(
        &router,
        "CreateSchema",
        &json!({
            "RegistryId": { "RegistryName": REGISTRY },
            "SchemaName": SCHEMA,
            "DataFormat": "AVRO",
            "Compatibility": "NONE",
            "SchemaDefinition": AVRO,
        }),
    )
    .await;
    let version_id = created["SchemaVersionId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must report a version id, got {created}"))
        .to_string();
    (router, version_id)
}

/// The ARN of [`SCHEMA`] as this endpoint mints it.
fn schema_arn() -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:schema/{REGISTRY}/{SCHEMA}")
}

/// The request `operation` sends carrying `address` as the version it is about, plus whatever
/// else that operation requires.
fn with_address(operation: &str, address: &Value) -> Value {
    let mut body = address.clone();
    if operation != "QuerySchemaVersionMetadata" {
        body["MetadataKeyValue"] = json!({ "MetadataKey": "owner", "MetadataValue": "orders" });
    }
    body
}

/// The whole `Message` a request addressing no version earns, for the six presence flags the
/// request carried.
///
/// Built here rather than read off the handler so a change to the wording is caught: the fixed
/// text states the three addresses the surface accepts and the variable parts are the flags.
fn addresses_none(
    schema_version_id: bool,
    registry_name: bool,
    schema_name: bool,
    schema_arn: bool,
    is_latest_version: bool,
    version_number: bool,
) -> String {
    format!(
        "One of schemaVersionId / schemaName and registryName and schemaVersionNumber \
         (isLatestVersion or versionNumber) / schemaArn and schemaVersionNumber (isLatestVersion \
         or versionNumber) has to be present in the request. The presence of the attributes is \
         as follows: schemaVersionId: {schema_version_id}, registryName: {registry_name}, \
         schemaName: {schema_name}, schemaArn: {schema_arn}, schemaVersionNumber: \
         (isLatestVersion: {is_latest_version}, versionNumber: {version_number})."
    )
}

/// The three operations over a version's metadata, which address a version alike.
const METADATA_OPERATIONS: [&str; 3] = [
    "PutSchemaVersionMetadata",
    "RemoveSchemaVersionMetadata",
    "QuerySchemaVersionMetadata",
];

/// A request whose attributes form none of the three addresses is refused, by every operation
/// of the surface, with the sentence that states them and the presence of each attribute as the
/// request carried it.
#[tokio::test]
async fn a_request_whose_attributes_address_no_version_is_refused_with_their_presence() {
    let (router, _version_id) = emulator_holding_a_version().await;

    // The rows differ in WHICH attributes the request carries: none at all, half of the name
    // pair, the pair without a selector, an ARN without one, a selector without a schema set,
    // and a selector naming neither of its own two members.
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "no attribute at all",
            json!({}),
            addresses_none(false, false, false, false, false, false),
        ),
        (
            "a schema name alone",
            json!({ "SchemaId": { "SchemaName": SCHEMA } }),
            addresses_none(false, false, true, false, false, false),
        ),
        (
            "a registry name alone",
            json!({ "SchemaId": { "RegistryName": REGISTRY } }),
            addresses_none(false, true, false, false, false, false),
        ),
        (
            "the name pair with no selector",
            json!({ "SchemaId": { "RegistryName": REGISTRY, "SchemaName": SCHEMA } }),
            addresses_none(false, true, true, false, false, false),
        ),
        (
            "the name pair with a selector naming neither member",
            json!({
                "SchemaId": { "RegistryName": REGISTRY, "SchemaName": SCHEMA },
                "SchemaVersionNumber": { "LatestVersion": false },
            }),
            addresses_none(false, true, true, false, false, false),
        ),
        (
            "the schema ARN with no selector",
            json!({ "SchemaId": { "SchemaArn": schema_arn() } }),
            addresses_none(false, false, false, true, false, false),
        ),
        (
            "a version number with no schema set",
            json!({ "SchemaVersionNumber": { "VersionNumber": 1 } }),
            addresses_none(false, false, false, false, false, true),
        ),
        (
            "the latest version with no schema set",
            json!({ "SchemaVersionNumber": { "LatestVersion": true } }),
            addresses_none(false, false, false, false, true, false),
        ),
        (
            "a schema name and a selector, with no registry name",
            json!({
                "SchemaId": { "SchemaName": SCHEMA },
                "SchemaVersionNumber": { "VersionNumber": 1 },
            }),
            addresses_none(false, false, true, false, false, true),
        ),
    ];

    for (case, address, expected) in &rows {
        for operation in METADATA_OPERATIONS {
            let case = format!("{operation}: {case}");
            let (status, refused) = call(&router, operation, &with_address(operation, address)).await;
            assert_eq!(
                (status, error_code(&refused)),
                (400, "InvalidInputException".to_string()),
                "case {case}: expected 400 InvalidInputException, got {status} with {refused}"
            );
            assert_eq!(
                error_message(&refused),
                *expected,
                "case {case}: expected the surface's own sentence, got {}",
                error_message(&refused)
            );
        }
    }
}

/// A request whose attributes DO form one of the three addresses is served — whichever form
/// they form, and even when they form more than one of them.
#[tokio::test]
async fn every_form_of_the_address_is_served() {
    let (router, version_id) = emulator_holding_a_version().await;

    // The rows differ in the FORM the attributes address the version by, including the forms
    // that carry more than one address of the same version.
    let rows: Vec<(&str, Value)> = vec![
        ("the version's own id", json!({ "SchemaVersionId": version_id })),
        (
            "the name pair and a version number",
            json!({
                "SchemaId": { "RegistryName": REGISTRY, "SchemaName": SCHEMA },
                "SchemaVersionNumber": { "VersionNumber": 1 },
            }),
        ),
        (
            "the name pair and the latest version",
            json!({
                "SchemaId": { "RegistryName": REGISTRY, "SchemaName": SCHEMA },
                "SchemaVersionNumber": { "LatestVersion": true },
            }),
        ),
        (
            "the schema ARN and a version number",
            json!({
                "SchemaId": { "SchemaArn": schema_arn() },
                "SchemaVersionNumber": { "VersionNumber": 1 },
            }),
        ),
        (
            "the schema ARN and the latest version",
            json!({
                "SchemaId": { "SchemaArn": schema_arn() },
                "SchemaVersionNumber": { "LatestVersion": true },
            }),
        ),
        (
            "a selector naming both of its members",
            json!({
                "SchemaId": { "RegistryName": REGISTRY, "SchemaName": SCHEMA },
                "SchemaVersionNumber": { "LatestVersion": true, "VersionNumber": 1 },
            }),
        ),
        (
            "the schema ARN beside the name pair",
            json!({
                "SchemaId": {
                    "SchemaArn": schema_arn(),
                    "RegistryName": REGISTRY,
                    "SchemaName": SCHEMA,
                },
                "SchemaVersionNumber": { "VersionNumber": 1 },
            }),
        ),
    ];

    for (case, address) in &rows {
        let read = ok(&router, "QuerySchemaVersionMetadata", address).await;
        assert_eq!(
            read.get("SchemaVersionId").and_then(Value::as_str),
            Some(version_id.as_str()),
            "case {case}: the read must report the version it resolved, got {read}"
        );
        assert!(
            read.get("MetadataInfoMap").and_then(Value::as_object).is_some(),
            "case {case}: the read must report a MetadataInfoMap, got {read}"
        );
    }
}

/// A put of a pair the addressed version already holds is refused as the collision it is,
/// stated over the version id the pair is recorded under and both members of the pair.
#[tokio::test]
async fn a_duplicate_metadata_pair_is_refused_naming_the_version_and_the_pair() {
    let (router, version_id) = emulator_holding_a_version().await;
    let address = json!({ "SchemaVersionId": version_id });

    // The rows differ in the pair put: two keys, a second value under one of them, and the
    // character classes the two members' patterns admit.
    for (case, key, value) in [
        ("a plain pair", "owner", "orders"),
        ("another key", "steward", "analytics"),
        ("another value of the first key", "owner", "payments"),
        ("the punctuation the pattern admits", "team.data_platform", "a+b/c@d.e"),
    ] {
        let pair = json!({ "MetadataKey": key, "MetadataValue": value });
        let mut request = address.clone();
        request["MetadataKeyValue"] = pair.clone();
        ok(&router, "PutSchemaVersionMetadata", &request).await;

        let (status, refused) = call(&router, "PutSchemaVersionMetadata", &request).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "AlreadyExistsException".to_string()),
            "case {case}: a pair the version holds is a collision, got {status} with {refused}"
        );
        assert_eq!(
            error_message(&refused),
            messages::schema_version_metadata_already_exists(&version_id, key, value),
            "case {case}: expected the collision stated over the version and the pair, got {}",
            error_message(&refused)
        );
        // The refusal reports the version the request RESOLVED, so the id it names is the one
        // the read answers for.
        assert!(
            error_message(&refused).contains(&version_id),
            "case {case}: the collision names the version id it is recorded under, got {}",
            error_message(&refused)
        );
    }
}

/// The read judges its own page size: a page larger than the member's maximum is refused
/// naming the parameter, each published bound is served, and a value below the smallest page
/// the member admits names no page size at all and is served the documented default.
#[tokio::test]
async fn the_read_judges_its_own_page_size() {
    let (router, version_id) = emulator_holding_a_version().await;
    let address = json!({ "SchemaVersionId": version_id });

    // Two pairs, so a page of one is a page that holds less than the whole map.
    for (key, value) in [("owner", "orders"), ("steward", "analytics")] {
        let mut request = address.clone();
        request["MetadataKeyValue"] = json!({ "MetadataKey": key, "MetadataValue": value });
        ok(&router, "PutSchemaVersionMetadata", &request).await;
    }

    // Refused: one past the maximum, far past it, and the largest value the member's type can
    // carry.
    for max_results in [MAX_MAX_RESULTS + 1, 1_000, i32::MAX] {
        let mut request = address.clone();
        request["MaxResults"] = json!(max_results);
        let (status, refused) = call(&router, "QuerySchemaVersionMetadata", &request).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "InvalidInputException".to_string()),
            "case MaxResults {max_results}: a page past the maximum is refused, got {status} \
             with {refused}"
        );
        assert_eq!(
            error_message(&refused),
            messages::metadata_page_size_outside_range(max_results, MIN_MAX_RESULTS, MAX_MAX_RESULTS),
            "case MaxResults {max_results}: expected the read's own sentence, got {}",
            error_message(&refused)
        );
    }

    // Served: each published bound, and every value below the smallest page the member admits
    // — which names no page size, so the whole map comes back on one page.
    for (case, max_results, most) in [
        ("the smallest published page", Some(MIN_MAX_RESULTS), 1),
        ("the largest published page", Some(MAX_MAX_RESULTS), 2),
        ("no page size at all", None, 2),
        ("a page size of zero", Some(0), 2),
        ("a negative page size", Some(-1), 2),
        ("the smallest value the member can carry", Some(i32::MIN), 2),
    ] {
        let mut request = address.clone();
        if let Some(max_results) = max_results {
            request["MaxResults"] = json!(max_results);
        }
        let page = ok(&router, "QuerySchemaVersionMetadata", &request).await;
        let keys = page["MetadataInfoMap"]
            .as_object()
            .unwrap_or_else(|| panic!("case {case}: the read reports a map, got {page}"))
            .len();
        assert_eq!(
            keys, most,
            "case {case}: expected a page of {most} keys, got {page}"
        );
    }
}

/// The read judges its own `SchemaVersionId`: a value outside the grammar of an id this
/// service mints is a bad parameter naming that member, while a well-formed id this endpoint
/// holds no version under is a miss.
#[tokio::test]
async fn the_read_judges_the_grammar_of_the_version_id_it_is_given() {
    let (router, version_id) = emulator_holding_a_version().await;

    // The rows differ in HOW the value departs from the grammar the member declares
    // (`SchemaVersionIdString`, length 36, pattern
    // `^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$`): a word, the right
    // characters without the separators, a hexadecimal digit too many and too few, an
    // uppercase rendering, and a non-hexadecimal letter.
    let valid = "0123456789abcdef0123456789abcdef";
    for (case, supplied) in [
        ("a word", "not-a-version-id".to_string()),
        ("the digits without separators", valid.to_string()),
        (
            "a digit too few",
            "0123456-89ab-cdef-0123-456789abcdef".to_string(),
        ),
        (
            "a digit too many",
            "012345678-9abc-def0-1234-56789abcdef0".to_string(),
        ),
        (
            "an uppercase rendering",
            "0123ABCD-89AB-CDEF-0123-456789ABCDEF".to_string(),
        ),
        (
            "a letter that is no hexadecimal digit",
            "0123456z-89ab-cdef-0123-456789abcdef".to_string(),
        ),
        ("the empty string beside no other address", String::new()),
    ] {
        let (status, refused) = call(
            &router,
            "QuerySchemaVersionMetadata",
            &json!({ "SchemaVersionId": supplied }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "InvalidInputException".to_string()),
            "case {case}: expected 400 InvalidInputException, got {status} with {refused}"
        );
        if supplied.is_empty() {
            // An absent member and one sent as `""` say the same thing about which member the
            // request addressed a version by, so what is refused is the ADDRESS.
            assert_eq!(
                error_message(&refused),
                addresses_none(false, false, false, false, false, false),
                "case {case}: an empty member addresses no version, got {}",
                error_message(&refused)
            );
            continue;
        }
        assert_eq!(
            error_message(&refused),
            messages::parameter_value_not_valid("schemaVersionId"),
            "case {case}: expected the registry's own parameter sentence, got {}",
            error_message(&refused)
        );
    }

    // A WELL-FORMED id this endpoint holds no version under is a miss of the version, not a
    // bad parameter — and the id the store did mint is served.
    let (status, missed) = call(
        &router,
        "QuerySchemaVersionMetadata",
        &json!({ "SchemaVersionId": "00000000-0000-0000-0000-000000000000" }),
    )
    .await;
    assert_eq!(
        (status, error_code(&missed)),
        (400, "EntityNotFoundException".to_string()),
        "case an id nothing carries: expected the miss, got {status} with {missed}"
    );
    let read = ok(
        &router,
        "QuerySchemaVersionMetadata",
        &json!({ "SchemaVersionId": version_id }),
    )
    .await;
    assert_eq!(
        read.get("SchemaVersionId").and_then(Value::as_str),
        Some(version_id.as_str()),
        "case the id the store minted: the read must answer for it, got {read}"
    );

    // The DEFAULT registry's own schema set resolves the same way, so the grammar check is
    // about the value and not about which registry holds the version.
    let created = ok(
        &router,
        "CreateSchema",
        &json!({
            "SchemaName": "default-registry-schema",
            "DataFormat": "AVRO",
            "Compatibility": "NONE",
            "SchemaDefinition": AVRO,
        }),
    )
    .await;
    let other_id = created["SchemaVersionId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must report a version id, got {created}"));
    let read = ok(
        &router,
        "QuerySchemaVersionMetadata",
        &json!({
            "SchemaId": {
                "RegistryName": DEFAULT_REGISTRY_NAME,
                "SchemaName": "default-registry-schema",
            },
            "SchemaVersionNumber": { "LatestVersion": true },
        }),
    )
    .await;
    assert_eq!(
        read.get("SchemaVersionId").and_then(Value::as_str),
        Some(other_id),
        "case the default registry's set: the read must answer for its version, got {read}"
    );
}
