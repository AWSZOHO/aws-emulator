// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `StartTestExecution` and the read that serves what it recorded,
//! `DescribeTestExecution`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the modelled constraints and the error envelopes are
//! exercised exactly as a client sees them. The Amazon Lex V2 RUNTIME is mounted beside this
//! service on the one engine, because a test set execution takes its turns against the bot
//! through that service — the same way the import suites mount the object store this service
//! reads an uploaded file through.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * a start names three resources — the test set in its path, and the bot alias and the
//!   locale its target carries — and a request naming any one this control plane does not hold
//!   is refused with the one sentence this service states for a resource that does not exist,
//!   recording no execution;
//! * a target addresses one locale of the version the alias it names points at, so a start is
//!   served only when THAT version holds the locale — a locale another version of the same bot
//!   holds does not resolve;
//! * a start of a test set that cannot be used yet is refused as a resource in a conflicting
//!   state;
//! * a value outside the modelled enums, and a target naming no bot at all, are refused as
//!   invalid while every value inside them is served;
//! * a served start mints a `testExecutionId` matching the modelled `Id` shape and records the
//!   execution, so the reads of this service report back what was recorded;
//! * the execution is RUN: every turn of the test set is taken against the target bot, the
//!   execution reaches `Completed`, and what each turn came to is the comparison of what the
//!   bot answered with what the test set expected of it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::ops::types::TestSetStorageLocation;
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_locale::{locale_body, locale_uri, locales_uri};
use crate::bot_lifecycle::{call, create_bot, create_body, error_code, member, text};
use crate::intents_and_builds::{build_uri, create_intent, intent_body};

/// The locale every bot and target of this suite names, which [`state::SUPPORTED_LOCALES`]
/// carries.
pub(crate) const LOCALE_ID: &str = "en_US";

/// The working copy a locale is authored and built in (`CreateBotLocale`'s `botVersion` label
/// is `@pattern(^DRAFT$)`), which the alias Amazon Lex keeps for testing a bot points at.
const DRAFT: &str = "DRAFT";

/// An IAM role ARN satisfying the modelled `RoleArn` shape, for the seeded test sets.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/lex-test-workbench";

/// How long a wait for something a clock owes keeps looking, and how often it looks again.
/// Generous: every transition waited for here is due in well under a second, and each loop
/// ends as soon as the condition holds.
const BUDGET: Duration = Duration::from_secs(120);
/// See [`BUDGET`].
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// An id in the shape the modelled `Id` fixes (len 10..10, pattern `^[0-9a-zA-Z]+$`) that
/// nothing of this store ever minted: minting draws from the UPPERCASE alphanumerics, so a
/// lowercase id is well formed and names no record.
const UNKNOWN_ID: &str = "nosuchid00";

/// One emulator holding this service and the Amazon Lex V2 runtime on the single shared
/// engine, with the engine handed back for a test that seeds a test set or reads what a run
/// recorded.
pub(crate) fn emulator_with_runtime() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_lexruntimev2_awsdeepsenseruntimeserviceapi2_0::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// `StartTestExecution`'s URI: `POST /testsets/{testSetId}/testexecutions`
/// (`smithy_query(query="operation",operation="StartTestExecution")`).
pub(crate) fn start_uri(test_set_id: &str) -> String {
    format!("/testsets/{test_set_id}/testexecutions")
}

/// `DescribeTestExecution`'s URI: `GET /testexecutions/{testExecutionId}`.
fn execution_uri(test_execution_id: &str) -> String {
    format!("/testexecutions/{test_execution_id}")
}

/// A `StartTestExecution` body naming the bot alias target `(bot_id, alias_id, locale_id)`.
fn start_body(bot_id: &str, alias_id: &str, locale_id: &str, api_mode: &str) -> Value {
    json!({
        "apiMode": api_mode,
        "target": {
            "botAliasTarget": {
                "botId": bot_id,
                "botAliasId": alias_id,
                "localeId": locale_id,
            },
        },
    })
}

/// Seed one test set holding the turns of `csv`, as a completed import leaves one behind, and
/// answer the `testSetId` it was minted under.
///
/// The turns are read with this service's OWN reader ([`state::read_test_set_records`]), the
/// one a test-set import reads a staged file with, so what the set holds is what that file
/// defines rather than records written by hand.
pub(crate) fn seed_test_set(
    engine: &engine::InMemoryEngine,
    name: &str,
    status: &str,
    csv: &str,
) -> String {
    seed_test_set_of_modality(
        engine,
        name,
        status,
        csv,
        state::TEST_SET_MODALITY_TEXT,
    )
}

/// The same, for a set imported under a stated `modality` — what the import's own
/// specification carries, and what bounds the runs the set can be taken for.
fn seed_test_set_of_modality(
    engine: &engine::InMemoryEngine,
    name: &str,
    status: &str,
    csv: &str,
    modality: &str,
) -> String {
    let records = state::read_test_set_records(csv.as_bytes())
        .unwrap_or_else(|refused| panic!("the seeded CSV must be readable, got {refused:?}"));
    let store = state::service_state(engine).expect("the Lex Models V2 store is there");
    let mut store = store.lock();
    let test_set_id = store.mint_test_set_id();
    let now = std::time::SystemTime::now();
    store.test_sets.insert(
        test_set_id.clone(),
        state::TestSet {
            test_set_id: test_set_id.clone(),
            test_set_name: name.to_string(),
            description: None,
            modality: modality.to_string(),
            status: status.to_string(),
            role_arn: ROLE_ARN.to_string(),
            storage_location: TestSetStorageLocation {
                s3_bucket_name: "lex-test-sets".to_string(),
                s3_path: format!("stored/{name}"),
                kms_key_arn: None,
            },
            records,
            tags: None,
            creation_date_time: now,
            last_updated_date_time: now,
            pending_status: None,
        },
    );
    test_set_id
}

/// Create a bot whose `DRAFT` locale holds `intents` and has been BUILT, and answer its minted
/// `botId` — the target a turn can actually be taken against.
pub(crate) async fn built_bot(router: &MultiServiceRouter, bot_name: &str, intents: &[(&str, &str)]) -> String {
    let bot_id = create_bot(router, &create_body(bot_name, 300, json!({}))).await;
    let (status, created) = call(
        router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(LOCALE_ID, 0.4, json!({}))),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup CreateBotLocale: expected 202, got {status} {created:?}"
    );
    for (intent_name, utterance) in intents {
        create_intent(
            router,
            &bot_id,
            LOCALE_ID,
            &intent_body(
                intent_name,
                json!({ "sampleUtterances": [{ "utterance": utterance }] }),
            ),
        )
        .await;
    }
    let (status, built) = call(
        router,
        "POST",
        &build_uri(&bot_id, DRAFT, LOCALE_ID),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup BuildBotLocale: expected 202, got {status} {built:?}"
    );

    // The build's outcome is owed by this service's clock, so this LOOKS until the locale
    // reports a terminal status rather than sleeping a span on its behalf.
    let deadline = Instant::now() + BUDGET;
    let described = loop {
        let (_, described) = call(router, "GET", &locale_uri(&bot_id, DRAFT, LOCALE_ID), None).await;
        let status = text(&described, "botLocaleStatus");
        if status == state::BOT_LOCALE_STATUS_BUILT || Instant::now() >= deadline {
            break described;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    assert_eq!(
        text(&described, "botLocaleStatus"),
        state::BOT_LOCALE_STATUS_BUILT,
        "setup: the locale must reach Built before a turn can be taken, last saw {described:?}"
    );
    bot_id
}

/// Read the execution back until it reports a status nothing further is owed from, and answer
/// what that read reported.
pub(crate) async fn settled_execution(
    router: &MultiServiceRouter,
    case: &str,
    test_execution_id: &str,
) -> Value {
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, described) = call(router, "GET", &execution_uri(test_execution_id), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeTestExecution to answer 200, got {status} \
             {described:?}"
        );
        let reported = text(&described, "testExecutionStatus");
        if reported == state::TEST_EXECUTION_STATUS_COMPLETED
            || reported == state::TEST_EXECUTION_STATUS_FAILED
        {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the execution to reach a terminal status, last saw \
             {described:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// How many executions this store holds, which is what a refused start must not have grown.
fn held_executions(engine: &engine::InMemoryEngine) -> usize {
    let store = state::service_state(engine).expect("the Lex Models V2 store is there");
    let store = store.lock();
    store.test_executions.len()
}

/// What one turn of the run came to, as this suite asserts it.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// An agent turn: the prompt the set expected the bot to give. What the bot ACTUALLY said
    /// is the bot's own wording, which this table does not pin.
    Agent { expected: String },
    /// A user turn: the intent the bot resolved to, and the three match results.
    User {
        actual_intent: Option<String>,
        intent_match: Option<String>,
        slot_match: Option<String>,
        end_to_end: Option<String>,
    },
}

/// What the stored execution holds for each turn, in the order the test set lays them out.
///
/// Read from the store rather than through the operation that SERVES these items, so these
/// assertions are about what the RUN wrote; what `ListTestExecutionResultItems` makes of the
/// same records is asserted in `tests/all/test_execution_results.rs`.
fn turn_outcomes(engine: &engine::InMemoryEngine, test_execution_id: &str) -> Vec<(i64, Outcome)> {
    let store = state::service_state(engine).expect("the Lex Models V2 store is there");
    let store = store.lock();
    let execution = store
        .test_executions
        .get(test_execution_id)
        .unwrap_or_else(|| panic!("the execution {test_execution_id} must be stored"));
    execution
        .results
        .iter()
        .map(|item| {
            let outcome = match (&item.turn_result.agent, &item.turn_result.user) {
                (Some(agent), _) => Outcome::Agent {
                    expected: agent.expected_agent_prompt.clone(),
                },
                (None, Some(user)) => Outcome::User {
                    actual_intent: user
                        .actual_output
                        .as_ref()
                        .map(|output| output.intent.name.clone()),
                    intent_match: user.intent_match_result.clone(),
                    slot_match: user.slot_match_result.clone(),
                    end_to_end: user.end_to_end_result.clone(),
                },
                (None, None) => Outcome::User {
                    actual_intent: None,
                    intent_match: None,
                    slot_match: None,
                    end_to_end: None,
                },
            };
            (item.record_number, outcome)
        })
        .collect()
}

/// A start naming a resource this control plane does not hold is refused, and records nothing.
///
/// RULE: a test set execution is started against resources the service already holds. The test
/// set its PATH names is the resource the request is addressed to, so one the store does not
/// hold is answered with the modelled `ResourceNotFoundException` (HTTP 404) and the one
/// sentence this service states for a resource that does not exist; the target in its BODY is
/// an input parameter, so a target that resolves to no bot alias of this store is answered with
/// the modelled `ValidationException` (HTTP 400) naming each identifier the request sent for
/// it. Neither records an execution.
#[tokio::test]
async fn a_start_naming_a_resource_the_store_does_not_hold_is_refused() {
    let (router, engine) = emulator_with_runtime();
    let bot_id = create_bot(&router, &create_body("StartRefusalBot", 300, json!({}))).await;
    // The bot's locale exists on its DRAFT version, which its test alias points at; nothing is
    // built, because a start resolves the resources it names before anything is run.
    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(LOCALE_ID, 0.4, json!({}))),
    )
    .await;
    assert_eq!(status, 202, "setup CreateBotLocale: got {status} {created:?}");
    let test_set_id = seed_test_set(
        &engine,
        "RefusalSet",
        state::TEST_SET_STATUS_READY,
        "Conversation Id,Source,Input,Expected Output Intent\n\
         c-1,User,hello there,Greeting\n",
    );
    let alias_id = state::TEST_BOT_ALIAS_ID;

    // Rows differ in WHICH of the three resources the request names is missing, in whether more
    // than one of them is, and in which half of the request named it.
    let fixed = state::RESOURCE_NOT_FOUND_MESSAGE.to_string();
    let target_missing = |bot: &str, alias: &str, locale: &str| {
        state::bot_alias_locale_not_found(bot, alias, locale)
    };
    let rows: Vec<(&str, String, Value, u16, &str, String)> = vec![
        (
            "a test set this store never minted",
            UNKNOWN_ID.to_string(),
            start_body(&bot_id, alias_id, LOCALE_ID, "NonStreaming"),
            404,
            "ResourceNotFoundException",
            fixed.clone(),
        ),
        (
            "an unknown test set with a target bot that does not exist either",
            UNKNOWN_ID.to_string(),
            start_body(UNKNOWN_ID, UNKNOWN_ID, LOCALE_ID, "Streaming"),
            404,
            "ResourceNotFoundException",
            fixed.clone(),
        ),
        (
            "a target bot this store never minted",
            test_set_id.clone(),
            start_body(UNKNOWN_ID, alias_id, LOCALE_ID, "NonStreaming"),
            400,
            "ValidationException",
            target_missing(UNKNOWN_ID, alias_id, LOCALE_ID),
        ),
        (
            "a target alias the bot does not have",
            test_set_id.clone(),
            start_body(&bot_id, UNKNOWN_ID, LOCALE_ID, "NonStreaming"),
            400,
            "ValidationException",
            target_missing(&bot_id, UNKNOWN_ID, LOCALE_ID),
        ),
        (
            "a target locale the bot version does not have",
            test_set_id.clone(),
            start_body(&bot_id, alias_id, "de_DE", "NonStreaming"),
            400,
            "ValidationException",
            target_missing(&bot_id, alias_id, "de_DE"),
        ),
    ];

    for (case, test_set, body, expected_status, expected_code, message) in rows {
        let before = held_executions(&engine);
        let (status, refused) = call(&router, "POST", &start_uri(&test_set), Some(body)).await;
        assert_eq!(
            (
                status,
                error_code(&refused),
                text(&refused, "message"),
                member(&refused, "testExecutionId"),
            ),
            (expected_status, expected_code, message, Value::Null),
            "case {case:?}: the start must be refused naming what it could not resolve, got \
             {status} {refused:?}"
        );
        assert_eq!(
            held_executions(&engine),
            before,
            "case {case:?}: a refused start must record no execution"
        );
    }

    // A read of an execution this store never minted is refused the same way, which is what
    // makes the rows above about the resources a start names rather than about every 404.
    let (status, refused) = call(&router, "GET", &execution_uri(UNKNOWN_ID), None).await;
    assert_eq!(
        (status, error_code(&refused), text(&refused, "message")),
        (
            404,
            "ResourceNotFoundException",
            state::RESOURCE_NOT_FOUND_MESSAGE.to_string()
        ),
        "a read of an unknown execution must be refused with the same sentence, got {status} \
         {refused:?}"
    );
}

/// A start of a test set that cannot be used yet is refused, and one of a usable set is served.
///
/// RULE: a test set execution runs a test set that is ready to be used, so a set in any other
/// status is a resource in a conflicting state and the start is answered with the modelled
/// `ConflictException` (HTTP 409).
#[tokio::test]
async fn a_start_of_a_test_set_that_is_not_ready_is_refused() {
    let (router, engine) = emulator_with_runtime();
    let bot_id = create_bot(&router, &create_body("ConflictBot", 300, json!({}))).await;
    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(LOCALE_ID, 0.4, json!({}))),
    )
    .await;
    assert_eq!(status, 202, "setup CreateBotLocale: got {status} {created:?}");
    let csv = "Conversation Id,Source,Input,Expected Output Intent\n\
               c-1,User,hello there,Greeting\n";

    // Catalog source: every member of the modelled `TestSetStatus` enum
    // (`smithy_query(query="shape",shape="TestSetStatus")`) — Importing | PendingAnnotation |
    // Deleting | ValidationError | Ready — of which exactly one is a set that can be used.
    let statuses = [
        "Importing",
        "PendingAnnotation",
        "Deleting",
        "ValidationError",
    ];
    for status_name in statuses {
        let test_set_id = seed_test_set(&engine, &format!("Set{status_name}"), status_name, csv);
        let before = held_executions(&engine);
        let (status, refused) = call(
            &router,
            "POST",
            &start_uri(&test_set_id),
            Some(start_body(&bot_id, state::TEST_BOT_ALIAS_ID, LOCALE_ID, "NonStreaming")),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (
                409,
                "ConflictException",
                format!(
                    "Test set {test_set_id} is {status_name}; a test set execution runs a test \
                     set that is {}",
                    state::TEST_SET_STATUS_READY
                ),
            ),
            "case {status_name:?}: the start must be refused as a conflicting state, got \
             {status} {refused:?}"
        );
        assert_eq!(
            held_executions(&engine),
            before,
            "case {status_name:?}: a refused start must record no execution"
        );
    }

    // The one status a set can be run in IS served, which is what makes the rows above about
    // the status rather than about the set.
    let ready = seed_test_set(&engine, "ReadySet", state::TEST_SET_STATUS_READY, csv);
    let (status, started) = call(
        &router,
        "POST",
        &start_uri(&ready),
        Some(start_body(&bot_id, state::TEST_BOT_ALIAS_ID, LOCALE_ID, "NonStreaming")),
    )
    .await;
    assert_eq!(
        status, 202,
        "a start of a ready test set must be served, got {status} {started:?}"
    );
}

/// A start carrying a value the model does not declare, or a target naming no bot, is refused
/// as invalid; every value the model does declare is served.
///
/// RULE: `apiMode` and `testExecutionModality` name members of their own modelled enums, and a
/// target has to name the bot alias the set is run against, so a request outside any of those
/// is answered with the modelled `ValidationException` (HTTP 400) rather than recorded.
#[tokio::test]
async fn a_start_outside_what_the_model_declares_is_refused() {
    let (router, engine) = emulator_with_runtime();
    let bot_id = create_bot(&router, &create_body("EnumBot", 300, json!({}))).await;
    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(LOCALE_ID, 0.4, json!({}))),
    )
    .await;
    assert_eq!(status, 202, "setup CreateBotLocale: got {status} {created:?}");
    let test_set_id = seed_test_set(
        &engine,
        "EnumSet",
        state::TEST_SET_STATUS_READY,
        "Conversation Id,Source,Input,Expected Output Intent\n\
         c-1,User,hello there,Greeting\n",
    );
    let target = json!({
        "botAliasTarget": {
            "botId": bot_id,
            "botAliasId": state::TEST_BOT_ALIAS_ID,
            "localeId": LOCALE_ID,
        },
    });

    // Rows differ in which member is outside what the model declares: an API mode and a
    // modality the enums do not carry (including one that differs only in case, which is not
    // the member), and a target naming no bot at all.
    let rows: Vec<(&str, Value)> = vec![
        (
            "an apiMode the enum does not carry",
            json!({ "apiMode": "Batch", "target": target }),
        ),
        (
            "an apiMode differing only in case",
            json!({ "apiMode": "nonstreaming", "target": target }),
        ),
        (
            "a testExecutionModality the enum does not carry",
            json!({ "apiMode": "NonStreaming", "testExecutionModality": "Video", "target": target }),
        ),
        (
            "a target naming no bot",
            json!({ "apiMode": "NonStreaming", "target": {} }),
        ),
    ];
    for (case, body) in rows {
        let before = held_executions(&engine);
        let (status, refused) = call(&router, "POST", &start_uri(&test_set_id), Some(body)).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "ValidationException"),
            "case {case:?}: the start must be refused as invalid, got {status} {refused:?}"
        );
        assert!(
            !text(&refused, "message").is_empty(),
            "case {case:?}: the refusal must say what was wrong, got {refused:?}"
        );
        assert_eq!(
            held_executions(&engine),
            before,
            "case {case:?}: a refused start must record no execution"
        );
    }

    // Catalog source: every member of each modelled enum
    // (`smithy_query(query="shape",shape="TestExecutionApiMode")`: Streaming | NonStreaming;
    // `TestExecutionModality`: Text | Audio), plus the request that asks for no modality at
    // all — each one is served, which is what makes the rows above about the value. Each run
    // is taken against a set that HOLDS what it asks for, because the modality a set holds is
    // its own rule (`a_start_in_a_modality_the_test_set_does_not_hold_is_refused`).
    let audio_set_id = seed_test_set_of_modality(
        &engine,
        "EnumSetAudio",
        state::TEST_SET_STATUS_READY,
        "Conversation Id,Source,Input,Expected Output Intent\n\
         c-1,User,hello there,Greeting\n",
        state::TEST_SET_MODALITY_AUDIO,
    );
    for api_mode in ["Streaming", "NonStreaming"] {
        for modality in [None, Some("Text"), Some("Audio")] {
            let case = format!("{api_mode} with modality {modality:?}");
            let mut body = json!({ "apiMode": api_mode, "target": target });
            if let Some(modality) = modality {
                body["testExecutionModality"] = json!(modality);
            }
            let run_against = if modality == Some(state::TEST_SET_MODALITY_AUDIO) {
                &audio_set_id
            } else {
                &test_set_id
            };
            let (status, started) = call(&router, "POST", &start_uri(run_against), Some(body)).await;
            assert_eq!(
                (
                    status,
                    text(&started, "apiMode"),
                    member(&started, "testExecutionModality"),
                ),
                (
                    202,
                    api_mode.to_string(),
                    modality.map_or(Value::Null, |modality| json!(modality)),
                ),
                "case {case:?}: must be served reporting what was asked for, got {status} \
                 {started:?}"
            );
            assert_eq!(
                text(&started, "testExecutionId").len(),
                10,
                "case {case:?}: the minted testExecutionId must match the modelled Id shape, \
                 got {started:?}"
            );
        }
    }
}

/// Each class of refusal a start is given states the sentence Amazon Lex V2 words for that
/// class, naming what the caller has to correct.
///
/// RULE: a start that cannot be run is refused with the modelled `ValidationException` (HTTP
/// 400) whose message names the input it could not use: a `target` carrying no
/// `botAliasTarget` names the member it was given none of and the operation that needed it,
/// and a target whose bot, alias and locale address no record of this control plane reports
/// all three identifiers the REQUEST sent, whichever of them failed to resolve. Neither
/// records an execution.
#[tokio::test]
async fn a_refused_start_states_the_sentence_its_refusal_class_has() {
    let (router, engine) = emulator_with_runtime();
    let bot_id = create_bot(&router, &create_body("WordingBot", 300, json!({}))).await;
    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(LOCALE_ID, 0.4, json!({}))),
    )
    .await;
    assert_eq!(status, 202, "setup CreateBotLocale: got {status} {created:?}");
    let test_set_id = seed_test_set(
        &engine,
        "WordingSet",
        state::TEST_SET_STATUS_READY,
        "Conversation Id,Source,Input,Expected Output Intent\n\
         c-1,User,hello there,Greeting\n",
    );
    let alias_id = state::TEST_BOT_ALIAS_ID;
    // An alias id well formed under the modelled `BotAliasId` pattern
    // (`^(\bTSTALIASID\b|[0-9a-zA-Z]+)$`) that this bot never issued: minting draws from the
    // uppercase alphanumerics, so a lower-case id of the right length names no alias.
    let unissued_alias_id = "neveralias";

    // The rows differ in WHICH part of the request the refusal is about and, for the target,
    // in which of its three identifiers resolves to nothing — and the locale rows differ in
    // the locale, so the sentence is a template over the request rather than one case's text.
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a target carrying no botAliasTarget",
            json!({ "apiMode": "NonStreaming", "target": {} }),
            "BotAliasTarget was not provided in input for StartTestExecution".to_string(),
        ),
        (
            "a target carrying no botAliasTarget on a streaming run",
            json!({ "apiMode": "Streaming", "target": {} }),
            "BotAliasTarget was not provided in input for StartTestExecution".to_string(),
        ),
        (
            "a target naming a bot this store never minted",
            start_body(UNKNOWN_ID, alias_id, LOCALE_ID, "NonStreaming"),
            format!(
                "Bot with botId={UNKNOWN_ID}, botAliasId={alias_id}, and locale={LOCALE_ID} \
                 was not found"
            ),
        ),
        (
            "a target naming an alias id the bot never issued",
            start_body(&bot_id, unissued_alias_id, LOCALE_ID, "NonStreaming"),
            format!(
                "Bot with botId={bot_id}, botAliasId={unissued_alias_id}, and \
                 locale={LOCALE_ID} was not found"
            ),
        ),
        (
            "a target naming a locale the bot does not have",
            start_body(&bot_id, alias_id, "en_GB", "NonStreaming"),
            format!(
                "Bot with botId={bot_id}, botAliasId={alias_id}, and locale=en_GB was not \
                 found"
            ),
        ),
        (
            "a target naming another locale the bot does not have",
            start_body(&bot_id, alias_id, "ja_JP", "Streaming"),
            format!(
                "Bot with botId={bot_id}, botAliasId={alias_id}, and locale=ja_JP was not \
                 found"
            ),
        ),
    ];

    for (case, body, message) in rows {
        let before = held_executions(&engine);
        let (status, refused) = call(&router, "POST", &start_uri(&test_set_id), Some(body)).await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (400, "ValidationException", message.clone()),
            "case {case:?}: expected the sentence this refusal class states, got {status} \
             {refused:?}"
        );
        assert_eq!(
            held_executions(&engine),
            before,
            "case {case:?}: a refused start must record no execution"
        );
    }
}

/// One row of the table [`a_target_resolves_against_the_version_its_alias_points_at`] drives:
/// the alias the target names and the locale it asks for, with `refused` saying whether the
/// version that alias points at holds that locale.
struct TargetCase<'a> {
    case: &'a str,
    bot_alias_id: &'a str,
    locale_id: &'a str,
    refused: bool,
}

/// A target's locale resolves against the version the ALIAS it names points at, not against the
/// bot as a whole.
///
/// RULE: a test set execution's target addresses ONE locale of the version ONE alias of ONE bot
/// points at, so a start is served only when THAT version holds the locale — a locale defined on
/// another version of the same bot does not resolve — and a target that resolves to nothing is
/// refused with the modelled `ValidationException` (HTTP 400) stating the three identifiers the
/// REQUEST sent, recording no execution.
#[tokio::test]
async fn a_target_resolves_against_the_version_its_alias_points_at() {
    let (router, engine) = emulator_with_runtime();
    // The bot's working copy holds `LOCALE_ID`, and the numbered version is cut from that one
    // locale alone — the only locale the version will ever hold, since a version is immutable.
    let bot_id = built_bot(&router, "TargetVersionBot", &[("Greeting", "hello there")]).await;
    let (status, version) = call(
        &router,
        "PUT",
        &format!("/bots/{bot_id}/botversions"),
        Some(json!({
            "botVersionLocaleSpecification": {
                LOCALE_ID: { "sourceBotVersion": DRAFT },
            },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup CreateBotVersion: expected 202, got {status} {version:?}"
    );
    let bot_version = text(&version, "botVersion");

    // Two further locales, added to the WORKING COPY after that version was cut: locales the
    // BOT has and the numbered version does not. Both are members of the locales this service
    // supports (`state::SUPPORTED_LOCALES`), and neither is the locale the recorded case named.
    let working_copy_only = ["es_US", "fr_FR"];
    for locale_id in working_copy_only {
        let (status, created) = call(
            &router,
            "PUT",
            &locales_uri(&bot_id, DRAFT),
            Some(locale_body(locale_id, 0.4, json!({}))),
        )
        .await;
        assert_eq!(
            status, 202,
            "setup CreateBotLocale {locale_id}: expected 202, got {status} {created:?}"
        );
    }

    // An alias of the same bot pointing at the NUMBERED version, beside the test alias every
    // bot holds, which points at the working copy.
    let (status, alias) = call(
        &router,
        "PUT",
        &format!("/bots/{bot_id}/botaliases"),
        Some(json!({ "botAliasName": "Published", "botVersion": bot_version })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup CreateBotAlias: expected 202, got {status} {alias:?}"
    );
    let published_alias_id = text(&alias, "botAliasId");

    let test_set_id = seed_test_set(
        &engine,
        "TargetVersionSet",
        state::TEST_SET_STATUS_READY,
        "Conversation Id,Source,Input,Expected Output Intent\n\
         c-1,User,hello there,Greeting\n",
    );

    // The rows cross the two aliases of this one bot with the locales each version holds: the
    // SAME locale resolves under the alias of the working copy and resolves to nothing under the
    // alias of the version cut before it existed.
    let rows: Vec<TargetCase<'_>> = vec![
        TargetCase {
            case: "a locale only the working copy holds, under the alias of a numbered version",
            bot_alias_id: &published_alias_id,
            locale_id: working_copy_only[0],
            refused: true,
        },
        TargetCase {
            case: "another locale only the working copy holds, under that same alias",
            bot_alias_id: &published_alias_id,
            locale_id: working_copy_only[1],
            refused: true,
        },
        TargetCase {
            case: "the locale the numbered version was cut from",
            bot_alias_id: &published_alias_id,
            locale_id: LOCALE_ID,
            refused: false,
        },
        TargetCase {
            case: "a locale only the working copy holds, under the alias of the working copy",
            bot_alias_id: state::TEST_BOT_ALIAS_ID,
            locale_id: working_copy_only[0],
            refused: false,
        },
        TargetCase {
            case: "the locale both versions hold, under the alias of the working copy",
            bot_alias_id: state::TEST_BOT_ALIAS_ID,
            locale_id: LOCALE_ID,
            refused: false,
        },
    ];

    for TargetCase {
        case,
        bot_alias_id,
        locale_id,
        refused,
    } in rows
    {
        let before = held_executions(&engine);
        let body = start_body(&bot_id, bot_alias_id, locale_id, "NonStreaming");
        let (status, answered) = call(&router, "POST", &start_uri(&test_set_id), Some(body)).await;
        if refused {
            assert_eq!(
                (status, error_code(&answered), text(&answered, "message")),
                (
                    400,
                    "ValidationException",
                    format!(
                        "Bot with botId={bot_id}, botAliasId={bot_alias_id}, and \
                         locale={locale_id} was not found"
                    )
                ),
                "case {case:?}: expected the target refusal naming what the request sent, got \
                 {status} {answered:?}"
            );
            assert_eq!(
                held_executions(&engine),
                before,
                "case {case:?}: a refused start must record no execution"
            );
        } else {
            assert_eq!(
                status, 202,
                "case {case:?}: a target the alias's own version holds must be served, got \
                 {status} {answered:?}"
            );
            let target = member(&answered, "target");
            let served = member(&target, "botAliasTarget");
            assert_eq!(
                (
                    text(&served, "botId"),
                    text(&served, "botAliasId"),
                    text(&served, "localeId")
                ),
                (
                    bot_id.clone(),
                    bot_alias_id.to_string(),
                    locale_id.to_string()
                ),
                "case {case:?}: the served start must report the target it was given, got \
                 {answered:?}"
            );
            assert_eq!(
                held_executions(&engine),
                before + 1,
                "case {case:?}: a served start must record one execution"
            );
        }
    }
}

/// One row of the table [`a_start_in_a_modality_the_test_set_does_not_hold_is_refused`] drives:
/// the set a start names and the modality that set holds, the modality the start asks for, and
/// the sentence the start must be refused with — `None` where the set can be run that way and
/// the start is served.
struct ModalityCase<'a> {
    case: &'a str,
    test_set_id: &'a str,
    set_modality: &'a str,
    requested: Option<&'a str>,
    refusal: Option<&'a str>,
}

/// A start asking for a modality the test set it names cannot be run in is refused naming the
/// set; one the set can be run in is served.
///
/// RULE: a test set holds the turns of the file it was imported from under ONE modality, and
/// that bounds the runs it can be taken for — a text set holds no audio, so an audio run of it
/// is refused with the modelled `ValidationException` (HTTP 400) naming the set the
/// `testSetId` resolved to and both modalities, while an audio set carries the written
/// utterance beside the spoken one and serves a run in either. A refused start records no
/// execution and leaves the set exactly as it was.
#[tokio::test]
async fn a_start_in_a_modality_the_test_set_does_not_hold_is_refused() {
    let (router, engine) = emulator_with_runtime();
    let bot_id = create_bot(&router, &create_body("ModalityBot", 300, json!({}))).await;
    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&bot_id, DRAFT),
        Some(locale_body(LOCALE_ID, 0.4, json!({}))),
    )
    .await;
    assert_eq!(status, 202, "setup CreateBotLocale: got {status} {created:?}");
    let csv = "Conversation Id,Source,Input,Expected Output Intent\n\
               c-1,User,hello there,Greeting\n";
    // Two text sets under DIFFERENT names, so the name the refusal states is the one the
    // request's own `testSetId` resolved to rather than a single case's text, and one audio
    // set, which is the modality that holds both.
    let text_set = seed_test_set(&engine, "TextOnlySet", state::TEST_SET_STATUS_READY, csv);
    let other_text_set = seed_test_set(&engine, "SecondTextSet", state::TEST_SET_STATUS_READY, csv);
    let audio_set = seed_test_set_of_modality(
        &engine,
        "AudioSet",
        state::TEST_SET_STATUS_READY,
        csv,
        state::TEST_SET_MODALITY_AUDIO,
    );

    // The rows cross every member of the modelled `TestSetModality` a set can hold with every
    // `TestExecutionModality` a start can ask for, plus the start that asks for none.
    let rows: Vec<ModalityCase<'_>> = vec![
        ModalityCase {
            case: "an audio run of a text set",
            test_set_id: &text_set,
            set_modality: state::TEST_SET_MODALITY_TEXT,
            requested: Some("Audio"),
            refusal: Some(
                "Test-Set 'TextOnlySet' supports test execution only in text mode, but \
                 requested test-execution was for audio",
            ),
        },
        ModalityCase {
            case: "an audio run of another text set",
            test_set_id: &other_text_set,
            set_modality: state::TEST_SET_MODALITY_TEXT,
            requested: Some("Audio"),
            refusal: Some(
                "Test-Set 'SecondTextSet' supports test execution only in text mode, but \
                 requested test-execution was for audio",
            ),
        },
        ModalityCase {
            case: "a text run of a text set",
            test_set_id: &text_set,
            set_modality: state::TEST_SET_MODALITY_TEXT,
            requested: Some("Text"),
            refusal: None,
        },
        ModalityCase {
            case: "a run of a text set asking for no modality",
            test_set_id: &text_set,
            set_modality: state::TEST_SET_MODALITY_TEXT,
            requested: None,
            refusal: None,
        },
        ModalityCase {
            case: "an audio run of an audio set",
            test_set_id: &audio_set,
            set_modality: state::TEST_SET_MODALITY_AUDIO,
            requested: Some("Audio"),
            refusal: None,
        },
        ModalityCase {
            case: "a text run of an audio set",
            test_set_id: &audio_set,
            set_modality: state::TEST_SET_MODALITY_AUDIO,
            requested: Some("Text"),
            refusal: None,
        },
        ModalityCase {
            case: "a run of an audio set asking for no modality",
            test_set_id: &audio_set,
            set_modality: state::TEST_SET_MODALITY_AUDIO,
            requested: None,
            refusal: None,
        },
    ];

    for ModalityCase {
        case,
        test_set_id,
        set_modality,
        requested,
        refusal,
    } in rows
    {
        let before = held_executions(&engine);
        let mut body = start_body(&bot_id, state::TEST_BOT_ALIAS_ID, LOCALE_ID, "NonStreaming");
        if let Some(modality) = requested {
            body["testExecutionModality"] = json!(modality);
        }
        let (status, answered) = call(&router, "POST", &start_uri(test_set_id), Some(body)).await;
        match refusal {
            Some(message) => {
                assert_eq!(
                    (status, error_code(&answered), text(&answered, "message")),
                    (400, "ValidationException", message.to_string()),
                    "case {case:?}: expected the modality refusal naming the set, got {status} \
                     {answered:?}"
                );
                assert_eq!(
                    held_executions(&engine),
                    before,
                    "case {case:?}: a refused start must record no execution"
                );
            }
            None => assert_eq!(
                status, 202,
                "case {case:?}: a run the set holds must be served, got {status} {answered:?}"
            ),
        }
        // The set is what it was: a refused start writes nothing, and a served one does not
        // change the set it runs.
        let (status, described) = call(&router, "GET", &format!("/testsets/{test_set_id}"), None).await;
        assert_eq!(
            (
                status,
                text(&described, "status"),
                text(&described, "modality")
            ),
            (
                200,
                state::TEST_SET_STATUS_READY.to_string(),
                set_modality.to_string()
            ),
            "case {case:?}: the test set must still read Ready in its own modality, got \
             {status} {described:?}"
        );
    }
}

/// A served start records the execution and the reads of this service report it back; the run
/// takes every turn of the test set against the target bot and the execution completes.
///
/// RULE: `StartTestExecution` records the execution it was asked for — against the test set and
/// target the request named, under the API mode and modality it asked for — and that execution
/// is RUN: each user turn of the set is taken against the target bot, so the execution reaches
/// `Completed` holding, per turn, what the bot answered compared with what the set expected.
#[tokio::test]
async fn a_started_execution_is_recorded_run_and_read_back() {
    let (router, engine) = emulator_with_runtime();
    // Two intents, each with one sample utterance, so a turn can be recognised as one of them
    // and an utterance that is neither falls back.
    let bot_id = built_bot(
        &router,
        "TestWorkbenchBot",
        &[
            ("OrderFlowers", "I would like to order flowers"),
            ("TrackOrder", "where is my order"),
        ],
    )
    .await;

    // The rows of the staged file span what the comparison generalises over: an agent turn, a
    // user turn the bot resolves to the intent the set expects, one it resolves to another
    // intent, one the bot cannot resolve at all (which is the locale's fallback intent), and
    // three conversations, so the turns of one conversation are not the turns of another.
    let csv = "Conversation Id,Source,Input,Expected Output Intent\n\
               c-1,Agent,What can I help you with?,\n\
               c-1,User,I would like to order flowers,OrderFlowers\n\
               c-1,Agent,Your flowers are on the way,\n\
               c-2,User,where is my order,OrderFlowers\n\
               c-3,User,xyzzy plugh frotz,FallbackIntent\n";
    let test_set_id = seed_test_set(&engine, "WorkbenchSet", state::TEST_SET_STATUS_READY, csv);

    let (status, started) = call(
        &router,
        "POST",
        &start_uri(&test_set_id),
        Some(json!({
            "apiMode": "NonStreaming",
            "testExecutionModality": "Text",
            "target": {
                "botAliasTarget": {
                    "botId": bot_id,
                    "botAliasId": state::TEST_BOT_ALIAS_ID,
                    "localeId": LOCALE_ID,
                },
            },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected StartTestExecution to answer 202, got {status} {started:?}"
    );
    let test_execution_id = text(&started, "testExecutionId");
    assert_eq!(
        (
            text(&started, "testSetId"),
            text(&started, "apiMode"),
            text(&started, "testExecutionModality"),
            test_execution_id.len(),
        ),
        (
            test_set_id.clone(),
            "NonStreaming".to_string(),
            "Text".to_string(),
            10,
        ),
        "the start must report the execution it recorded, got {started:?}"
    );
    let started_target = member(&member(&started, "target"), "botAliasTarget");
    assert_eq!(
        (
            text(&started_target, "botId"),
            text(&started_target, "botAliasId"),
            text(&started_target, "localeId"),
        ),
        (
            bot_id.clone(),
            state::TEST_BOT_ALIAS_ID.to_string(),
            LOCALE_ID.to_string(),
        ),
        "the start must report the target it was given, got {started:?}"
    );

    // The execution is read back through its own id, and reports the test set it runs under the
    // name that set carries.
    let described = settled_execution(&router, "the recorded execution", &test_execution_id).await;
    assert_eq!(
        (
            text(&described, "testExecutionId"),
            text(&described, "testSetId"),
            text(&described, "testSetName"),
            text(&described, "apiMode"),
            text(&described, "testExecutionModality"),
            text(&described, "testExecutionStatus"),
            member(&described, "failureReasons"),
        ),
        (
            test_execution_id.clone(),
            test_set_id.clone(),
            "WorkbenchSet".to_string(),
            "NonStreaming".to_string(),
            "Text".to_string(),
            state::TEST_EXECUTION_STATUS_COMPLETED.to_string(),
            Value::Null,
        ),
        "the read must report the stored execution, completed with nothing to report as a \
         failure, got {described:?}"
    );

    // And the run took every turn of the set: one result per turn, in the order the file lays
    // them out, each one the comparison of what the bot answered with what the set expected.
    let outcomes = turn_outcomes(&engine, &test_execution_id);
    let matched = state::TEST_RESULT_MATCHED.to_string();
    let mismatched = state::TEST_RESULT_MISMATCHED.to_string();
    let expected: Vec<(i64, Outcome)> = vec![
        (
            1,
            Outcome::Agent {
                expected: "What can I help you with?".to_string(),
            },
        ),
        (
            2,
            Outcome::User {
                actual_intent: Some("OrderFlowers".to_string()),
                intent_match: Some(matched.clone()),
                slot_match: Some(matched.clone()),
                end_to_end: Some(matched.clone()),
            },
        ),
        (
            3,
            Outcome::Agent {
                expected: "Your flowers are on the way".to_string(),
            },
        ),
        (
            4,
            Outcome::User {
                actual_intent: Some("TrackOrder".to_string()),
                intent_match: Some(mismatched.clone()),
                slot_match: Some(matched.clone()),
                end_to_end: Some(mismatched.clone()),
            },
        ),
        (
            5,
            Outcome::User {
                // An utterance the bot cannot resolve is the locale's fallback intent, which
                // is exactly what this turn of the set expects of it.
                actual_intent: Some(state::FALLBACK_INTENT_NAME.to_string()),
                intent_match: Some(matched.clone()),
                slot_match: Some(matched.clone()),
                end_to_end: Some(matched.clone()),
            },
        ),
    ];
    assert_eq!(
        outcomes, expected,
        "the run must hold one result per turn of the set, each comparing what the bot \
         answered with what the set expected"
    );

    // The OPENING agent turn of a conversation is compared against nothing: the bot had said
    // nothing in that conversation when the set expected its first prompt.
    assert_eq!(
        opening_agent_prompt(&engine, &test_execution_id),
        None,
        "the opening agent turn of a conversation has no prompt of the bot's to compare"
    );

    // Reading the execution again reports the same record: a read serves what the run wrote and
    // moves nothing a later caller sees.
    let (_, again) = call(&router, "GET", &execution_uri(&test_execution_id), None).await;
    assert_eq!(
        again, described,
        "a second read must report the same stored execution, got {again:?}"
    );
    assert_eq!(
        turn_outcomes(&engine, &test_execution_id),
        outcomes,
        "a read must not change what the run recorded"
    );
}

/// The prompt the bot had actually given when the FIRST agent turn of the set was compared.
fn opening_agent_prompt(
    engine: &engine::InMemoryEngine,
    test_execution_id: &str,
) -> Option<String> {
    let store = state::service_state(engine).expect("the Lex Models V2 store is there");
    let store = store.lock();
    store
        .test_executions
        .get(test_execution_id)
        .into_iter()
        .flat_map(|execution| execution.results.iter())
        .find_map(|item| item.turn_result.agent.as_ref())
        .and_then(|agent| agent.actual_agent_prompt.clone())
}
