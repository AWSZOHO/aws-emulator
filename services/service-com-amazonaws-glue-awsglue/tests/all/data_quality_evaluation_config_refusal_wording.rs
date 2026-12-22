// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the WORDING of the two refusals the Glue data quality EVALUATION
//! CONFIGURATION surface answers.
//!
//! The rules under test:
//!
//! * a request addressing a configuration by `Name` that this account holds none under is
//!   refused `EntityNotFoundException` with the sentence the service words that miss in —
//!   the account whose namespace was searched and the name the request sent, with the
//!   resource named in the PROSE the operations describe it in ("a data quality evaluation
//!   configuration", `smithy_query operation=GetDataQualityEvaluationConfig`) rather than by
//!   a title-cased API noun — the SAME sentence on every surface that addresses one that way
//!   (the read, the update and the delete);
//! * a create replaying a `ClientToken` a stored configuration was created with, while
//!   describing a different configuration, is refused `IdempotentParameterMismatchException`
//!   ("the same unique identifier was associated with two different records") with the
//!   sentence naming the stored configuration that identifier already names and the token the
//!   request replayed, so a caller can tell WHICH of its replays collided.
//!
//! Each suite is a table whose rows differ along what the rule generalises over: the
//! requested name's value, length, casing and character set and which operation of the
//! family asks it (the miss), and the token's length and character set, which member of the
//! description differs and whether the replay asks for the stored configuration's own name
//! or another (the mismatch). The expected sentences are written out as literals, not read
//! from the service's own helpers, so the suite pins the wording rather than restating it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The error codes the two refusals carry (`smithy_query
/// operation=CreateDataQualityEvaluationConfig,GetDataQualityEvaluationConfig,
/// DeleteDataQualityEvaluationConfig`).
const NOT_FOUND: &str = "EntityNotFoundException";
const TOKEN_MISMATCH: &str = "IdempotentParameterMismatchException";

/// The database, table and role every configuration below is described with. No IAM is
/// mounted beside Glue here, so nothing is known about the role and no create is refused for
/// it.
const DATABASE: &str = "sales";
const TABLE: &str = "orders";
const ROLE: &str = "GlueDataQualityEvaluationRole";

/// The operations that address a configuration by `Name` alone and so report a name this
/// account holds none under: the read, the update that patches a stored record and the
/// delete that removes one. `UpdateDataQualityEvaluationConfig` requires only `Name`
/// ("**required** — The name of the data quality evaluation configuration to update"), so
/// each of them is driven with the same one-member request.
const ADDRESSED_BY_NAME: [&str; 3] = [
    "GetDataQualityEvaluationConfig",
    "UpdateDataQualityEvaluationConfig",
    "DeleteDataQualityEvaluationConfig",
];

/// The sentence this service words a configuration miss in: the account whose namespace was
/// searched and then the name the request sent.
fn expected_miss(name: &str) -> String {
    format!("Cannot find data quality evaluation configuration in account {ACCOUNT_ID} with name {name}")
}

/// The sentence this service words a replayed-token mismatch in: the configuration the token
/// DID create and the token the request replayed.
fn expected_mismatch(stored_name: &str, token: &str) -> String {
    format!(
        "Data quality evaluation configuration {stored_name} was created with client token \
         {token} and different parameters"
    )
}

/// Names spanning the axis the miss template generalises over. `NameString` is "len 1..255"
/// over a pattern that admits every printable character
/// (`smithy_query operation=GetDataQualityEvaluationConfig`), so the rows stretch across
/// length, casing, punctuation and whitespace.
fn absent_names() -> Vec<(String, String)> {
    vec![
        (
            "a name nothing created".to_string(),
            "no-such-configuration".to_string(),
        ),
        ("a single character".to_string(), "x".to_string()),
        ("mixed case".to_string(), "MissingConfiguration".to_string()),
        (
            "punctuation and digits".to_string(),
            "team.data_lake-2026.raw".to_string(),
        ),
        (
            "a name carrying spaces".to_string(),
            "orders daily 2026".to_string(),
        ),
        ("at the 255 ceiling".to_string(), "n".repeat(255)),
    ]
}

/// Tokens spanning the axis the mismatch template generalises over: `ClientTokenString` is
/// "len 1..64, pattern ^[a-zA-Z0-9_-]+$" (`smithy_query
/// operation=CreateDataQualityEvaluationConfig`), so the rows are a single character, a
/// mixed-case token carrying both punctuation marks that pattern admits, and one at the 64
/// ceiling.
fn tokens() -> Vec<(&'static str, String)> {
    vec![
        ("a single character token", "t".to_string()),
        (
            "a mixed-case token with both admitted marks",
            "Replay_Token-42".to_string(),
        ),
        ("at the 64 ceiling", "k".repeat(64)),
    ]
}

/// A `DataSource` naming the Data Catalog tables a configuration applies to.
fn data_source(database: &str, pattern: Option<&str>) -> Value {
    let mut tables = json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": database });
    if let Some(pattern) = pattern {
        tables["TableNamePattern"] = json!(pattern);
    }
    json!({ "GlueTables": tables })
}

/// The create body for a TABLE-level configuration evaluated on `schedule`.
fn create_body(name: &str, token: &str, schedule: &str) -> Value {
    json!({
        "Name": name,
        "Level": "TABLE",
        "DataSource": data_source(DATABASE, Some(TABLE)),
        "Role": ROLE,
        "Triggers": ["SCHEDULE"],
        "ScheduleExpression": schedule,
        "ClientToken": token,
    })
}

/// Assert one refusal: HTTP 400, `code`, and `expected` verbatim.
async fn assert_refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
    code: &str,
    expected: &str,
) {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?} via {operation}: expected 400, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with(code),
        "case {case:?} via {operation}: expected {code}, got {:?} in {body}",
        error_code(&body)
    );
    assert_eq!(
        error_message(&body),
        expected,
        "case {case:?} via {operation}: expected Message {expected:?}, got {:?}",
        error_message(&body)
    );
}

// ---------------------------------------------------------------------------
// The miss
// ---------------------------------------------------------------------------

/// RULE: every operation that addresses a data quality evaluation configuration by `Name`
/// reports a name this account holds none under with ONE sentence — the account searched and
/// the name sent, with the resource worded in prose.
#[tokio::test]
async fn a_configuration_miss_is_worded_the_same_on_every_surface_that_addresses_one() {
    let router = emulator();

    // One configuration IS held, under a name none of the rows asks for, so what the rows
    // drive is a miss of the name and not an empty store.
    ok(
        &router,
        "CreateDataQualityEvaluationConfig",
        &create_body("held-configuration", "held-token", "cron(0 6 * * ? *)"),
    )
    .await;

    for (case, name) in &absent_names() {
        for operation in ADDRESSED_BY_NAME {
            assert_refusal(
                &router,
                case,
                operation,
                &json!({ "Name": name }),
                NOT_FOUND,
                &expected_miss(name),
            )
            .await;
        }
    }
}

/// RULE: a configuration the delete removed is a name this account holds none under — the
/// read and a second delete answer the very same sentence — and the name is free for another
/// create, which the reader then serves.
#[tokio::test]
async fn a_deleted_configuration_misses_with_that_sentence_and_frees_its_name() {
    let router = emulator();
    let name = "retired-configuration";

    ok(
        &router,
        "CreateDataQualityEvaluationConfig",
        &create_body(name, "first-token", "cron(0 6 * * ? *)"),
    )
    .await;
    ok(
        &router,
        "DeleteDataQualityEvaluationConfig",
        &json!({ "Name": name }),
    )
    .await;

    for operation in ADDRESSED_BY_NAME {
        assert_refusal(
            &router,
            "the deleted configuration",
            operation,
            &json!({ "Name": name }),
            NOT_FOUND,
            &expected_miss(name),
        )
        .await;
    }

    // The name is reusable: a create registers it again and the read serves the new record.
    ok(
        &router,
        "CreateDataQualityEvaluationConfig",
        &create_body(name, "second-token", "cron(0 7 * * ? *)"),
    )
    .await;
    let read = ok(
        &router,
        "GetDataQualityEvaluationConfig",
        &json!({ "Name": name }),
    )
    .await;
    assert_eq!(
        read.get("Name").and_then(Value::as_str),
        Some(name),
        "case the re-created configuration: the read must serve the name again, got {read}"
    );
    assert_eq!(
        read.get("ScheduleExpression").and_then(Value::as_str),
        Some("cron(0 7 * * ? *)"),
        "case the re-created configuration: the read must report the new schedule, got {read}"
    );
}

// ---------------------------------------------------------------------------
// The replayed token
// ---------------------------------------------------------------------------

/// RULE: a create replaying a stored configuration's `ClientToken` while describing a
/// different configuration is refused with the sentence naming the configuration that token
/// created and the token itself, whichever member of the description differs and whichever
/// name the replay asks for.
#[tokio::test]
async fn a_replayed_token_describing_another_configuration_names_it_and_the_token() {
    let router = emulator();

    for (token_case, token) in tokens() {
        let stored = format!("configuration-for-{token_case}").replace(' ', "-");
        let schedule = "cron(15 3 1 1 ? *)";
        ok(
            &router,
            "CreateDataQualityEvaluationConfig",
            &create_body(&stored, &token, schedule),
        )
        .await;

        // Each row replays the token with ONE member of the description changed. The last
        // row asks for a configuration of another NAME, which is the same identifier naming
        // two records; the sentence still names the configuration the token created.
        let mut another_schedule = create_body(&stored, &token, "cron(0 12 * * ? *)");
        let mut another_level = create_body(&stored, &token, schedule);
        another_level["Level"] = json!("DATABASE");
        another_level["DataSource"] = data_source(DATABASE, None);
        let mut another_worker_count = create_body(&stored, &token, schedule);
        another_worker_count["NumberOfWorkers"] = json!(9);
        let mut another_timeout = create_body(&stored, &token, schedule);
        another_timeout["Timeout"] = json!(45);
        let another_name = create_body(&format!("{stored}-second"), &token, schedule);

        let rows: Vec<(&str, &Value)> = vec![
            ("another schedule", &another_schedule),
            ("another level and data source", &another_level),
            ("another number of workers", &another_worker_count),
            ("another timeout", &another_timeout),
            ("another configuration name", &another_name),
        ];
        for (row, request) in rows {
            assert_refusal(
                &router,
                &format!("{token_case}, {row}"),
                "CreateDataQualityEvaluationConfig",
                request,
                TOKEN_MISMATCH,
                &expected_mismatch(&stored, &token),
            )
            .await;
        }

        // The replay that describes the SAME configuration is the retry the token is for: it
        // is answered, not refused, so the refusals above are about the description and not
        // about the token alone.
        another_schedule["ScheduleExpression"] = json!(schedule);
        let repeat = ok(
            &router,
            "CreateDataQualityEvaluationConfig",
            &another_schedule,
        )
        .await;
        assert_eq!(
            repeat.get("Name").and_then(Value::as_str),
            Some(stored.as_str()),
            "case {token_case:?}: a true retry must answer the stored configuration, got {repeat}"
        );
    }
}
