// SPDX-License-Identifier: CC0-1.0

//! A turn of an intent whose FULFILMENT code hook the bot turned off, taken
//! against an alias that DOES name a function for the locale.
//!
//! The rule, one level above the reported case:
//!
//! > The intent's `fulfillmentCodeHook` is what says whether a function performs
//! > the fulfilment at all — "indicates whether a Lambda function should be
//! > invoked to fulfill a specific intent"
//! > (`smithy_query(query="shape",shape="FulfillmentCodeHookSettings")` on the
//! > control plane's model), beside the `active` flag that "determines whether the
//! > fulfillment code hook is used. When active is false, the code hook doesn't
//! > run" — while WHICH function it would be belongs to the addressed alias's
//! > `botAliasLocaleSettings.codeHookSpecification`. So a dialog that reaches the
//! > fulfilment of an intent whose hook either flag turned off invokes NOTHING,
//! > whatever the alias names, and the dialog closes. What such a turn SAYS is the
//! > two flags apart: an intent that does not `enable` a function left its hook in
//! > use and that fulfilment came to the successful end — nothing could have
//! > thrown, timed out or reported a failed intent — so the turn plays the
//! > response the intent authored for success
//! > (`postFulfillmentStatusSpecification.successResponse`), while a hook marked
//! > not active is not in use at all and sends none of that specification. The
//! > intent's own closing response is authored outside the specification and
//! > follows either way. A turn of an intent whose hook IS enabled and active
//! > reaches for that alias's function instead.
//!
//! What the alias names here is a function nothing holds, which is exactly what
//! makes the rule observable from this crate alone: an invocation that WAS issued
//! leaves the turn with none of what the hook was to decide — the modelled
//! `DependencyFailedException` (HTTP 424), as
//! [`crate::alias_code_hook`] pins — so a row served with the bot's own words
//! proves no function was reached for. The function's own RUN needs AWS Lambda
//! mounted beside this service and is driven in
//! `core/router/tests/all/lexv2_runtime_dialog_steps.rs`.
//!
//! The rows span what the rule generalises over: WHICH flag turned the hook off
//! (`enabled`, `active`), what the intent authored to say for the fulfilment (a
//! success response, a success response beside a closing response, nothing at
//! all), and the enabled hook that reaches for the function; and each row is
//! taken through the encodings of a turn this service serves — `RecognizeText`'s
//! body, `RecognizeUtterance`'s payload and the `StartConversation` stream —
//! since no one of them holds a copy of the fulfilment leg.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::alias_code_hook::{create_alias, ABSENT_FUNCTION};
use crate::harness::{Emulator, Reply, DRAFT};
use crate::recognize_text_nlu::{at, messages};
use crate::start_conversation::{
    configuration, converse, message_contents, served, stream, text_input, INTENT_RESULT_EVENT,
    TEXT_RESPONSE_EVENT,
};

/// The locale the bot of this suite is built in.
const LOCALE: &str = "en_US";

/// The text `requestContentType` `RecognizeUtterance` accepts.
const TEXT_REQUEST_CONTENT_TYPE: &str = "text/plain; charset=utf-8";

/// The states of the modelled `IntentState` enum these turns reach: an intent the
/// BOT completed itself against one left for its caller to fulfil.
const READY_FOR_FULFILLMENT: &str = "ReadyForFulfillment";
/// See [`READY_FOR_FULFILLMENT`].
const FULFILLED: &str = "Fulfilled";

/// "`Close`: indicates that there will not be a response from the user"
/// (`DialogAction$type`): the step a dialog that reached its fulfilment is on.
const CLOSE: &str = "Close";

/// The plain text of each branch of `postFulfillmentStatusSpecification`, so a
/// turn that played one names which branch it took.
const ON_SUCCESS: &str = "Your membership is updated.";
/// See [`ON_SUCCESS`].
const ON_FAILURE: &str = "We could not update your membership.";

/// The intent's own `intentClosingSetting.closingResponse`, which is authored
/// outside the fulfilment's specification.
const CLOSING: &str = "Anything else today?";

/// One `ResponseSpecification` carrying a single plain-text message group.
fn response(text: &str) -> Value {
    json!({"messageGroups": [{"message": {"plainTextMessage": {"value": text}}}]})
}

/// What a row's turn must come to.
#[derive(Debug, Clone)]
enum Outcome {
    /// The turn is SERVED by the bot alone: it says exactly these, in this order,
    /// and leaves the intent in this state.
    Served {
        says: &'static [&'static str],
        state: &'static str,
    },
    /// The function the addressed alias names was reached for, and nothing holds
    /// it: the turn carries none of what the hook was to decide.
    ReachedForTheFunction,
}

/// One intent of the fixture: what makes it different from the others, the
/// `fulfillmentCodeHook` it authors, whether it authors a closing response of its
/// own, and what a turn that matches it must come to.
struct Row {
    case: &'static str,
    intent: &'static str,
    utterance: &'static str,
    fulfillment_code_hook: Value,
    closing: bool,
    outcome: Outcome,
}

/// Every intent the fixture declares, one per row of the table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The reported shape: the hook's own `enabled` turned off, with both
            // branches of the specification authored on it.
            case: "a hook the intent does not enable",
            intent: "RenewMembership",
            utterance: "renew my membership",
            fulfillment_code_hook: json!({
                "enabled": false,
                "postFulfillmentStatusSpecification": {
                    "successResponse": response(ON_SUCCESS),
                    "failureResponse": response(ON_FAILURE),
                },
            }),
            closing: false,
            outcome: Outcome::Served {
                says: &[ON_SUCCESS],
                state: READY_FOR_FULFILLMENT,
            },
        },
        Row {
            // The OTHER flag: "when active is false, the code hook doesn't run",
            // so a hook the author staged runs no function either — and the
            // specification hung off that switched-off hook sends nothing, so the
            // turn answers no message at all.
            case: "a hook the author staged with its active flag false",
            intent: "TellJoke",
            utterance: "tell me a joke",
            fulfillment_code_hook: json!({
                "enabled": true,
                "active": false,
                "postFulfillmentStatusSpecification": {
                    "successResponse": response(ON_SUCCESS),
                    "failureResponse": response(ON_FAILURE),
                },
            }),
            closing: false,
            outcome: Outcome::Served {
                says: &[],
                state: READY_FOR_FULFILLMENT,
            },
        },
        Row {
            // The staged hook on an intent that has a last word of its own: none of
            // the switched-off hook's specification is sent, and the closing
            // response the intent authored OUTSIDE it is the whole of what the turn
            // says.
            case: "a staged hook on an intent with a closing response of its own",
            intent: "RebindLedger",
            utterance: "rebind the ledger",
            fulfillment_code_hook: json!({
                "enabled": true,
                "active": false,
                "postFulfillmentStatusSpecification": {"successResponse": response(ON_SUCCESS)},
            }),
            closing: true,
            outcome: Outcome::Served {
                says: &[CLOSING],
                state: FULFILLED,
            },
        },
        Row {
            // The intent that has a last word of its own as well: the successful
            // fulfilment's response plays, the closing response follows it, and
            // the bot completed the intent itself.
            case: "a disabled hook on an intent with a closing response of its own",
            intent: "MowLawn",
            utterance: "mow the lawn",
            fulfillment_code_hook: json!({
                "enabled": false,
                "postFulfillmentStatusSpecification": {"successResponse": response(ON_SUCCESS)},
            }),
            closing: true,
            outcome: Outcome::Served {
                says: &[ON_SUCCESS, CLOSING],
                state: FULFILLED,
            },
        },
        Row {
            // A disabled hook with no specification at all: nothing of the
            // fulfilment is invented, so the intent's own closing response is the
            // whole of what the turn says.
            case: "a disabled hook authoring no post-fulfilment response at all",
            intent: "BookLocker",
            utterance: "book a locker",
            fulfillment_code_hook: json!({"enabled": false}),
            closing: true,
            outcome: Outcome::Served {
                says: &[CLOSING],
                state: FULFILLED,
            },
        },
        Row {
            // The control row, which is what makes the rows above mean anything:
            // the same bot, the same alias and the same absent function, with the
            // hook ENABLED — that turn reaches for the function and is left with
            // none of what it was to decide.
            case: "a hook the intent enables",
            intent: "CheckBalance",
            utterance: "look up my balance",
            fulfillment_code_hook: json!({
                "enabled": true,
                "postFulfillmentStatusSpecification": {
                    "successResponse": response(ON_SUCCESS),
                    "failureResponse": response(ON_FAILURE),
                },
            }),
            closing: false,
            outcome: Outcome::ReachedForTheFunction,
        },
    ]
}

/// The bot every row addresses: one built `en_US` locale declaring [`rows`], a
/// published version of it, and one alias of that version whose `en_US` settings
/// name [`ABSENT_FUNCTION`].
struct Fixture {
    bot_id: String,
    alias_id: String,
}

impl Fixture {
    async fn create(emulator: &Emulator) -> Self {
        let bot_id = emulator.create_bot("DisabledHookBot").await;
        emulator.create_locale(&bot_id, LOCALE).await;

        let intents = format!("/bots/{bot_id}/botversions/{DRAFT}/botlocales/{LOCALE}/intents");
        for row in rows() {
            // Each intent declares no slot, so a matching turn has nothing left
            // to elicit and reaches the point of fulfilment in ONE turn.
            let mut body = json!({
                "intentName": row.intent,
                "sampleUtterances": [{"utterance": row.utterance}],
                "fulfillmentCodeHook": row.fulfillment_code_hook,
            });
            if row.closing {
                body["intentClosingSetting"] = json!({"closingResponse": response(CLOSING)});
            }
            let reply = emulator
                .send_control_plane("PUT", &intents, Some(body))
                .await;
            assert_eq!(
                reply.status,
                200,
                "setup CreateIntent {}: expected 200, got {} {:?}",
                row.intent,
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
        }

        emulator.build_locale(&bot_id, LOCALE).await;
        let bot_version = emulator.create_bot_version(&bot_id, &[LOCALE]).await;
        let alias_id = create_alias(
            emulator,
            &bot_id,
            "hooked",
            &bot_version,
            Some(ABSENT_FUNCTION),
        )
        .await;
        Self { bot_id, alias_id }
    }

    fn session_path(&self, session_id: &str) -> String {
        format!(
            "/bots/{}/botAliases/{}/botLocales/{LOCALE}/sessions/{session_id}",
            self.bot_id, self.alias_id
        )
    }
}

/// Which encoding carried the turn. Both are "sends user input to Amazon Lex V2",
/// so both reach the same fulfilment leg.
#[derive(Debug, Clone, Copy)]
enum Encoding {
    Text,
    Utterance,
}

impl Encoding {
    fn name(self) -> &'static str {
        match self {
            Self::Text => "RecognizeText",
            Self::Utterance => "RecognizeUtterance",
        }
    }

    /// Say `utterance` to the session at `path`.
    async fn say(self, emulator: &Emulator, path: &str, utterance: &str) -> Reply {
        match self {
            Self::Text => {
                emulator
                    .send("POST", &format!("{path}/text"), Some(json!({"text": utterance})))
                    .await
            }
            Self::Utterance => {
                emulator
                    .send_raw(
                        "POST",
                        &format!("{path}/utterance"),
                        Bytes::from(utterance.to_string()),
                        TEXT_REQUEST_CONTENT_TYPE,
                        &[],
                    )
                    .await
            }
        }
    }

    /// The turn a SERVED reply reports, in the one shape `RecognizeText` answers
    /// with: the two encodings carry the same members, one in the JSON body and
    /// one on the structured `x-amz-lex-*` headers, and a member a turn has
    /// nothing to report for is absent either way.
    fn turn(self, reply: &Reply) -> Value {
        match self {
            Self::Text => reply.json(),
            Self::Utterance => json!({
                "messages": reply
                    .lex_header("x-amz-lex-messages")
                    .unwrap_or_else(|| json!([])),
                "sessionState": reply
                    .lex_header("x-amz-lex-session-state")
                    .unwrap_or_else(|| json!({})),
            }),
        }
    }
}

/// RULE: a fulfilment code hook either flag turned off invokes NO function,
/// whatever the addressed alias names — and what such a turn says is the two flags
/// apart: the fulfilment an intent that enables no function left undone is the
/// successful one, so the response it authored for success plays, while a hook
/// marked not active is in use for nothing and sends none of its specification. The
/// intent's closing response follows either way, and the dialog closes.
#[tokio::test]
async fn a_disabled_fulfilment_hook_skips_the_function_and_says_what_its_flags_allow() {
    let emulator = Emulator::new();
    let fixture = Fixture::create(&emulator).await;

    for encoding in [Encoding::Text, Encoding::Utterance] {
        for row in rows() {
            let case = format!("{} on {}", row.case, encoding.name());
            let path = fixture.session_path(&format!("{}-{}", row.intent, encoding.name()));
            let reply = encoding.say(&emulator, &path, row.utterance).await;

            match row.outcome {
                Outcome::Served { says, state } => {
                    assert_eq!(
                        reply.status,
                        200,
                        "case {case:?}: expected the turn to be served by the bot alone, got {} \
                         {:?}",
                        reply.status,
                        String::from_utf8_lossy(&reply.body)
                    );
                    let turn = encoding.turn(&reply);
                    assert_eq!(
                        (
                            at(&turn, "/sessionState/intent/name").as_deref(),
                            at(&turn, "/sessionState/intent/state").as_deref(),
                            at(&turn, "/sessionState/dialogAction/type").as_deref(),
                        ),
                        (Some(row.intent), Some(state), Some(CLOSE)),
                        "case {case:?}: the dialog the turn reports, got {turn:?}"
                    );
                    let said = messages(&turn);
                    let owed: Vec<String> = says.iter().map(|text| (*text).to_string()).collect();
                    assert_eq!(
                        said, owed,
                        "case {case:?}: expected the turn to say {says:?}, got {said:?}"
                    );
                }
                Outcome::ReachedForTheFunction => {
                    assert_eq!(
                        reply.status,
                        424,
                        "case {case:?}: expected the turn to reach for the function the alias \
                         names, got {} {:?}",
                        reply.status,
                        String::from_utf8_lossy(&reply.body)
                    );
                    let error_type = reply.error_type();
                    assert!(
                        error_type.ends_with("DependencyFailedException"),
                        "case {case:?}: expected DependencyFailedException, got {error_type:?}"
                    );
                    let message = reply.error_message();
                    assert!(
                        message.contains(ABSENT_FUNCTION),
                        "case {case:?}: expected the refusal to name the function the alias \
                         named, got {message:?}"
                    );
                }
            }
        }
    }
}

/// RULE, on the THIRD encoding of a turn: a conversation held over the
/// bidirectional stream takes the same turn, so an intent whose fulfilment hook is
/// turned off plays there exactly what the two recognitions play — the response
/// authored for the successful end a fulfilment nothing ran came to where the hook
/// is still in use, nothing where `active` switched the hook off, and the intent's
/// own closing response after either, with the dialog closed.
///
/// The row whose hook is ENABLED is not among these: a turn of this stream takes
/// no code-hook pass at all, so there is no function for it to reach for, and
/// what such a turn owes is not what this rule decides.
#[tokio::test]
async fn a_streamed_turn_plays_the_same_response_for_a_disabled_fulfilment_hook() {
    let emulator = Emulator::new();
    let fixture = Fixture::create(&emulator).await;

    for row in rows() {
        let Outcome::Served { says, state } = row.outcome else {
            continue;
        };
        let case = format!("{} on StartConversation", row.case);
        let path = format!(
            "{}/conversation",
            fixture.session_path(&format!("{}-stream", row.intent))
        );
        // One conversation: the configuration event the stream opens with, then
        // the one utterance that matches this row's intent.
        let body = stream(&[configuration(json!({})), text_input(row.utterance)]);
        let reply = converse(&emulator, &path, None, body).await;
        let frames = served(&case, &reply);

        let result = frames
            .iter()
            .find(|frame| frame.event_type == INTENT_RESULT_EVENT)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the turn reports an {INTENT_RESULT_EVENT}, got {frames:?}")
            });
        let reported = result.json(&case);
        assert_eq!(
            (
                at(&reported, "/sessionState/intent/name").as_deref(),
                at(&reported, "/sessionState/intent/state").as_deref(),
                at(&reported, "/sessionState/dialogAction/type").as_deref(),
            ),
            (Some(row.intent), Some(state), Some(CLOSE)),
            "case {case:?}: the dialog the turn reports, got {reported:?}"
        );

        // "The event sent from Amazon Lex V2 to your application with text to
        // present to the user": what the bot says travels in these frames, and a
        // turn with nothing to say sends none of them.
        let said: Vec<String> = frames
            .iter()
            .filter(|frame| frame.event_type == TEXT_RESPONSE_EVENT)
            .flat_map(|frame| message_contents(&case, frame))
            .collect();
        let owed: Vec<String> = says.iter().map(|text| (*text).to_string()).collect();
        assert_eq!(
            said, owed,
            "case {case:?}: expected the turn to say {says:?}, got {said:?}"
        );

        // And what the stream said is what the SESSION holds: "a list of messages
        // that were last sent to the user" is read back by a later caller.
        let read = emulator
            .send("GET", &fixture.session_path(&format!("{}-stream", row.intent)), None)
            .await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected the session the conversation left to be readable, got {} \
             {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let session = read.json();
        let stored = messages(&session);
        assert_eq!(
            stored, owed,
            "case {case:?}: expected GetSession to report {says:?}, got {stored:?}"
        );
    }
}
