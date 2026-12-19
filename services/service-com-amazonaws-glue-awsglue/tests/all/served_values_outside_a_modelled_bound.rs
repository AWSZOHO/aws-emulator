// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the values this service SERVES that are outside a member's modelled
//! `@length`, `@range` or `@pattern`, and for the refusals it words itself for the members it
//! does hold to a bound of its own.
//!
//! The rule under test: a modelled constraint bounds the request MODEL, and whether the
//! service re-checks it at its own front door is a property of the SURFACE. Where a surface
//! serves a value outside one of those bounds, the request reaches the operation and is
//! answered from state — an addressing name no resource is held under is that operation's own
//! `EntityNotFoundException`, a page size past the ceiling a listing publishes is clamped and
//! served, a `CatalogId` the status read is given is reported on whatever it says — and where
//! the surface holds a member to a bound ITSELF, the refusal is the operation's own modelled
//! error carrying the service's own sentence, never the cross-service `ValidationException`.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the
//! operation that read the member, which member carried the value, how far past the bound the
//! value is, whether the value is measured in characters or in bytes, and — on the other side
//! of each rule — the values just inside the bound, which must still be served.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::DEFAULT_REGISTRY_NAME;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, constraint_message, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The maximum `NameString` and `CatalogIdString` declare ("length 1..255",
/// `smithy_query(query="shape",shape="NameString,CatalogIdString")`). Written here
/// independently of the service, so these suites pin the bound and not the code.
const MAX_NAME_CHARS: usize = 255;

/// The database the rows below address, which no catalog in them ever holds.
const ABSENT_DATABASE: &str = "never_created_db";

/// The sentence the Data Catalog refuses a `CatalogId` longer than the size it admits with:
/// fixed text naming the member as the model spells it and the limit in BYTES. Written out
/// here as a literal, so the suite pins the wording.
const CATALOG_ID_ABOVE_SIZE_LIMIT: &str = "CatalogId cannot exceed the size limit of 255 bytes";

/// The longest catalog PATH a request may name for the catalog to resolve it: the size limit
/// the sentence above states, less the account prefix the catalog qualifies a bare path with —
/// the account's own number and the separator — because what the limit is measured over is the
/// QUALIFIED id the catalog stores.
const LONGEST_RESOLVED_CATALOG_PATH: usize = 255 - (ACCOUNT_ID.len() + 1);

/// The sentence every catalog-addressed operation reports a catalog it holds none of with.
const CATALOG_NOT_FOUND: &str = "Catalog not found.";

/// The sentence the schema registry refuses a name carrying a character the type a registry
/// and a schema set are named by does not admit with, naming the parameter it was carried at.
fn parameter_value_not_valid(parameter: &str) -> String {
    format!(
        "The parameter value contains one or more characters that are not valid. \
         Parameter Name: {parameter}"
    )
}

/// A name of `width` characters, spelled from one repeated character so the row states only
/// its width.
fn name_of(width: usize) -> String {
    "n".repeat(width)
}

/// Assert `operation` refused `request` with `code` and exactly `message` in the modelled
/// `Message` member, and that it carried no constraint refusal (`message`) at all — one
/// refusal is never both.
async fn assert_modelled_refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
    code: &str,
    message: &str,
) {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 400,
        "case {case}: expected 400 from {operation}, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with(code),
        "case {case}: expected {code} from {operation}, got {} in {body}",
        error_code(&body)
    );
    assert_eq!(
        error_message(&body),
        message,
        "case {case}: unexpected wording from {operation}"
    );
    assert!(
        body.get("message").is_none(),
        "case {case}: a refusal the service words itself carries no constraint message, got \
         {body}"
    );
}

// ---------------------------------------------------------------------------
// The addressing names the catalog surfaces serve past the modelled maximum
// ---------------------------------------------------------------------------

/// A request for `operation` addressing the database `database`, carrying every member that
/// operation requires.
///
/// Source for each member list: `smithy_query(query="operation", operation="<Operation>")`.
fn addressed_by_database(operation: &str, database: &str) -> Value {
    let mut request = json!({ "DatabaseName": database, "TableName": "any_tbl" });
    match operation {
        "CreatePartitionIndex" => {
            request["PartitionIndex"] = json!({ "IndexName": "by_day", "Keys": ["day"] });
        }
        "DeletePartitionIndex" => request["IndexName"] = json!("by_day"),
        "DeleteColumnStatisticsForTable" => request["ColumnName"] = json!("amount"),
        _ => {}
    }
    request
}

/// The operations that address an entity inside a Data Catalog by a `DatabaseName` the
/// service serves past the modelled maximum.
const DATABASE_ADDRESSED_OPERATIONS: [&str; 4] = [
    "CreatePartitionIndex",
    "DeletePartitionIndex",
    "GetPartitionIndexes",
    "DeleteColumnStatisticsForTable",
];

/// A `DatabaseName` at or past the modelled maximum is a well-formed address, so it reaches
/// the catalog lookup: a database no catalog holds is the operation's own
/// `EntityNotFoundException` naming the database, and not a constraint refusal.
///
/// The rows differ along the operation that read the member and how far past the maximum the
/// name reaches — at it, one character past it, and far past it.
#[tokio::test]
async fn a_database_name_past_the_modelled_maximum_reaches_the_catalog_lookup() {
    let router = emulator();
    // (case, the database name the request carries)
    let widths: Vec<(String, String)> = vec![
        ("at the modelled maximum".to_string(), name_of(MAX_NAME_CHARS)),
        (
            "one character past the maximum".to_string(),
            name_of(MAX_NAME_CHARS + 1),
        ),
        (
            "far past the maximum".to_string(),
            name_of(MAX_NAME_CHARS * 4),
        ),
    ];

    for operation in DATABASE_ADDRESSED_OPERATIONS {
        for (width, database) in &widths {
            let case = format!("{operation} / {width}");
            assert_modelled_refusal(
                &router,
                &case,
                operation,
                &addressed_by_database(operation, database),
                "EntityNotFoundException",
                &format!("Database {database} not found."),
            )
            .await;
        }
    }
}

/// The TABLE the same operations address is served the same way: a name past the modelled
/// maximum reaches the lookup under a database that IS held, so what answers is the table's
/// own miss.
#[tokio::test]
async fn a_table_name_past_the_modelled_maximum_reaches_the_catalog_lookup() {
    let router = emulator();
    let database = "held_db";
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": database } }),
    )
    .await;

    for operation in DATABASE_ADDRESSED_OPERATIONS {
        for width in [MAX_NAME_CHARS, MAX_NAME_CHARS + 1, MAX_NAME_CHARS * 2] {
            let table = name_of(width);
            let mut request = addressed_by_database(operation, database);
            request["TableName"] = json!(table);
            assert_modelled_refusal(
                &router,
                &format!("{operation} / a table name of {width} characters"),
                operation,
                &request,
                "EntityNotFoundException",
                &format!("Table {table} not found."),
            )
            .await;
        }
    }
}

/// `DeleteConnection` serves a `ConnectionName` past the modelled maximum too, and answers
/// its own connection miss — while its `CatalogId`, a member this operation models no input
/// error for, keeps the cross-service constraint refusal of the same bound.
#[tokio::test]
async fn the_connection_delete_serves_a_name_past_the_maximum_and_keeps_the_catalog_clause() {
    let router = emulator();

    for width in [MAX_NAME_CHARS, MAX_NAME_CHARS + 1, MAX_NAME_CHARS * 3] {
        let name = name_of(width);
        assert_modelled_refusal(
            &router,
            &format!("a connection name of {width} characters"),
            "DeleteConnection",
            &json!({ "ConnectionName": name }),
            "EntityNotFoundException",
            "Connection not found",
        )
        .await;
    }

    // The other side: the member this operation cannot word a refusal for is refused by the
    // boundary, in the constraint wording and its lowercase member.
    let (status, body) = call(
        &router,
        "DeleteConnection",
        &json!({
            "ConnectionName": "any_connection",
            "CatalogId": name_of(MAX_NAME_CHARS + 1),
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "an over-long CatalogId must be refused, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with("ValidationException"),
        "expected the constraint validator's error, got {body}"
    );
    assert!(
        constraint_message(&body)
            .contains("Member must have length less than or equal to 255"),
        "expected the constraint clause about the bound, got {body}"
    );
}

/// `GetSchemaVersion` serves a `SchemaVersionId` outside the form its modelled type declares —
/// `SchemaVersionIdString` is `length 36..36` with a hexadecimal `@pattern` — and answers the
/// schema miss the id resolved to.
///
/// The rows differ along how the id leaves that form: one character too many, one too few, a
/// value of the right width carrying characters the pattern does not admit, and one far past
/// the width.
#[tokio::test]
async fn the_schema_version_read_serves_an_id_outside_the_modelled_form() {
    let router = emulator();
    // (case, the SchemaVersionId the read carries)
    let rows: Vec<(&str, String)> = vec![
        (
            "one character past the modelled width",
            "0f0f0f0f-0000-4000-8000-0000000000000".to_string(),
        ),
        (
            "one character short of it",
            "0f0f0f0f-0000-4000-8000-00000000000".to_string(),
        ),
        (
            "the modelled width, outside the expression",
            "zzzzzzzz-zzzz-zzzz-zzzz-zzzzzzzzzzzz".to_string(),
        ),
        ("a plain word", "not-a-version-id".to_string()),
    ];

    for (case, version_id) in &rows {
        assert_modelled_refusal(
            &router,
            case,
            "GetSchemaVersion",
            &json!({ "SchemaVersionId": version_id }),
            "EntityNotFoundException",
            "Schema is not found",
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// The one bound the catalog holds a CatalogId to, in its own sentence
// ---------------------------------------------------------------------------

/// A `CatalogId` whose QUALIFIED form is longer than the size the Data Catalog admits is
/// refused as INVALID INPUT in the catalog's own sentence, by every operation that can state
/// it.
///
/// The qualified form is the one the catalog resolves and stores — the account whose Data
/// Catalog holds the catalog, the account separator, then the catalog's own path — so a
/// request that names the path alone is held to the limit minus the account prefix the
/// catalog qualifies it with ([`LONGEST_RESOLVED_CATALOG_PATH`]), and one that already carries
/// that prefix is measured whole. The size is measured in BYTES, as the sentence states, so a
/// value inside the limit in characters but past it in bytes is refused too.
///
/// The rows differ along the operation, how far past the limit the id reaches, whether the id
/// carries the account prefix, and whether its bytes and its characters are the same count.
#[tokio::test]
async fn a_catalog_id_past_the_catalogs_size_limit_is_invalid_input() {
    let router = emulator();
    // (case, the CatalogId the request carries). The multibyte row is inside the limit in
    // characters (200) and past it in bytes (400), which is what the sentence measures.
    let rows: Vec<(String, String)> = vec![
        (
            "one character past the longest path the catalog resolves".to_string(),
            "c".repeat(LONGEST_RESOLVED_CATALOG_PATH + 1),
        ),
        (
            "far past it".to_string(),
            "c".repeat(MAX_NAME_CHARS * 4),
        ),
        (
            "the same path behind the account prefix".to_string(),
            format!(
                "{ACCOUNT_ID}:{}",
                "c".repeat(LONGEST_RESOLVED_CATALOG_PATH + 1)
            ),
        ),
        (
            "inside the limit in characters, past it in bytes".to_string(),
            "\u{e9}".repeat(200),
        ),
    ];

    for operation in DATABASE_ADDRESSED_OPERATIONS {
        for (case, catalog_id) in &rows {
            let mut request = addressed_by_database(operation, ABSENT_DATABASE);
            request["CatalogId"] = json!(catalog_id);
            assert_modelled_refusal(
                &router,
                &format!("{operation} / {case}"),
                operation,
                &request,
                "InvalidInputException",
                CATALOG_ID_ABOVE_SIZE_LIMIT,
            )
            .await;
        }
    }

    // The listing that addresses a catalog without naming an entity inside it states the same
    // sentence: the check belongs to the member, not to the kind of operation reading it.
    assert_modelled_refusal(
        &router,
        "GetDatabases / one character past the longest path the catalog resolves",
        "GetDatabases",
        &json!({ "CatalogId": "c".repeat(LONGEST_RESOLVED_CATALOG_PATH + 1) }),
        "InvalidInputException",
        CATALOG_ID_ABOVE_SIZE_LIMIT,
    )
    .await;
}

/// The other side of that bound: a `CatalogId` whose qualified form FITS is inside it, so it is
/// resolved against the store like any other id — a well-formed id this account holds no
/// catalog under is the catalog's own miss, and the account's own id reaches the entity lookup.
#[tokio::test]
async fn a_catalog_id_whose_qualified_form_fits_is_resolved_against_the_store() {
    let router = emulator();

    for operation in DATABASE_ADDRESSED_OPERATIONS {
        for (case, catalog_id) in [
            (
                "a path at the longest the catalog resolves",
                "c".repeat(LONGEST_RESOLVED_CATALOG_PATH),
            ),
            (
                "the same path behind the account prefix",
                format!(
                    "{ACCOUNT_ID}:{}",
                    "c".repeat(LONGEST_RESOLVED_CATALOG_PATH)
                ),
            ),
        ] {
            let mut missing = addressed_by_database(operation, ABSENT_DATABASE);
            missing["CatalogId"] = json!(catalog_id);
            assert_modelled_refusal(
                &router,
                &format!("{operation} / {case}, naming no catalog"),
                operation,
                &missing,
                "EntityNotFoundException",
                CATALOG_NOT_FOUND,
            )
            .await;
        }

        let mut own = addressed_by_database(operation, ABSENT_DATABASE);
        own["CatalogId"] = json!(ACCOUNT_ID);
        assert_modelled_refusal(
            &router,
            &format!("{operation} / the account's own catalog"),
            operation,
            &own,
            "EntityNotFoundException",
            &format!("Database {ABSENT_DATABASE} not found."),
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// The keys an index names, judged against the table's own partition columns
// ---------------------------------------------------------------------------

/// An index KEY past the modelled maximum is served too: the registration reaches the table and
/// is judged against the table's OWN partition columns, so a key it does not partition by is
/// the catalog's own sentence naming the keys to verify — while a key with NO value at all is
/// the requirement the catalog states for the member itself.
///
/// The rows differ along the key's width — at the modelled maximum, one past it and far past it
/// — and, on the other side, along the key naming nothing at all.
#[tokio::test]
async fn an_index_key_past_the_modelled_maximum_is_judged_against_the_partition_columns() {
    let router = emulator();
    let database = "index_key_db";
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": database } }),
    )
    .await;
    ok(
        &router,
        "CreateTable",
        &json!({
            "DatabaseName": database,
            "TableInput": {
                "Name": "events",
                "StorageDescriptor": { "Columns": [ { "Name": "payload", "Type": "string" } ] },
                "PartitionKeys": [ { "Name": "day", "Type": "string" } ],
            },
        }),
    )
    .await;

    let register = |index_name: &str, keys: Vec<String>| {
        json!({
            "DatabaseName": database,
            "TableName": "events",
            "PartitionIndex": { "IndexName": index_name, "Keys": keys },
        })
    };

    for width in [MAX_NAME_CHARS, MAX_NAME_CHARS + 1, MAX_NAME_CHARS * 2] {
        let key = name_of(width);
        assert_modelled_refusal(
            &router,
            &format!("an index key of {width} characters"),
            "CreatePartitionIndex",
            &register("by_key", vec![key.clone()]),
            "InvalidInputException",
            &format!("IndexKeys not a part of PartitionColumns. Verify the indexKeys : [{key}]"),
        )
        .await;
    }

    // A key naming nothing at all: the member's own requirement, stated by the catalog.
    assert_modelled_refusal(
        &router,
        "an index key with no value",
        "CreatePartitionIndex",
        &register("by_nothing", vec![String::new()]),
        "InvalidInputException",
        "Key cannot be null or empty.",
    )
    .await;

    // The control: a key the table DOES partition by is registered, so the refusals above are
    // about the keys and not about a registration that refuses everything.
    ok(
        &router,
        "CreatePartitionIndex",
        &register("by_day", vec!["day".to_string()]),
    )
    .await;
    let listed = ok(
        &router,
        "GetPartitionIndexes",
        &json!({ "DatabaseName": database, "TableName": "events" }),
    )
    .await;
    let names: Vec<&str> = listed["PartitionIndexDescriptorList"]
        .as_array()
        .unwrap_or_else(|| panic!("expected the index list, got {listed}"))
        .iter()
        .filter_map(|index| index["IndexName"].as_str())
        .collect();
    assert_eq!(
        names,
        vec!["by_day"],
        "only the registration naming a partition key may have been stored, got {listed}"
    );
}

// ---------------------------------------------------------------------------
// The reads and listings that serve a value past a bound
// ---------------------------------------------------------------------------

/// The migration status read judges its `CatalogId` in no way: every id it is given is served,
/// whatever its width and whatever catalog it names, and reports the record held for it.
///
/// The rows differ along the id's width and form — the account's own, a name, one at the size
/// limit of every other catalog-addressed operation, and one far past it.
#[tokio::test]
async fn the_catalog_import_status_read_serves_every_catalog_id() {
    let router = emulator();
    // (case, the request body)
    let rows: Vec<(&str, Value)> = vec![
        ("no CatalogId at all", json!({})),
        ("the account's own id", json!({ "CatalogId": ACCOUNT_ID })),
        ("a name-shaped id", json!({ "CatalogId": "other-catalog" })),
        (
            "an id at the size limit",
            json!({ "CatalogId": "c".repeat(MAX_NAME_CHARS) }),
        ),
        (
            "an id far past the size limit",
            json!({ "CatalogId": "c".repeat(MAX_NAME_CHARS * 4) }),
        ),
    ];

    for (case, request) in &rows {
        let reported = ok(&router, "GetCatalogImportStatus", request).await;
        assert_eq!(
            reported["ImportStatus"]["ImportCompleted"],
            json!(true),
            "case {case}: expected the completion the service reports, got {reported}"
        );
    }
}

/// `GetDatabases` serves a `MaxResults` past the `@range` its modelled type declares: the page
/// is answered at the ceiling the listing publishes rather than refused.
///
/// The rows differ along how far past the maximum the page size reaches.
#[tokio::test]
async fn the_database_listing_serves_a_page_size_past_the_modelled_maximum() {
    let router = emulator();
    for index in 0..3 {
        ok(
            &router,
            "CreateDatabase",
            &json!({ "DatabaseInput": { "Name": format!("page_db_{index}") } }),
        )
        .await;
    }

    // `MaxResults`'s modelled maximum is 100 (`smithy_query(query="operation",
    // operation="GetDatabases")`); the rows sit at it and past it.
    for page_size in [100, 101, 1_000, 100_000] {
        let listed = ok(
            &router,
            "GetDatabases",
            &json!({ "MaxResults": page_size }),
        )
        .await;
        let listed_names: Vec<String> = listed["DatabaseList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {page_size}: expected a DatabaseList, got {listed}"))
            .iter()
            .filter_map(|database| database["Name"].as_str().map(str::to_string))
            .collect();
        for index in 0..3 {
            let expected = format!("page_db_{index}");
            assert!(
                listed_names.contains(&expected),
                "case {page_size}: expected {expected} in the page, got {listed_names:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The character set the schema registry states itself
// ---------------------------------------------------------------------------

/// A `CreateSchema` body naming its schema set `schema_name`, with the smallest definition the
/// Avro format accepts.
fn create_schema(schema_name: &str) -> Value {
    json!({
        "SchemaName": schema_name,
        "DataFormat": "AVRO",
        "Compatibility": "NONE",
        "SchemaDefinition":
            r#"{"type":"record","name":"Probe","fields":[{"name":"id","type":"string"}]}"#,
    })
}

/// Every character `SchemaRegistryNameString`'s `@pattern` admits is a legal schema-set name,
/// so a create that uses one is SERVED — the create returns the set it registered and a read
/// finds it.
///
/// The rows differ along which admitted character the name carries: the two symbols a reader
/// might take for separators, the dot, the hyphen and the underscore, both cases, and a name at
/// the modelled maximum length.
#[tokio::test]
async fn a_schema_name_inside_the_modelled_pattern_is_registered() {
    let router = emulator();
    // The pattern is `^[a-zA-Z0-9-_$#.]+$`
    // (`smithy_query(query="shape",shape="SchemaRegistryNameString")`), so every row below is
    // inside it.
    let names = vec![
        "probe$set".to_string(),
        "probe#set".to_string(),
        "probe$#set".to_string(),
        "probe.set-1_v2".to_string(),
        "PROBE$Set".to_string(),
        "$#.-_".to_string(),
        format!("probe${}", "s".repeat(MAX_NAME_CHARS - 6)),
    ];

    for name in &names {
        let created = ok(&router, "CreateSchema", &create_schema(name)).await;
        assert_eq!(
            created["SchemaName"].as_str(),
            Some(name.as_str()),
            "case {name:?}: the create must report the set it registered, got {created}"
        );
        // Round trip: the registered set is readable back under the name it was created with.
        let read = ok(
            &router,
            "GetSchema",
            &json!({
                "SchemaId": {
                    "RegistryName": DEFAULT_REGISTRY_NAME,
                    "SchemaName": name,
                },
            }),
        )
        .await;
        assert_eq!(
            read["SchemaName"].as_str(),
            Some(name.as_str()),
            "case {name:?}: the registered set must be readable back, got {read}"
        );
    }
}

/// A registry or schema-set name carrying a character that pattern does NOT admit is refused by
/// the registry itself: the operation's modelled `InvalidInputException`, carrying the
/// registry's own sentence naming the parameter — never the cross-service constraint refusal.
///
/// The rows differ along the operation, the member the name was carried at (at the top of the
/// request and inside the wrapper a resource is addressed by) and which character outside the
/// set the name carries.
#[tokio::test]
async fn a_registry_name_outside_the_modelled_pattern_is_refused_by_the_registry() {
    let router = emulator();
    // (case, operation, request, the parameter the sentence names)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a schema name carrying an at sign",
            "CreateSchema",
            create_schema("probe@set"),
            "schemaName",
        ),
        (
            "a schema name carrying a space",
            "CreateSchema",
            create_schema("probe set"),
            "schemaName",
        ),
        (
            "a schema name carrying a slash",
            "CreateSchema",
            create_schema("probe/set"),
            "schemaName",
        ),
        (
            "a schema name outside ASCII",
            "CreateSchema",
            create_schema("probé"),
            "schemaName",
        ),
        (
            "a registry name inside the create's RegistryId",
            "CreateSchema",
            {
                let mut body = create_schema("probe_set");
                body["RegistryId"] = json!({ "RegistryName": "probe@registry" });
                body
            },
            "registryName",
        ),
        (
            "a registry name a create addresses the registry by",
            "CreateRegistry",
            json!({ "RegistryName": "probe@registry" }),
            "registryName",
        ),
        (
            "a schema name a read addresses the set by",
            "GetSchema",
            json!({
                "SchemaId": {
                    "RegistryName": DEFAULT_REGISTRY_NAME,
                    "SchemaName": "probe@set",
                },
            }),
            "schemaName",
        ),
        (
            "a registry name a read addresses the registry by",
            "GetRegistry",
            json!({ "RegistryId": { "RegistryName": "probe@registry" } }),
            "registryName",
        ),
    ];

    for (case, operation, request, parameter) in &rows {
        assert_modelled_refusal(
            &router,
            case,
            operation,
            request,
            "InvalidInputException",
            &parameter_value_not_valid(parameter),
        )
        .await;
    }

    // Nothing was registered by any of the refused creates: the default registry holds only
    // the set the suite above created, and here none at all.
    let listed = ok(&router, "ListSchemas", &json!({})).await;
    assert_eq!(
        listed["Schemas"].as_array().map(Vec::len),
        Some(0),
        "a refused create must register nothing, got {listed}"
    );
}

// ---------------------------------------------------------------------------
// The character set a registry DESCRIPTION is written from
// ---------------------------------------------------------------------------

/// Every registry operation that takes a `Description`, as `(operation, a request carrying
/// `description`)`: the sentence is the registry's, so it holds for every member targeting the
/// type a description is written in, whichever operation read it.
fn described_registry_requests(description: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("CreateRegistry", {
            json!({ "RegistryName": "described_registry", "Description": description })
        }),
        ("CreateSchema", {
            let mut body = create_schema("described_set");
            body["Description"] = json!(description);
            body
        }),
        (
            "UpdateRegistry",
            json!({
                "RegistryId": { "RegistryName": DEFAULT_REGISTRY_NAME },
                "Description": description,
            }),
        ),
        (
            "UpdateSchema",
            json!({
                "SchemaId": {
                    "RegistryName": DEFAULT_REGISTRY_NAME,
                    "SchemaName": "described_target",
                },
                "Compatibility": "NONE",
                "Description": description,
            }),
        ),
    ]
}

/// A `Description` carrying a character the type that member targets does NOT admit is refused
/// by the registry itself, in the operation's own `InvalidInputException` naming the parameter —
/// and nothing is written.
///
/// The rows differ along the operation that read the member and which character outside the
/// expression the description carries: control characters below the space other than the three
/// the expression admits, and the two non-characters its ranges stop short of.
#[tokio::test]
async fn a_description_outside_the_modelled_character_set_is_refused_by_the_registry() {
    // (case, the description the request carries). `DescriptionString`'s expression admits
    // U+0020..U+D7FF, U+E000..U+FFFD, the astral planes and `\r`, `\n`, `\t`
    // (`smithy_query(query="shape",shape="DescriptionString")`), so every row is outside it.
    let rows: Vec<(&str, String)> = vec![
        ("a NUL", "a\u{0000}description".to_string()),
        ("a bell", "a\u{0007}description".to_string()),
        ("a vertical tab", "a\u{000B}description".to_string()),
        ("a form feed", "a\u{000C}description".to_string()),
        ("an escape", "a\u{001B}description".to_string()),
        ("a unit separator", "a\u{001F}description".to_string()),
        (
            "the non-character just past the expression's last admitted character",
            "a\u{FFFE}description".to_string(),
        ),
        (
            "the last code point of the plane",
            "a\u{FFFF}description".to_string(),
        ),
    ];

    for (case, description) in &rows {
        let router = emulator();
        // The set `UpdateSchema` addresses has to exist for its row to reach the member.
        ok(&router, "CreateSchema", &create_schema("described_target")).await;

        for (operation, request) in described_registry_requests(description) {
            assert_modelled_refusal(
                &router,
                &format!("{operation} / {case}"),
                operation,
                &request,
                "InvalidInputException",
                &parameter_value_not_valid("description"),
            )
            .await;
        }

        // Nothing the refused writes carried was stored: no registry was created, no set was
        // added, and the set that existed carries no description.
        let read = ok(
            &router,
            "GetSchema",
            &json!({
                "SchemaId": {
                    "RegistryName": DEFAULT_REGISTRY_NAME,
                    "SchemaName": "described_target",
                },
            }),
        )
        .await;
        assert!(
            read.get("Description").is_none_or(Value::is_null),
            "case {case}: a refused update must store no description, got {read}"
        );
        let registries = ok(&router, "ListRegistries", &json!({})).await;
        assert!(
            !registries.to_string().contains("described_registry"),
            "case {case}: a refused create must register nothing, got {registries}"
        );
    }
}

/// The other side of that set: a description written from characters the expression DOES admit
/// is stored and read back byte for byte, line breaks and all.
///
/// The rows differ along which admitted character the description carries — the three control
/// characters the expression names, characters outside ASCII, the ends of its two ranges and a
/// character from the astral planes.
#[tokio::test]
async fn a_description_inside_the_modelled_character_set_is_stored() {
    // Every row is inside `DescriptionString`'s expression.
    let rows: Vec<(&str, String)> = vec![
        ("plain text", "a plain description".to_string()),
        ("a newline", "first line\nsecond line".to_string()),
        ("a carriage return", "first line\r\nsecond line".to_string()),
        ("a tab", "column\tseparated".to_string()),
        ("characters outside ASCII", "descripci\u{f3}n".to_string()),
        (
            "the last character of the expression's first range",
            "edge \u{D7FF}".to_string(),
        ),
        (
            "the first character of its second range",
            "edge \u{E000}".to_string(),
        ),
        (
            "the last character of its second range",
            "edge \u{FFFD}".to_string(),
        ),
        (
            "a character from the astral planes",
            "edge \u{1F600}".to_string(),
        ),
    ];

    for (case, description) in &rows {
        let router = emulator();
        let mut body = create_schema("described_set");
        body["Description"] = json!(description);
        let created = ok(&router, "CreateSchema", &body).await;
        assert_eq!(
            created["Description"].as_str(),
            Some(description.as_str()),
            "case {case}: the create must report the description it stored, got {created}"
        );
        let read = ok(
            &router,
            "GetSchema",
            &json!({
                "SchemaId": {
                    "RegistryName": DEFAULT_REGISTRY_NAME,
                    "SchemaName": "described_set",
                },
            }),
        )
        .await;
        assert_eq!(
            read["Description"].as_str(),
            Some(description.as_str()),
            "case {case}: the stored description must read back byte for byte, got {read}"
        );
    }
}
