// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the requirement a member's modelled `@pattern` (and, for a catalog
//! name, its modelled `@length`) states about the REQUEST.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rule under test: a value a member's modelled expression does not admit is refused with
//! HTTP 400 before any state this service holds is read or written — in the constraint
//! envelope naming the member and quoting the expression, or, on the schema registry's own
//! surface, in that surface's own sentence naming the parameter. Nothing has to be stored
//! under the name for the check to run, so such a request is never answered from a lookup and
//! never stored.
//!
//! The rows differ along what the rule generalises over: which operation carries the member
//! (reads, writes, a batch and a listing, including operations no recording of this rule
//! covers), which member of it carries the value (a resource's own name, the database it is
//! addressed in, a job name, a filter expression, a description), which character outside the
//! expression the value carries, and — on the other side of the rule — values the expression
//! admits, which must still reach the lookup.

use serde_json::{json, Value};

use crate::wire::{
    call, constraint_message, emulator, error_code, error_message, ok, ACCOUNT_ID,
};

/// `NameString`'s modelled `@pattern`, as the model writes it
/// (`smithy_query(query="shape",shape="NameString")`). `CatalogIdString`, `FilterString` and
/// `HashString` declare the very same expression, so one constant states the requirement every
/// row below is about.
const NAME_STRING_PATTERN: &str = r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$";

/// `DescriptionString`'s modelled `@pattern`
/// (`smithy_query(query="shape",shape="DescriptionString")`): the same ranges plus the two
/// line-break characters, so a description may be written over several lines.
const DESCRIPTION_STRING_PATTERN: &str =
    r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";

/// The `@length` MAXIMUM of the type a catalog is named by (`CatalogNameString`,
/// `smithy_query(query="shape",shape="CatalogNameString")`).
const CATALOG_NAME_MAXIMUM: usize = 64;

/// The length the catalog surface publishes as the longest name it reads at all, past which
/// it states its own sentence rather than the constraint report.
const CATALOG_NAME_PUBLISHED_MAXIMUM: usize = 128;

/// The whole sentence the Data Catalog refuses a `CatalogId` outside the spelling it publishes
/// for one with. Written here independently of the service, so the suite pins the wording and
/// not the code.
const CATALOG_ID_INVALID: &str = "Catalog id is invalid. The catalog id must be prepended with \
     the account id prefix and can only contain lowercase letters, numbers, underscores, and \
     slashes.";

/// The database the rows that address an EXISTING entity are stored under, so a refusal of
/// those rows cannot be a miss.
const DATABASE: &str = "pattern_probe_db";

/// The table stored in [`DATABASE`], for the same reason.
const TABLE: &str = "events";

/// The refusal a value outside a member's expression must carry: AWS's validation-error
/// envelope over the one clause that fired, naming the value submitted, the member path it was
/// sent at and the expression it had to satisfy.
fn expected_pattern_clause(member: &str, value: &str, pattern: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {}",
        // A per-member clause quotes the expression without the anchoring pair, the rendering
        // `service_common::validation::unanchored` owns for every service here.
        ::service_common::validation::unanchored(pattern)
    )
}

/// The refusal a catalog name past its modelled maximum must carry: the same envelope over the
/// bound the catalog's own name type declares.
fn expected_length_clause(value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'name' failed to satisfy constraint: \
         Member must have length less than or equal to {CATALOG_NAME_MAXIMUM}"
    )
}

/// The registry's own sentence for a member whose value is outside the expression its modelled
/// type declares: the parameter named, the value withheld.
fn expected_registry_sentence(parameter: &str) -> String {
    format!(
        "The parameter value contains one or more characters that are not valid. Parameter \
         Name: {parameter}"
    )
}

/// Store the database and table the rows addressing an existing entity use.
async fn given_a_database_and_table(router: &smithy_server_runtime::MultiServiceRouter) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": { "Name": TABLE, "TableType": "EXTERNAL_TABLE" },
        }),
    )
    .await;
}

// ---------------------------------------------------------------------------
// A value the member's expression does not admit
// ---------------------------------------------------------------------------

/// A value carrying a character its member's expression does not admit is refused as a
/// malformed request — HTTP 400 `ValidationException`, in AWS's constraint wording naming the
/// member it was sent at — whatever the lookup behind that member would have said.
#[tokio::test]
async fn a_value_outside_its_members_pattern_is_refused_before_the_lookup() {
    let router = emulator();
    given_a_database_and_table(&router).await;

    // (case, operation, request, the member a clause names, the value that broke it).
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "a create, a control character in the database it writes into",
            "CreateTable",
            json!({
                "DatabaseName": "probe\u{0001}db",
                "TableInput": { "Name": TABLE },
            }),
            "databaseName",
            "probe\u{0001}db".to_string(),
        ),
        (
            "a read of a database by its own name",
            "GetDatabase",
            json!({ "Name": "probe\u{0001}db" }),
            "name",
            "probe\u{0001}db".to_string(),
        ),
        (
            "a read of a table, the database it is addressed in",
            "GetTable",
            json!({ "DatabaseName": "probe\u{0001}db", "Name": TABLE }),
            "databaseName",
            "probe\u{0001}db".to_string(),
        ),
        (
            "a read of a table by its own name, inside a database that IS stored",
            "GetTable",
            json!({ "DatabaseName": DATABASE, "Name": "events\u{0001}" }),
            "name",
            "events\u{0001}".to_string(),
        ),
        (
            "a listing of a database's tables",
            "GetTables",
            json!({ "DatabaseName": "probe\u{0001}db" }),
            "databaseName",
            "probe\u{0001}db".to_string(),
        ),
        (
            "a listing of a table's partitions",
            "GetPartitions",
            json!({ "DatabaseName": "probe\u{0001}db", "TableName": TABLE }),
            "databaseName",
            "probe\u{0001}db".to_string(),
        ),
        (
            "a batch stop, a newline in the job name",
            "BatchStopJobRun",
            json!({ "JobName": "nightly\njob", "JobRunIds": ["jr_00000000000000000"] }),
            "jobName",
            "nightly\njob".to_string(),
        ),
        (
            "a delete, an operation no recording of this rule covers",
            "DeleteDatabase",
            json!({ "Name": "probe\rdb" }),
            "name",
            "probe\rdb".to_string(),
        ),
        (
            "a job read, another operation no recording of this rule covers",
            "GetJob",
            json!({ "JobName": "nightly\u{0007}job" }),
            "jobName",
            "nightly\u{0007}job".to_string(),
        ),
        (
            "a member that is no name at all: the filter a table listing is narrowed by",
            "GetTables",
            json!({ "DatabaseName": DATABASE, "Expression": "ev\u{0000}*" }),
            "expression",
            "ev\u{0000}*".to_string(),
        ),
        (
            "a non-character the expression's ranges stop short of",
            "GetDatabase",
            json!({ "Name": "probe\u{FFFF}db" }),
            "name",
            "probe\u{FFFF}db".to_string(),
        ),
    ];

    for (case, operation, request, member, value) in &rows {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case}: {operation} must refuse a malformed value, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("ValidationException"),
            "case {case}: expected ValidationException from {operation}, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            constraint_message(&body),
            expected_pattern_clause(member, value, NAME_STRING_PATTERN),
            "case {case}: unexpected wording from {operation}"
        );
    }

    // Nothing the refused writes above described may have been stored: the create that named
    // a malformed database must not have conjured one, and the delete must not have removed
    // the database that IS stored.
    let (status, body) = call(&router, "GetDatabase", &json!({ "Name": "probe\u{0001}db" })).await;
    assert_eq!(
        status, 400,
        "the refused create must have stored nothing, got {status} with {body}"
    );
    ok(&router, "GetDatabase", &json!({ "Name": DATABASE })).await;

    // The one member of these requests that is NOT answered this way: the Data Catalog a
    // request addresses, which every operation that resolves one holds to the service's own
    // narrower grammar for an id — so a value outside the member's expression is refused by
    // that grammar, in the service's own sentence, rather than by the expression.
    let (status, body) = call(
        &router,
        "GetDatabase",
        &json!({ "CatalogId": "probe\u{000B}catalog", "Name": DATABASE }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a malformed catalog id must be refused, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with("InvalidInputException"),
        "a malformed catalog id earns the catalog's own refusal, got {} in {body}",
        error_code(&body)
    );
    assert_eq!(
        error_message(&body),
        CATALOG_ID_INVALID,
        "unexpected wording for a malformed catalog id"
    );
}

// ---------------------------------------------------------------------------
// A value the expression admits
// ---------------------------------------------------------------------------

/// A value the member's expression admits is a well-formed request, so it reaches the lookup:
/// a name nothing is stored under earns the modelled miss, and a name that IS stored is
/// served.
#[tokio::test]
async fn a_value_the_pattern_admits_reaches_the_lookup() {
    let router = emulator();
    given_a_database_and_table(&router).await;

    // (case, operation, request). Each row carries only characters the expression admits —
    // a tab is the one control character among them, and its ranges cover the printable
    // basic plane and the astral planes it spells as a surrogate pair.
    let missing: Vec<(&str, &str, Value)> = vec![
        ("a plain name nothing is stored under", "GetDatabase", json!({ "Name": "no_such_db" })),
        (
            "a tab, the one control character the expression admits",
            "GetDatabase",
            json!({ "Name": "no\tsuch\tdb" }),
        ),
        (
            "a character from the astral planes",
            "GetDatabase",
            json!({ "Name": "no-such-db-😀" }),
        ),
        (
            "the last character of the expression's first range",
            "GetDatabase",
            json!({ "Name": "no\u{D7FF}db" }),
        ),
        (
            "a table name nothing is stored under, in a database that is",
            "GetTable",
            json!({ "DatabaseName": DATABASE, "Name": "no_such_table" }),
        ),
    ];

    for (case, operation, request) in &missing {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case}: {operation} must answer the miss, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException from {operation}, got {} in {body}",
            error_code(&body)
        );
    }

    // And the entities that ARE stored are served, so the refusals above are about the value
    // and not about a layer that refuses everything.
    let table = ok(
        &router,
        "GetTable",
        &json!({ "DatabaseName": DATABASE, "Name": TABLE }),
    )
    .await;
    assert_eq!(
        table["Table"]["Name"].as_str(),
        Some(TABLE),
        "the stored table must be served, got {table}"
    );
    ok(&router, "GetTables", &json!({ "DatabaseName": DATABASE })).await;
    // A job name the expression admits reaches the batch stop, which reports per entry
    // rather than refusing the request.
    let stopped = ok(
        &router,
        "BatchStopJobRun",
        &json!({ "JobName": "no-such-job", "JobRunIds": ["jr_00000000000000000"] }),
    )
    .await;
    assert!(
        stopped.is_object(),
        "a well-formed job name must reach the batch stop, got {stopped}"
    );
}

// ---------------------------------------------------------------------------
// The schema registry's own sentence
// ---------------------------------------------------------------------------

/// The schema registry words a value outside a member's expression itself: its modelled
/// `InvalidInputException` naming the parameter, with nothing stored — and a value the
/// expression admits is stored and read back.
#[tokio::test]
async fn the_schema_registry_words_a_value_outside_a_members_pattern_itself() {
    let router = emulator();

    const DEFINITION: &str = concat!(
        r#"{"type":"record","name":"Payment","namespace":"com.example","fields":"#,
        r#"[{"name":"id","type":"string"}]}"#
    );

    // (case, request, the parameter the sentence names).
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a bell in the description, which its expression does not admit",
            json!({
                "SchemaName": "pattern-probe-schema",
                "DataFormat": "AVRO",
                "SchemaDefinition": DEFINITION,
                "Description": "the\u{0007}schema",
            }),
            "description",
        ),
        (
            "a character the schema name's own expression does not admit",
            json!({
                "SchemaName": "pattern-probe-schema@v1",
                "DataFormat": "AVRO",
                "SchemaDefinition": DEFINITION,
            }),
            "schemaName",
        ),
    ];

    for (case, request, parameter) in &rows {
        let (status, body) = call(&router, "CreateSchema", request).await;
        assert_eq!(
            status, 400,
            "case {case}: the create must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            expected_registry_sentence(parameter),
            "case {case}: unexpected wording"
        );
    }

    // The refused creates stored nothing: the schema name they named is still free.
    let (status, body) = call(
        &router,
        "GetSchema",
        &json!({ "SchemaId": { "SchemaName": "pattern-probe-schema", "RegistryName": "default-registry" } }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a refused create must store no schema, got {status} with {body}"
    );

    // A description the expression admits — line breaks and tabs included — is stored and
    // read back.
    let described = "first line\r\n\tsecond line";
    ok(
        &router,
        "CreateSchema",
        &json!({
            "SchemaName": "pattern-probe-schema",
            "DataFormat": "AVRO",
            "SchemaDefinition": DEFINITION,
            "Description": described,
        }),
    )
    .await;
    let read = ok(
        &router,
        "GetSchema",
        &json!({ "SchemaId": { "SchemaName": "pattern-probe-schema", "RegistryName": "default-registry" } }),
    )
    .await;
    assert_eq!(
        read["Description"].as_str(),
        Some(described),
        "the stored description must be read back as sent, got {read}"
    );
    assert!(
        ::service_common::unapplied_patterns::modelled_pattern_admits(
            DESCRIPTION_STRING_PATTERN,
            described
        ),
        "the row the create stores must be one the member's expression admits: {described:?}"
    );
}

// ---------------------------------------------------------------------------
// A catalog name past the length its own type declares
// ---------------------------------------------------------------------------

/// Every segment of a `CatalogId` is a catalog NAME, so one longer than the maximum that name
/// type declares is a malformed address and not a miss: it is refused with the constraint
/// clause naming the catalog's own `name`, before the store is read.
#[tokio::test]
async fn a_catalog_name_past_its_modelled_length_is_refused_before_the_lookup() {
    let router = emulator();

    let just_past = "c".repeat(CATALOG_NAME_MAXIMUM + 1);
    let far_past = "c".repeat(CATALOG_NAME_PUBLISHED_MAXIMUM);
    // (case, the id the request addresses, the segment the clause must quote).
    let rows: Vec<(&str, String, String)> = vec![
        (
            "one character past the maximum",
            just_past.clone(),
            just_past.clone(),
        ),
        (
            "far past the maximum, still inside the published ceiling",
            far_past.clone(),
            far_past.clone(),
        ),
        (
            "an over-long segment inside a nested id",
            format!("parent/{just_past}"),
            just_past.clone(),
        ),
        (
            "an over-long name behind the account that holds it",
            format!("{ACCOUNT_ID}:{just_past}"),
            just_past.clone(),
        ),
    ];

    for (case, catalog_id, segment) in &rows {
        let (status, body) = call(&router, "GetCatalog", &json!({ "CatalogId": catalog_id })).await;
        assert_eq!(
            status, 400,
            "case {case}: an over-long catalog name must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("ValidationException"),
            "case {case}: expected ValidationException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            constraint_message(&body),
            expected_length_clause(segment),
            "case {case}: unexpected wording for {catalog_id:?}"
        );
    }

    // A name past the length the surface PUBLISHES is refused in that surface's own sentence
    // instead, which names the ceiling it enforced and nothing of the request.
    for (case, catalog_id) in [
        (
            "one character past the published ceiling",
            "c".repeat(CATALOG_NAME_PUBLISHED_MAXIMUM + 1),
        ),
        (
            "far past the published ceiling, still inside the length the member declares",
            "c".repeat(200),
        ),
        (
            "past the length the member itself declares, which the surface answers first",
            "c".repeat(300),
        ),
        (
            "an over-long segment inside a nested id",
            format!("parent/{}", "c".repeat(CATALOG_NAME_PUBLISHED_MAXIMUM + 1)),
        ),
    ] {
        let (status, body) = call(&router, "GetCatalog", &json!({ "CatalogId": &catalog_id })).await;
        assert_eq!(
            status, 400,
            "case {case}: a name past the published ceiling must be refused, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            format!("Catalog name cannot exceed the length of {CATALOG_NAME_PUBLISHED_MAXIMUM}"),
            "case {case}: unexpected wording"
        );
    }

    // An id past the member's own modelled length whose every SEGMENT is inside the published
    // ceiling is no statement about a catalog name at all, so it keeps the constraint envelope
    // over the member the id travelled in rather than naming a ceiling it never crossed.
    let short_segments: Vec<String> = (0..8).map(|index| format!("segment{index}-{}", "s".repeat(30))).collect();
    let nested = short_segments.join("/");
    assert!(
        nested.chars().count() > 255
            && short_segments
                .iter()
                .all(|segment| segment.chars().count() <= CATALOG_NAME_PUBLISHED_MAXIMUM),
        "the row must break the member's own length with every segment inside the published \
         ceiling, got {} characters over {} segments",
        nested.chars().count(),
        short_segments.len()
    );
    let (status, body) = call(&router, "GetCatalog", &json!({ "CatalogId": &nested })).await;
    assert_eq!(
        status, 400,
        "an id past the member's own length must be refused, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with("ValidationException"),
        "an id of short segments must keep the constraint envelope, got {} in {body}",
        error_code(&body)
    );
    assert!(
        constraint_message(&body).contains("at 'catalogId' failed to satisfy constraint: Member \
             must have length less than or equal to 255"),
        "the clause must name the member the id travelled in and its own bound, got {:?}",
        constraint_message(&body)
    );

    // A name AT the maximum is a well-formed address, so it reaches the lookup: a miss while
    // nothing is stored under it, and the catalog itself once a create stored one.
    let at_maximum = "c".repeat(CATALOG_NAME_MAXIMUM);
    let (status, body) = call(&router, "GetCatalog", &json!({ "CatalogId": at_maximum })).await;
    assert_eq!(
        status, 400,
        "a name at the maximum must reach the lookup, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with("EntityNotFoundException"),
        "a name at the maximum must earn the miss, got {} in {body}",
        error_code(&body)
    );
    ok(
        &router,
        "CreateCatalog",
        &json!({
            "Name": at_maximum,
            "CatalogInput": {
                "Description": "a catalog named at the maximum",
                "FederatedCatalog": {
                    "Identifier":
                        format!("arn:aws:s3tables:us-east-1:{ACCOUNT_ID}:bucket/{at_maximum}"),
                    "ConnectionName": "aws:s3tables",
                },
            },
        }),
    )
    .await;
    let read = ok(&router, "GetCatalog", &json!({ "CatalogId": at_maximum })).await;
    assert_eq!(
        read["Catalog"]["Name"].as_str(),
        Some(at_maximum.as_str()),
        "the catalog stored at the maximum must be served, got {read}"
    );
}
