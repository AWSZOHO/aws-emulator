// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListTestExecutionResultItems`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the modelled constraints and the error envelopes are
//! exercised exactly as a client sees them. The harness is `test_execution_start`'s, reused
//! rather than copied: the Amazon Lex V2 runtime is mounted beside this service so the turns a
//! run grades are turns really taken against a bot this store holds.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * every view this operation serves is computed from the turns the run of the execution took
//!   — the tally over conversations, the per-conversation items, the tally per intent, the
//!   tally per slot of each intent, and the turns themselves — and only the view the request
//!   asked for is reported;
//! * a conversation holding more than one turn is a multi-turn conversation, and a conversation
//!   matches end to end only when every graded turn of it matched;
//! * the conversation-level view is narrowed to the conversations that came to the status
//!   `conversationLevelTestResultsFilterBy.endToEndResult` names;
//! * each view is paged: a page holds no more than `maxResults` items and `nextToken` resumes
//!   the same total order without losing or repeating one;
//! * an execution the store does not hold, a page size outside the modelled range, a status
//!   outside the modelled enum and a `nextToken` this operation did not issue for the view it
//!   was sent to are refused, and listing changes nothing a later caller sees.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::ops::types::{
    BotAliasTestExecutionTarget, TestExecutionTarget,
};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{
    call, create_body, create_bot, emulator_with_engine, error_code, member, text,
};
use crate::test_execution_start::{
    built_bot, emulator_with_runtime, seed_test_set, settled_execution, start_uri, LOCALE_ID,
};

/// An id in the shape the modelled `Id` fixes (len 10..10, pattern `^[0-9a-zA-Z]+$`) that
/// nothing of this store ever minted: minting draws from the UPPERCASE alphanumerics, so a
/// lowercase id is well formed and names no record.
const UNKNOWN_ID: &str = "nosuchid00";

/// The intents the bot of this suite is authored with, each with one sample utterance, so a
/// turn can be recognised as one of them and an utterance that is neither falls back.
const INTENTS: [(&str, &str); 2] = [
    ("OrderFlowers", "I would like to order flowers"),
    ("TrackOrder", "where is my order"),
];

/// The test set every run of this suite is taken from.
///
/// Its rows span what the grading generalises over: an agent turn, a user turn the bot resolves
/// to the intent the set expects, one it resolves to another intent, a user turn expecting a
/// SLOT value, a conversation holding more than one turn and two holding one each. The slot
/// column is one a prepared test set names after the expected-intent column, one per expected
/// slot value.
const CSV: &str = "Conversation Id,Source,Input,Expected Output Intent,FlowerType\n\
                   c-1,Agent,What can I help you with?,,\n\
                   c-1,User,I would like to order flowers,OrderFlowers,\n\
                   c-2,User,where is my order,OrderFlowers,\n\
                   c-3,User,I would like to order flowers,OrderFlowers,roses\n";

/// What this suite reads off one conversation-level item: the conversation, what it came to,
/// one entry per intent it expected and one per slot of each.
type ConversationRow = (String, String, Vec<(String, String)>, Vec<(String, String, String)>);

/// What this suite reads off one slot-resolution item: the intent, whether the conversation its
/// turns were taken in holds more than one turn, and one row per slot of it.
type SlotRow = (String, bool, Vec<(String, i64, Value)>);

/// `ListTestExecutionResultItems`'s URI: `POST /testexecutions/{testExecutionId}/results`
/// (`smithy_query(query="operation",operation="ListTestExecutionResultItems")`).
fn results_uri(test_execution_id: &str) -> String {
    format!("/testexecutions/{test_execution_id}/results")
}

/// A request body asking for the view `result_type` and nothing else.
fn results_body(result_type: &str) -> Value {
    json!({ "resultFilterBy": { "resultTypeFilter": result_type } })
}

/// Ask for a view of `test_execution_id`'s results.
async fn results(
    router: &MultiServiceRouter,
    test_execution_id: &str,
    body: Value,
) -> (u16, Value) {
    call(router, "POST", &results_uri(test_execution_id), Some(body)).await
}

/// The items the response puts under the `view` member of `testExecutionResults`.
fn view_items(response: &Value, view: &str) -> Vec<Value> {
    let results = member(response, "testExecutionResults");
    member(&member(&results, view), "items")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Which members of `testExecutionResults` the response reports at all.
fn reported_views(response: &Value) -> Vec<String> {
    member(response, "testExecutionResults")
        .as_object()
        .map(|members| {
            members
                .iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(name, _)| name.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// The entries a list member of `item` holds.
fn entries(item: &Value, name: &str) -> Vec<Value> {
    member(item, name).as_array().cloned().unwrap_or_default()
}

/// A modelled `TestResultMatchStatusCountMap` as the wire renders it: one entry per status a
/// comparison came to, and none for a status nothing came to.
fn counts(of: &[(&str, i64)]) -> Value {
    Value::Object(
        of.iter()
            .map(|(status, count)| ((*status).to_string(), json!(count)))
            .collect(),
    )
}

/// Run [`CSV`] against a bot authored for it and answer the emulator and the settled
/// execution's `testExecutionId`.
async fn settled_run(bot_name: &str, set_name: &str) -> (MultiServiceRouter, String) {
    let (router, engine) = emulator_with_runtime();
    let bot_id = built_bot(&router, bot_name, &INTENTS).await;
    let test_set_id = seed_test_set(&engine, set_name, state::TEST_SET_STATUS_READY, CSV);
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
        "setup StartTestExecution: expected 202, got {status} {started:?}"
    );
    let test_execution_id = text(&started, "testExecutionId");
    let described = settled_execution(&router, "the run of the suite's test set", &test_execution_id).await;
    assert_eq!(
        text(&described, "testExecutionStatus"),
        state::TEST_EXECUTION_STATUS_COMPLETED,
        "setup: every turn of the set must have been taken, last saw {described:?}"
    );
    (router, test_execution_id)
}

/// An emulator holding one execution the store was seeded with, whose run took no turn at all.
///
/// The bot the execution targets is created through the API, so the target it names is a bot
/// this store really holds; the execution itself is seeded the way the listing suite seeds one,
/// which is what makes the assertions over it about the READ rather than about a start.
async fn seeded_execution() -> (MultiServiceRouter, String) {
    let (router, engine) = emulator_with_engine();
    let bot_id = create_bot(&router, &create_body("ResultsReadBot", 300, json!({}))).await;
    let state = state::service_state(&*engine).expect("the Lex Models V2 store is there");
    let mut store = state.lock();
    let test_execution_id = store.mint_test_execution_id();
    store.test_executions.insert(
        test_execution_id.clone(),
        state::TestExecution {
            test_execution_status: state::TEST_EXECUTION_STATUS_COMPLETED.to_string(),
            ..state::TestExecution::started(
                test_execution_id.clone(),
                "TESTSET001".to_string(),
                "EmptySet".to_string(),
                TestExecutionTarget {
                    bot_alias_target: Some(BotAliasTestExecutionTarget {
                        bot_id,
                        bot_alias_id: state::TEST_BOT_ALIAS_ID.to_string(),
                        locale_id: LOCALE_ID.to_string(),
                    }),
                },
                "NonStreaming".to_string(),
                None,
                std::time::SystemTime::now(),
            )
        },
    );
    drop(store);
    (router, test_execution_id)
}

/// Every view of an execution's results is computed from the turns its run took, and only the
/// view the request asked for is reported.
///
/// RULE: the results of a test set execution are the turns the run took against the target bot,
/// grouped into the conversations the test set named — a conversation holding more than one turn
/// is a multi-turn conversation, and a conversation, an intent or a slot matches only when every
/// graded turn of it matched. Each view the modelled `TestResultTypeFilter` names is an
/// aggregate of those turns, and the request's own filter decides which one is reported.
#[tokio::test]
async fn every_view_of_an_execution_is_computed_from_the_turns_its_run_took() {
    let (router, test_execution_id) = settled_run("ResultViewBot", "ResultViewSet").await;
    let matched = state::TEST_RESULT_MATCHED;
    let mismatched = state::TEST_RESULT_MISMATCHED;

    // Only the view asked for is reported, whichever member of the modelled enum that is.
    for (result_type, view) in [
        ("OverallTestResults", "overallTestResults"),
        ("ConversationLevelTestResults", "conversationLevelTestResults"),
        (
            "IntentClassificationTestResults",
            "intentClassificationTestResults",
        ),
        (
            "SlotResolutionTestResults",
            "intentLevelSlotResolutionTestResults",
        ),
        ("UtteranceLevelResults", "utteranceLevelTestResults"),
    ] {
        let (status, answered) = results(&router, &test_execution_id, results_body(result_type)).await;
        assert_eq!(
            (status, reported_views(&answered)),
            (200, vec![view.to_string()]),
            "case {result_type:?}: expected 200 reporting {view:?} alone, got {status} {answered:?}"
        );
    }

    // The OVERALL tally counts the conversations themselves: one row for the two conversations
    // of a single turn each (one of which matched nothing: the bot answered another intent) and
    // one for the conversation holding an agent turn and a user turn.
    let (_, overall) = results(
        &router,
        &test_execution_id,
        results_body("OverallTestResults"),
    )
    .await;
    let items = view_items(&overall, "overallTestResults");
    let reported: Vec<(bool, i64, Value)> = items
        .iter()
        .map(|item| {
            (
                member(item, "multiTurnConversation")
                    .as_bool()
                    .unwrap_or_default(),
                member(item, "totalResultCount").as_i64().unwrap_or(-1),
                member(item, "endToEndResultCounts"),
            )
        })
        .collect();
    assert_eq!(
        reported,
        vec![
            (false, 2, counts(&[(mismatched, 2)])),
            (true, 1, counts(&[(matched, 1)])),
        ],
        "expected the single-turn conversations counted apart from the multi-turn one, got \
         {items:?}"
    );

    // The CONVERSATION-level view reports one item per conversation the set named, each stating
    // what its intents and its slots came to.
    let (_, conversations) = results(
        &router,
        &test_execution_id,
        results_body("ConversationLevelTestResults"),
    )
    .await;
    let items = view_items(&conversations, "conversationLevelTestResults");
    let reported: Vec<ConversationRow> =
        items
            .iter()
            .map(|item| {
                (
                    text(item, "conversationId"),
                    text(item, "endToEndResult"),
                    entries(item, "intentClassificationResults")
                        .iter()
                        .map(|entry| (text(entry, "intentName"), text(entry, "matchResult")))
                        .collect(),
                    entries(item, "slotResolutionResults")
                        .iter()
                        .map(|entry| {
                            (
                                text(entry, "intentName"),
                                text(entry, "slotName"),
                                text(entry, "matchResult"),
                            )
                        })
                        .collect(),
                )
            })
            .collect();
    assert_eq!(
        reported,
        vec![
            (
                "c-1".to_string(),
                matched.to_string(),
                vec![("OrderFlowers".to_string(), matched.to_string())],
                Vec::new(),
            ),
            (
                "c-2".to_string(),
                mismatched.to_string(),
                vec![("OrderFlowers".to_string(), mismatched.to_string())],
                Vec::new(),
            ),
            (
                "c-3".to_string(),
                mismatched.to_string(),
                vec![("OrderFlowers".to_string(), matched.to_string())],
                // The set expects a flower type of this turn and the bot filled no slot at
                // all, so the slot the conversation is graded on did not match.
                vec![(
                    "OrderFlowers".to_string(),
                    "FlowerType".to_string(),
                    mismatched.to_string(),
                )],
            ),
        ],
        "expected one item per conversation the set named, got {items:?}"
    );

    // The INTENT tally counts the user turns that expected each intent, with the turns of
    // multi-turn conversations counted apart from the single-turn ones.
    let (_, intents) = results(
        &router,
        &test_execution_id,
        results_body("IntentClassificationTestResults"),
    )
    .await;
    let items = view_items(&intents, "intentClassificationTestResults");
    let reported: Vec<(String, bool, i64, Value)> = items
        .iter()
        .map(|item| {
            let counts = member(item, "resultCounts");
            (
                text(item, "intentName"),
                member(item, "multiTurnConversation")
                    .as_bool()
                    .unwrap_or_default(),
                member(&counts, "totalResultCount").as_i64().unwrap_or(-1),
                member(&counts, "intentMatchResultCounts"),
            )
        })
        .collect();
    assert_eq!(
        reported,
        vec![
            (
                "OrderFlowers".to_string(),
                false,
                2,
                counts(&[(matched, 1), (mismatched, 1)])
            ),
            (
                "OrderFlowers".to_string(),
                true,
                1,
                counts(&[(matched, 1)])
            ),
        ],
        "expected the turns of each intent counted by the kind of conversation they are in, got \
         {items:?}"
    );

    // The SLOT tally reports one entry per slot of each intent the set expected a value of.
    let (_, slots) = results(
        &router,
        &test_execution_id,
        results_body("SlotResolutionTestResults"),
    )
    .await;
    let items = view_items(&slots, "intentLevelSlotResolutionTestResults");
    let reported: Vec<SlotRow> = items
        .iter()
        .map(|item| {
            (
                text(item, "intentName"),
                member(item, "multiTurnConversation")
                    .as_bool()
                    .unwrap_or_default(),
                entries(item, "slotResolutionResults")
                    .iter()
                    .map(|entry| {
                        let counts = member(entry, "resultCounts");
                        (
                            text(entry, "slotName"),
                            member(&counts, "totalResultCount").as_i64().unwrap_or(-1),
                            member(&counts, "slotMatchResultCounts"),
                        )
                    })
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        reported,
        vec![(
            "OrderFlowers".to_string(),
            false,
            vec![("FlowerType".to_string(), 1, counts(&[(mismatched, 1)]))],
        )],
        "expected one entry for the only slot the set expected a value of, got {items:?}"
    );

    // The UTTERANCE-level view is the turns themselves, in the order the set lays them out,
    // each carrying what the run compared.
    let (_, utterances) = results(
        &router,
        &test_execution_id,
        results_body("UtteranceLevelResults"),
    )
    .await;
    let items = view_items(&utterances, "utteranceLevelTestResults");
    let reported: Vec<(i64, String, String, String, String)> = items
        .iter()
        .map(|item| {
            let user = member(&member(item, "turnResult"), "user");
            (
                member(item, "recordNumber").as_i64().unwrap_or(-1),
                text(item, "conversationId"),
                text(&user, "intentMatchResult"),
                text(&user, "slotMatchResult"),
                text(&user, "endToEndResult"),
            )
        })
        .collect();
    assert_eq!(
        reported,
        vec![
            // The agent turn carries a prompt and no match status at all.
            (1, "c-1".to_string(), String::new(), String::new(), String::new()),
            (
                2,
                "c-1".to_string(),
                matched.to_string(),
                matched.to_string(),
                matched.to_string(),
            ),
            (
                3,
                "c-2".to_string(),
                mismatched.to_string(),
                matched.to_string(),
                mismatched.to_string(),
            ),
            (
                4,
                "c-3".to_string(),
                matched.to_string(),
                mismatched.to_string(),
                mismatched.to_string(),
            ),
        ],
        "expected one item per turn of the set, got {items:?}"
    );
    // The agent turn of the set states the prompt it expected.
    let agent = member(&member(&items[0], "turnResult"), "agent");
    assert_eq!(
        text(&agent, "expectedAgentPrompt"),
        "What can I help you with?",
        "expected the agent turn to state the prompt the set expected, got {:?}",
        items[0]
    );
    // A turn of a MULTI-TURN conversation also states what that whole conversation came to.
    let details: Vec<String> = items
        .iter()
        .map(|item| {
            let user = member(&member(item, "turnResult"), "user");
            text(
                &member(&user, "conversationLevelResult"),
                "endToEndResult",
            )
        })
        .collect();
    assert_eq!(
        details,
        vec![
            String::new(),
            matched.to_string(),
            String::new(),
            String::new()
        ],
        "expected only the graded turn of the multi-turn conversation to state what it came to, \
         got {items:?}"
    );

    // Reading a view again reports the same items: a read serves what the run wrote and moves
    // nothing a later caller sees.
    let (_, again) = results(
        &router,
        &test_execution_id,
        results_body("UtteranceLevelResults"),
    )
    .await;
    assert_eq!(
        again, utterances,
        "a second read must report the same results, got {again:?}"
    );
}

/// The conversation-level view is narrowed by the status asked for, and every view is paged.
///
/// RULE: `conversationLevelTestResultsFilterBy.endToEndResult` selects the conversations that
/// came to that status; `maxResults` bounds how many items one page carries and `nextToken`
/// resumes the same total order, so walking the pages of a view yields each of its items exactly
/// once.
#[tokio::test]
async fn a_view_is_filtered_and_paged() {
    let (router, test_execution_id) = settled_run("ResultPageBot", "ResultPageSet").await;

    // The filter leaves exactly the conversations that came to the status asked for; the rows
    // span every member of the modelled `TestResultMatchStatus`.
    for (case, wanted, expected) in [
        (
            "matched conversations",
            state::TEST_RESULT_MATCHED,
            vec!["c-1".to_string()],
        ),
        (
            "mismatched conversations",
            state::TEST_RESULT_MISMATCHED,
            vec!["c-2".to_string(), "c-3".to_string()],
        ),
        (
            "conversations the runtime refused",
            state::TEST_RESULT_EXECUTION_ERROR,
            Vec::new(),
        ),
    ] {
        let (status, filtered) = results(
            &router,
            &test_execution_id,
            json!({
                "resultFilterBy": {
                    "resultTypeFilter": "ConversationLevelTestResults",
                    "conversationLevelTestResultsFilterBy": { "endToEndResult": wanted },
                },
            }),
        )
        .await;
        let reported: Vec<String> = view_items(&filtered, "conversationLevelTestResults")
            .iter()
            .map(|item| text(item, "conversationId"))
            .collect();
        assert_eq!(
            (status, reported),
            (200, expected.clone()),
            "case {case:?}: expected 200 reporting {expected:?}, got {status} {filtered:?}"
        );
    }

    // Each view is paged a page at a time, and the pages together are the whole view. The rows
    // span the views whose item lists this run holds more than one of.
    for (case, result_type, view, expected) in [
        (
            "the turns themselves",
            "UtteranceLevelResults",
            "utteranceLevelTestResults",
            4,
        ),
        (
            "the conversations",
            "ConversationLevelTestResults",
            "conversationLevelTestResults",
            3,
        ),
        (
            "the tally over conversations",
            "OverallTestResults",
            "overallTestResults",
            2,
        ),
        (
            "the tally per intent",
            "IntentClassificationTestResults",
            "intentClassificationTestResults",
            2,
        ),
    ] {
        let (_, whole_response) =
            results(&router, &test_execution_id, results_body(result_type)).await;
        let whole = view_items(&whole_response, view);
        assert_eq!(
            whole.len(),
            expected,
            "case {case:?}: expected the unpaged view to hold {expected} items, got {whole:?}"
        );
        assert_eq!(
            member(&whole_response, "nextToken"),
            Value::Null,
            "case {case:?}: a view served whole has no remainder to report, got \
             {whole_response:?}"
        );

        let mut walked: Vec<Value> = Vec::new();
        let mut next_token: Option<String> = None;
        for _ in 0..=expected {
            let mut body = results_body(result_type);
            body["maxResults"] = json!(1);
            if let Some(token) = &next_token {
                body["nextToken"] = json!(token);
            }
            let (status, page) = results(&router, &test_execution_id, body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected a page to be served, got {status} {page:?}"
            );
            let items = view_items(&page, view);
            assert!(
                items.len() <= 1,
                "case {case:?}: expected at most the page size asked for, got {items:?}"
            );
            walked.extend(items);
            next_token = member(&page, "nextToken").as_str().map(str::to_string);
            if next_token.is_none() {
                break;
            }
        }
        assert_eq!(
            (next_token.clone(), walked.clone()),
            (None, whole.clone()),
            "case {case:?}: expected the pages walked to be the whole view exactly once, got \
             {walked:?} with {next_token:?} left"
        );
    }

    // A `nextToken` this operation issued for ANOTHER view resumes nothing: it is not a token
    // of the view it was sent to.
    let (_, page) = results(
        &router,
        &test_execution_id,
        json!({
            "resultFilterBy": { "resultTypeFilter": "UtteranceLevelResults" },
            "maxResults": 1,
        }),
    )
    .await;
    let foreign = text(&page, "nextToken");
    assert!(
        !foreign.is_empty(),
        "setup: the first page of four items must report a remainder, got {page:?}"
    );
    let (status, refused) = results(
        &router,
        &test_execution_id,
        json!({
            "resultFilterBy": { "resultTypeFilter": "ConversationLevelTestResults" },
            "nextToken": foreign,
        }),
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&refused).to_string(),
            text(&refused, "message")
        ),
        (
            400,
            "ValidationException".to_string(),
            state::INVALID_NEXT_TOKEN_MESSAGE.to_string()
        ),
        "a token minted for another view must be refused, got {status} {refused:?}"
    );
}

/// A request this operation cannot serve is refused, and an execution whose run took no turn
/// reports every view empty.
///
/// RULE: a read names an execution this control plane holds, a page size inside the modelled
/// range and values inside the modelled enums; anything else is refused — the resource that does
/// not exist with the one sentence this service states for it, and the rest as the modelled
/// `ValidationException`. An execution holding no graded turn has no item to report in any view,
/// which is an empty view rather than a refusal.
#[tokio::test]
async fn a_request_this_operation_cannot_serve_is_refused() {
    let (router, test_execution_id) = seeded_execution().await;

    // An execution this store holds none of is the resource that does not exist.
    let (status, refused) = results(
        &router,
        UNKNOWN_ID,
        results_body("UtteranceLevelResults"),
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&refused).to_string(),
            text(&refused, "message")
        ),
        (
            404,
            "ResourceNotFoundException".to_string(),
            state::RESOURCE_NOT_FOUND_MESSAGE.to_string()
        ),
        "a read of an execution the store does not hold must be refused, got {status} {refused:?}"
    );

    // (case, the body sent, the sentence the refusal states, where it has one)
    let rows: Vec<(&str, Value, Option<String>)> = vec![
        (
            "a page size below the modelled range",
            json!({
                "resultFilterBy": { "resultTypeFilter": "UtteranceLevelResults" },
                "maxResults": 0,
            }),
            None,
        ),
        (
            "a page size above the modelled range",
            json!({
                "resultFilterBy": { "resultTypeFilter": "UtteranceLevelResults" },
                "maxResults": i64::try_from(state::MAX_LIST_PAGE).unwrap_or(i64::MAX) + 1,
            }),
            None,
        ),
        (
            "a view outside the modelled enum",
            json!({ "resultFilterBy": { "resultTypeFilter": "NotAModelledView" } }),
            None,
        ),
        (
            "a status outside the modelled enum",
            json!({
                "resultFilterBy": {
                    "resultTypeFilter": "ConversationLevelTestResults",
                    "conversationLevelTestResultsFilterBy": { "endToEndResult": "NotAStatus" },
                },
            }),
            None,
        ),
        (
            "a token this operation never issued",
            json!({
                "resultFilterBy": { "resultTypeFilter": "UtteranceLevelResults" },
                "nextToken": "not-a-token-this-service-minted",
            }),
            Some(state::INVALID_NEXT_TOKEN_MESSAGE.to_string()),
        ),
    ];

    for (case, body, message) in rows {
        let (status, refused) = results(&router, &test_execution_id, body.clone()).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException for {body:?}, got {status} \
             {refused:?}"
        );
        if let Some(message) = message {
            assert_eq!(
                text(&refused, "message"),
                message,
                "case {case:?}: expected the sentence {message:?}, got {refused:?}"
            );
        }
    }

    // Every view of an execution whose run took no turn is served, empty, with no remainder.
    for result_type in [
        "OverallTestResults",
        "ConversationLevelTestResults",
        "IntentClassificationTestResults",
        "SlotResolutionTestResults",
        "UtteranceLevelResults",
    ] {
        let (status, served) = results(
            &router,
            &test_execution_id,
            results_body(result_type),
        )
        .await;
        let view = reported_views(&served);
        let items: Vec<Value> = view
            .first()
            .map(|name| view_items(&served, name))
            .unwrap_or_default();
        assert_eq!(
            (status, view.len(), items.len(), member(&served, "nextToken")),
            (200, 1, 0, Value::Null),
            "case {result_type:?}: expected one empty view and no remainder, got {status} \
             {served:?}"
        );
    }
}
