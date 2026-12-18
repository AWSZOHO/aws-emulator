// SPDX-License-Identifier: CC0-1.0

//! What the archival, inventory-error, source-server-action and name-unique entry points
//! answer on a store NOTHING has called, end to end over HTTP.
//!
//! THE RULE UNDER TEST: on the account this emulator serves — the account it stands in for,
//! which is onboarded from the moment its store exists — an operation that ADDRESSES a
//! resource by its typed id answers an id the account holds no such resource under with the
//! modelled `ResourceNotFoundException` (HTTP 404, the sentence naming the kind and the id,
//! `resourceId` the id the request asked for and `resourceType` that kind), and a create
//! whose name identifies the resource within the account answers a name the account already
//! holds with the modelled `ConflictException` (HTTP 409). Neither verdict waits for an
//! onboarding call: the account precondition is answered ahead of them only for an account
//! this service holds NO record of, which the second leg of every row below establishes.
//!
//! The rows differ along what the rule generalises over: the resource KIND addressed
//! (application, wave, export, import, source server), WHICH operation addresses it (two
//! archival writes, two inventory-error reads, an action write and an action read), the
//! alphabet of the id asked for (all digits, all letters, mixed case) across each kind's
//! modelled id pattern, and — for the conflict rows — the form of the taken name (plain,
//! digits only, and one differing from the stored name only in case, which an application
//! name identifies the same application by).
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives. The harness (`Mgn`, `error_code`)
//! is the one `application_lifecycle.rs` defines, and the source-server seeding is
//! `source_server_post_migration_actions.rs`'s; what the gate answers the whole gated
//! surface is `served_account_is_onboarded_from_the_start.rs`, and the conflict wording on
//! an onboarded store is `conflict_and_parameter_refusals.rs`.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};
use crate::source_server_post_migration_actions::seed_source_servers;

/// The modelled refusal for an id the account holds no resource under, and the status the
/// model states for it (`smithy_query(query="shape",shape="ResourceNotFoundException")`:
/// `errorKind` client, `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The modelled refusal for a request that conflicts with a resource the account holds, and
/// its status (`smithy_query(query="shape",shape="ConflictException")`: `errorKind` client,
/// `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The refusal an account this service holds no onboarding of is answered with, its status
/// and the one fixed sentence this service words it with
/// (`smithy_query(query="operation",operation="ArchiveApplication")`:
/// `UninitializedAccountException`, `httpError` 400).
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// How this service names each addressed kind in `resourceType` and in the sentence: the
/// API's own spelling of the kind, one word where the API uses one
/// (`smithy_query(query="shape",shape="ApplicationResource,WaveResource")` —
/// `com.amazonaws.mgn#ApplicationResource`, `com.amazonaws.mgn#WaveResource`) and spelled
/// out in words where it does (`smithy_query(query="doc",shape="DeleteSourceServer")`:
/// "Deletes a single source server by ID"; the import and export tasks of
/// `smithy_query(query="operation",operation="ListImports,ListExports")`).
const APPLICATION_KIND: &str = "Application";
const WAVE_KIND: &str = "Wave";
const EXPORT_KIND: &str = "Export";
const IMPORT_KIND: &str = "Import";
const SOURCE_SERVER_KIND: &str = "Source server";

/// The status `PutSourceServerAction` and the archival writes state for a success
/// (`smithy_query(query="operation",…)`: `http.code` 200), and the one `CreateApplication`
/// and `CreateConnector` state (`http.code` 201) — the answers the conflict rows below take
/// their precondition from.
const READ_STATUS: u16 = 200;
const CREATE_STATUS: u16 = 201;

/// One addressed-id refusal: the case, the operation, the request, the id it asks for and
/// the kind the refusal must name.
struct Addressed {
    case: &'static str,
    operation: &'static str,
    body: Value,
    requested_id: &'static str,
    kind: &'static str,
}

/// A `PutSourceServerAction` request for `source_server_id`, carrying the operation's
/// required members only (`smithy_query(query="operation",
/// operation="PutSourceServerAction")`: `sourceServerID`, `actionID`, `actionName`,
/// `documentIdentifier` and `order` are required; `OrderType` range 1001..10000), so what
/// decides the answer is the id and nothing else.
fn put_action(source_server_id: &str) -> Value {
    json!({
        "sourceServerID": source_server_id,
        "actionID": "a1",
        "actionName": "validate connectivity",
        "documentIdentifier": "AWSMigration-ValidateNetworkConnectivity",
        "order": 1001,
    })
}

/// The addressed-id rows: every kind the operations of this suite resolve an id against,
/// with the ids inside the modelled patterns `^app-[0-9a-zA-Z]{17}$`,
/// `^wave-[0-9a-zA-Z]{17}$`, `^export-[0-9a-zA-Z]{17}$`, `^import-[0-9a-zA-Z]{17}$` and
/// `^s-[0-9a-zA-Z]{17}$`, differing in their body alphabet.
fn addressed_rows() -> Vec<Addressed> {
    vec![
        Addressed {
            case: "ArchiveApplication, an all-digit applicationID",
            operation: "ArchiveApplication",
            body: json!({"applicationID": "app-00000000000000000"}),
            requested_id: "app-00000000000000000",
            kind: APPLICATION_KIND,
        },
        Addressed {
            case: "UnarchiveApplication, a mixed-case applicationID",
            operation: "UnarchiveApplication",
            body: json!({"applicationID": "app-A1b2C3d4E5f6G7h8I"}),
            requested_id: "app-A1b2C3d4E5f6G7h8I",
            kind: APPLICATION_KIND,
        },
        Addressed {
            case: "ArchiveWave, an all-letter waveID",
            operation: "ArchiveWave",
            body: json!({"waveID": "wave-zzzzzzzzzzzzzzzzz"}),
            requested_id: "wave-zzzzzzzzzzzzzzzzz",
            kind: WAVE_KIND,
        },
        Addressed {
            case: "ListExportErrors, an all-digit exportID",
            operation: "ListExportErrors",
            body: json!({"exportID": "export-00000000000000000"}),
            requested_id: "export-00000000000000000",
            kind: EXPORT_KIND,
        },
        Addressed {
            case: "ListImportErrors, a mixed-case importID",
            operation: "ListImportErrors",
            body: json!({"importID": "import-A1b2C3d4E5f6G7h8I"}),
            requested_id: "import-A1b2C3d4E5f6G7h8I",
            kind: IMPORT_KIND,
        },
        Addressed {
            case: "PutSourceServerAction, an all-digit sourceServerID",
            operation: "PutSourceServerAction",
            body: put_action("s-00000000000000000"),
            requested_id: "s-00000000000000000",
            kind: SOURCE_SERVER_KIND,
        },
        Addressed {
            case: "ListSourceServerActions, a mixed-case sourceServerID",
            operation: "ListSourceServerActions",
            body: json!({"sourceServerID": "s-A1b2C3d4E5f6G7h8I"}),
            requested_id: "s-A1b2C3d4E5f6G7h8I",
            kind: SOURCE_SERVER_KIND,
        },
    ]
}

/// The namespace this service's front end declares its shapes under, which the body's
/// `__type` discriminator carries ahead of the shape's name (see the crate's `service::wire`);
/// the `x-amzn-errortype` header carries the bare name.
const WIRE_NAMESPACE: &str = "com.amazon.mgn";

/// The error SHAPE a refusal names: the bare name in the `x-amzn-errortype` header a client
/// resolves the shape from, and the same name fully qualified in the body's `__type`.
fn assert_error_shape(
    case: &str,
    operation: &str,
    error_type: Option<&str>,
    body: &Value,
    expected: &str,
) {
    assert_eq!(
        error_type,
        Some(expected),
        "case {case:?} on {operation}: expected the x-amzn-errortype header to name \
         {expected:?}, got {error_type:?}"
    );
    let qualified = format!("{WIRE_NAMESPACE}#{expected}");
    assert_eq!(
        body["__type"].as_str(),
        Some(qualified.as_str()),
        "case {case:?} on {operation}: expected the discriminator {qualified:?}, got {:?}",
        body["__type"]
    );
}

/// RULE: an id the account holds no such resource under is the modelled not-found refusal —
/// naming the kind, quoting the id asked for and reporting both in `resourceId` and
/// `resourceType` — on a store nothing has called, for every kind these operations address.
#[tokio::test]
async fn an_unheld_id_is_the_modeled_not_found_without_any_onboarding_call() {
    for Addressed {
        case,
        operation,
        body,
        requested_id,
        kind,
    } in addressed_rows()
    {
        // A fresh emulator per row: the rule is about the FIRST call of a store nothing has
        // called, so no earlier row's onboarding can be what carries this one.
        let mgn = Mgn::new();
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (NOT_FOUND_STATUS, NOT_FOUND),
            "case {case:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND} on a store nothing has \
             called, got {status} with {answer:?}"
        );
        assert_error_shape(case, operation, error_type.as_deref(), &answer, NOT_FOUND);
        let expected_message = format!("{kind} with Id: '{requested_id}' was not found");
        assert_eq!(
            answer["message"].as_str(),
            Some(expected_message.as_str()),
            "case {case:?}: expected the sentence {expected_message:?}, got {:?}",
            answer["message"]
        );
        assert_eq!(
            (
                answer["resourceId"].as_str(),
                answer["resourceType"].as_str()
            ),
            (Some(requested_id), Some(kind)),
            "case {case:?}: the refusal must report the id asked for and the kind, got \
             {answer:?}"
        );
    }
}

/// RULE: the account precondition is what an account this service holds NO record of is
/// answered with, ahead of the id lookup — so the same requests answer the modelled account
/// exception and its fixed sentence once that record is taken back out, and the not-found
/// verdict above is not the gate being absent.
#[tokio::test]
async fn the_same_requests_are_the_account_refusal_once_no_record_is_held() {
    for Addressed {
        case,
        operation,
        body,
        ..
    } in addressed_rows()
    {
        let mgn = Mgn::new();
        mgn.withdraw_initialization();
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {case:?}: an account with no record must be refused about the account, got \
             {status} with {answer:?}"
        );
        assert_error_shape(case, operation, error_type.as_deref(), &answer, UNINITIALIZED);
        assert_eq!(
            answer["message"].as_str(),
            Some(UNINITIALIZED_MESSAGE),
            "case {case:?}: expected the fixed sentence {UNINITIALIZED_MESSAGE:?}, got {:?}",
            answer["message"]
        );
    }
}

/// RULE: an id the account DOES hold is served by the operation's own contract on the same
/// store nothing has called — so the refusals above follow the lookup rather than refusing
/// every id of their kind.
#[tokio::test]
async fn an_id_the_account_holds_is_served_without_any_onboarding_call() {
    let mgn = Mgn::new();

    // An application and a wave the account holds come from this service's own creates,
    // which are themselves gated calls answered on a store nothing has called.
    let (status, application) = mgn
        .call("CreateApplication", &json!({"name": "billing-app"}))
        .await;
    assert_eq!(
        status, CREATE_STATUS,
        "CreateApplication expected {CREATE_STATUS}, got {status} with {application:?}"
    );
    let application_id = application["applicationID"]
        .as_str()
        .unwrap_or_else(|| panic!("no applicationID in {application:?}"))
        .to_string();
    let (status, wave) = mgn
        .call("CreateWave", &json!({"name": "cutover-wave"}))
        .await;
    assert_eq!(
        status, CREATE_STATUS,
        "CreateWave expected {CREATE_STATUS}, got {status} with {wave:?}"
    );
    let wave_id = wave["waveID"]
        .as_str()
        .unwrap_or_else(|| panic!("no waveID in {wave:?}"))
        .to_string();
    // Nothing in this API registers a source server (in AWS the replication agent does), so
    // the one the action rows act on is seeded, as the sibling suites seed theirs.
    let source_server = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 1)
        .into_iter()
        .next()
        .expect("one source server was seeded");

    for (case, operation, body) in [
        (
            "ArchiveApplication on the application the account holds",
            "ArchiveApplication",
            json!({"applicationID": application_id.clone()}),
        ),
        (
            "UnarchiveApplication on the same application",
            "UnarchiveApplication",
            json!({"applicationID": application_id}),
        ),
        (
            "ArchiveWave on the wave the account holds",
            "ArchiveWave",
            json!({"waveID": wave_id}),
        ),
        (
            "PutSourceServerAction on the seeded source server",
            "PutSourceServerAction",
            put_action(&source_server),
        ),
        (
            "ListSourceServerActions on the same source server",
            "ListSourceServerActions",
            json!({"sourceServerID": source_server}),
        ),
    ] {
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            status, READ_STATUS,
            "case {case:?}: expected {READ_STATUS}, got {status} with {answer:?}"
        );
        assert_eq!(
            error_type, None,
            "case {case:?}: a served call carries no error-type header, got {error_type:?}"
        );
    }
}

/// One name-conflict refusal: the case, the name the account already holds, the name the
/// repeat asks for, and the sentence that repeat must be answered with.
struct Taken {
    case: &'static str,
    held_name: String,
    requested_name: String,
}

/// The taken-name rows for `CreateApplication`: a plain name, a name of digits only, and one
/// differing from the stored name only in case — within an account an application name
/// identifies the same application whatever its case. `ApplicationName`'s `@pattern` is
/// `^[^\s\x00]( *[^\s\x00])*$`, `@length` 1..256.
fn taken_application_names() -> Vec<Taken> {
    vec![
        Taken {
            case: "the identical name",
            held_name: "billing-app".to_string(),
            requested_name: "billing-app".to_string(),
        },
        Taken {
            case: "a name of digits only",
            held_name: "12345".to_string(),
            requested_name: "12345".to_string(),
        },
        Taken {
            case: "the same name in another case",
            held_name: "billing-app".to_string(),
            requested_name: "BILLING-APP".to_string(),
        },
    ]
}

/// RULE: a create under a name the account already holds is the modelled conflict — for an
/// application, the sentence quoting the name the request asked for with the application
/// already holding it in `resourceId` — on a store nothing has called.
#[tokio::test]
async fn a_taken_application_name_is_the_modeled_conflict_without_any_onboarding_call() {
    for Taken {
        case,
        held_name,
        requested_name,
    } in taken_application_names()
    {
        let mgn = Mgn::new();
        let (status, created) = mgn
            .call("CreateApplication", &json!({"name": held_name}))
            .await;
        assert_eq!(
            status, CREATE_STATUS,
            "case {case:?}: the first create expected {CREATE_STATUS}, got {status} with \
             {created:?}"
        );
        let held_id = created["applicationID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no applicationID in {created:?}"))
            .to_string();

        let (status, error_type, refused) = mgn
            .call_reporting_error_type("CreateApplication", &json!({"name": requested_name}))
            .await;
        assert_eq!(
            (status, error_code(&refused)),
            (CONFLICT_STATUS, CONFLICT),
            "case {case:?}: expected {CONFLICT_STATUS} {CONFLICT}, got {status} with {refused:?}"
        );
        assert_error_shape(
            case,
            "CreateApplication",
            error_type.as_deref(),
            &refused,
            CONFLICT,
        );
        let expected_message = format!("Application with name {requested_name} already exists");
        assert_eq!(
            refused["message"].as_str(),
            Some(expected_message.as_str()),
            "case {case:?}: expected the sentence {expected_message:?}, got {:?}",
            refused["message"]
        );
        assert_eq!(
            refused["resourceId"].as_str(),
            Some(held_id.as_str()),
            "case {case:?}: the refusal must report the application already holding the name, \
             got {refused:?}"
        );

        // The refusal wrote nothing: the account still holds the one application.
        let (status, listed) = mgn.call("ListApplications", &json!({})).await;
        assert_eq!(
            (status, listed["items"].as_array().map(Vec::len)),
            (READ_STATUS, Some(1)),
            "case {case:?}: a refused create stores nothing, got {status} with {listed:?}"
        );
    }
}

/// RULE: the same holds for a connector name, which identifies the connector within its
/// account exactly — and that refusal states the condition in its own fixed sentence and
/// carries the `code` a client tells it from this service's other 409s by.
#[tokio::test]
async fn a_taken_connector_name_is_the_modeled_conflict_without_any_onboarding_call() {
    /// The sentence and the code this service words a duplicate connector name with: wholly
    /// fixed text, carrying no part of the request.
    const NAME_TAKEN_MESSAGE: &str = "Connector with the same name already exists.";
    const NAME_TAKEN_CODE: &str = "ConnectorNameAlreadyExists";

    // Two well-formed `ssmInstanceID`s (`@length` 19..20, `@pattern`
    // `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`), so the repeat names a free instance
    // and what it is refused about is the name.
    for (case, name, held_instance, requested_instance) in [
        (
            "a plain connector name",
            "migration-connector",
            "i-0123456789abcdefg",
            "mi-0123456789abcdefg",
        ),
        (
            "a connector name of digits only",
            "12345",
            "mi-00000000000000000",
            "i-00000000000000000",
        ),
    ] {
        let mgn = Mgn::new();
        let (status, created) = mgn
            .call(
                "CreateConnector",
                &json!({"name": name, "ssmInstanceID": held_instance}),
            )
            .await;
        assert_eq!(
            status, CREATE_STATUS,
            "case {case:?}: the first create expected {CREATE_STATUS}, got {status} with \
             {created:?}"
        );

        let (status, error_type, refused) = mgn
            .call_reporting_error_type(
                "CreateConnector",
                &json!({"name": name, "ssmInstanceID": requested_instance}),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused)),
            (CONFLICT_STATUS, CONFLICT),
            "case {case:?}: expected {CONFLICT_STATUS} {CONFLICT}, got {status} with {refused:?}"
        );
        assert_error_shape(
            case,
            "CreateConnector",
            error_type.as_deref(),
            &refused,
            CONFLICT,
        );
        assert_eq!(
            (refused["message"].as_str(), refused["code"].as_str()),
            (Some(NAME_TAKEN_MESSAGE), Some(NAME_TAKEN_CODE)),
            "case {case:?}: expected the fixed sentence and the condition's own code, got \
             {refused:?}"
        );

        // The refusal wrote nothing: the account still holds the one connector.
        let (status, listed) = mgn.call("ListConnectors", &json!({})).await;
        assert_eq!(
            (status, listed["items"].as_array().map(Vec::len)),
            (READ_STATUS, Some(1)),
            "case {case:?}: a refused create stores nothing, got {status} with {listed:?}"
        );
    }
}

/// RULE: both creates answer the account precondition for an account this service holds no
/// record of, so the conflicts above are reached because the served account is onboarded —
/// not because the gate is gone.
#[tokio::test]
async fn the_creates_are_the_account_refusal_once_no_record_is_held() {
    for (case, operation, body) in [
        (
            "CreateApplication",
            "CreateApplication",
            json!({"name": "billing-app"}),
        ),
        (
            "CreateConnector",
            "CreateConnector",
            json!({"name": "migration-connector", "ssmInstanceID": "i-0123456789abcdefg"}),
        ),
    ] {
        let mgn = Mgn::new();
        mgn.withdraw_initialization();
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {case:?}: an account with no record must be refused about the account, got \
             {status} with {answer:?}"
        );
        assert_error_shape(case, operation, error_type.as_deref(), &answer, UNINITIALIZED);
        assert_eq!(
            answer["message"].as_str(),
            Some(UNINITIALIZED_MESSAGE),
            "case {case:?}: expected the fixed sentence {UNINITIALIZED_MESSAGE:?}, got {:?}",
            answer["message"]
        );
    }
}
