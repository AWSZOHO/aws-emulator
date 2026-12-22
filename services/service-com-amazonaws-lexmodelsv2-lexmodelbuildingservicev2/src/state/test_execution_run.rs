// SPDX-License-Identifier: CC0-1.0

//! RUNNING a test set against the bot a test execution targets.
//!
//! `StartTestExecution` "start[s] test set execution", and what an execution DOES is take the
//! turns of its test set against the target bot: a user turn is an utterance the bot has to
//! interpret, and what the bot made of it is compared with the output the test set expects of
//! it. That interpretation is not this control plane's to make — it is the Amazon Lex V2
//! RUNTIME's, the service a client talks to a bot through — so every user turn of a run is
//! taken by asking that service, over the in-process transport the framework hands this crate
//! ([`smithy_server_runtime::OperationContext::callback`]): nothing is dialled, no connection
//! is opened, and what a turn's result reports is what that service answered.
//!
//! The run therefore produces, per turn of the set, one modelled `UtteranceLevelTestResultItem`
//! ([`super::TestExecution::results`]): the input the set carried, the output it expected, the
//! output the bot gave, and whether the two matched — the intent, the slot values and the two
//! together ([`super::TEST_RESULT_MATCHED`]). A turn the runtime refused carries the refusal it
//! answered with instead, as the modelled `ExecutionErrorDetails`.
//!
//! It runs as a TASK of this process, not inside the start: the start answers HTTP 202 with the
//! execution it recorded, which is what a client polling `DescribeTestExecution` for the
//! outcome observes, so the rest of the run is carried past that answer and reports where it
//! got to by moving the stored execution's status.
//!
//! BOUNDED in both directions a caller's test set can grow the work: the turns are taken ONE
//! at a time, in the order the set lays them out, so a run never has more than one turn in
//! flight; and the whole run is held to [`TEST_EXECUTION_RUN_CEILING`] of wall clock, past
//! which it stops and the execution reports the failure of a run that did not get through its
//! set. The turns one run holds are the set's own, which an import already bounds, and how many
//! runs can be in flight is bounded by the executions one account may start
//! ([`super::TEST_EXECUTIONS_RUNNING_QUOTA`]). Nothing of a caller's own text becomes an
//! address: the conversation a turn belongs to is addressed by the INDEX this run gives it, not
//! by the identifier the imported file carried, and the endpoint the client is configured for is
//! built from the Region alone.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use crate::ops::types::{
    AgentTurnResult, BotAliasTestExecutionTarget, ExecutionErrorDetails, TestSetTurnRecord,
    TestSetTurnResult, UserTurnIntentOutput, UserTurnOutputSpecification, UserTurnResult,
    UserTurnSlotOutput, UtteranceLevelTestResultItem,
};

/// How long one run of a test set may take.
///
/// A CHOSEN bound, and the one that keeps the LENGTH of a caller's test set off this process's
/// back: the set holds up to `super::MAX_TEST_SET_RECORDS` turns, so without it the work one
/// start costs would be the caller's choice. A run past it stops where it got to and the
/// execution reports why, rather than taking turns for as long as the set has them.
pub const TEST_EXECUTION_RUN_CEILING: Duration = Duration::from_secs(60);

/// The reason an execution reports when its run was stopped by [`TEST_EXECUTION_RUN_CEILING`].
///
/// `DescribeTestExecution` documents `failureReasons` as the "reasons for the failure of the
/// test set execution", and this is the sentence for the one way this emulator stops a run: it
/// names the bound and the number of turns that were taken under it, both of which come from
/// the run itself.
#[must_use]
pub fn run_ceiling_reason(turns_taken: usize) -> String {
    format!(
        "The test set execution was stopped after {} seconds, with {turns_taken} turns taken. \
         Run a smaller test set.",
        TEST_EXECUTION_RUN_CEILING.as_secs()
    )
}

/// The Amazon Lex V2 runtime client a run takes its turns through.
///
/// The transport is this emulator's own, in process, so every turn is served by the Amazon Lex
/// V2 runtime this emulator mounts and no connection is opened; the credentials are the ones
/// the callback hands over, which sign these calls and are never reported or logged. The
/// Region only selects the endpoint the client is configured for — the transport serves it in
/// process whatever that label says — and is the one the START was signed for, since that is
/// the Region the execution is being run in.
#[must_use]
pub fn runtime_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_lexruntimev2::Client {
    let config = ::aws_sdk_lexruntimev2::Config::builder()
        .behavior_version(::aws_sdk_lexruntimev2::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_lexruntimev2::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://runtime-v2-lex.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or watch for a
        // stalled stream, and each of those would need a sleep implementation this client is
        // not given.
        .retry_config(::aws_sdk_lexruntimev2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_lexruntimev2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_lexruntimev2::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_lexruntimev2::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_lexruntimev2::Client::from_conf(config)
}

/// Take every turn of `records` against `target` and report what each came to on the stored
/// execution `test_execution_id`.
///
/// The execution moves to [`super::TEST_EXECUTION_STATUS_IN_PROGRESS`] as the first turn is
/// taken and to [`super::TEST_EXECUTION_STATUS_COMPLETED`] once the last one has been, or to
/// [`super::TEST_EXECUTION_STATUS_FAILED`] when the run was stopped by
/// [`TEST_EXECUTION_RUN_CEILING`]. Nothing else writes those statuses.
///
/// Holds NO state guard across a turn: each turn awaits the runtime, and the store is locked
/// only to write what that turn came to.
pub async fn run_test_execution(
    state: ::engine::ServiceState<super::ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State>,
    client: ::aws_sdk_lexruntimev2::Client,
    test_execution_id: String,
    target: BotAliasTestExecutionTarget,
    records: Vec<TestSetTurnRecord>,
) {
    report(
        &state,
        &test_execution_id,
        super::TEST_EXECUTION_STATUS_IN_PROGRESS,
        Vec::new(),
    );

    let deadline = Instant::now() + TEST_EXECUTION_RUN_CEILING;
    // The conversation each turn belongs to, numbered in the order the set first names it:
    // the turns of one conversation are taken in ONE session of the runtime, which is what
    // makes a multi-turn conversation a conversation rather than a series of first utterances.
    let mut conversations: HashMap<String, usize> = HashMap::new();
    // The next session number to hand out. A turn the file puts in NO conversation is a
    // conversation of its own, so it takes a number of its own rather than sharing one with a
    // named conversation: nothing of one turn's dialog may reach a turn the set states
    // separately.
    let mut next_conversation = 0_usize;
    // What the bot last said inside each conversation, which is what an agent turn of that
    // conversation is comparing its expected prompt against.
    let mut last_prompt: HashMap<usize, String> = HashMap::new();

    for (taken, record) in records.into_iter().enumerate() {
        if Instant::now() >= deadline {
            report(
                &state,
                &test_execution_id,
                super::TEST_EXECUTION_STATUS_FAILED,
                vec![run_ceiling_reason(taken)],
            );
            return;
        }
        let conversation = match record.conversation_id.as_ref() {
            Some(id) => *conversations.entry(id.clone()).or_insert_with(|| {
                let numbered = next_conversation;
                next_conversation += 1;
                numbered
            }),
            None => {
                let numbered = next_conversation;
                next_conversation += 1;
                numbered
            }
        };
        let session_id = session_id(&test_execution_id, conversation);

        let turn_result = if let Some(agent) = &record.turn_specification.agent_turn {
            // An agent turn is the bot's own prompt, which the bot gave in answer to the turn
            // before it: there is nothing to ask the runtime for, and the prompt the opening
            // turn of a conversation is compared against is the one no answer has carried yet.
            TestSetTurnResult {
                agent: Some(AgentTurnResult {
                    expected_agent_prompt: agent.agent_prompt.clone(),
                    actual_agent_prompt: last_prompt.get(&conversation).cloned(),
                    error_details: None,
                    actual_elicited_slot: None,
                    actual_intent: None,
                }),
                user: None,
            }
        } else if let Some(user) = &record.turn_specification.user_turn {
            let utterance = user
                .input
                .utterance_input
                .text_input
                .clone()
                .unwrap_or_default();
            let taken_turn = take_user_turn(&client, &target, &session_id, &utterance).await;
            if let Some(prompt) = taken_turn.prompt {
                last_prompt.insert(conversation, prompt);
            }
            TestSetTurnResult {
                agent: None,
                user: Some(compared(user, taken_turn.answered, &utterance)),
            }
        } else {
            // A turn that is neither the agent's nor the user's states nothing to take, so
            // there is nothing for the run to compare.
            TestSetTurnResult::default()
        };

        push_result(
            &state,
            &test_execution_id,
            UtteranceLevelTestResultItem {
                record_number: record.record_number,
                conversation_id: record.conversation_id.clone(),
                turn_result,
            },
        );
    }

    report(
        &state,
        &test_execution_id,
        super::TEST_EXECUTION_STATUS_COMPLETED,
        Vec::new(),
    );
}

/// The runtime session the turns of conversation `conversation` of this execution are taken in.
///
/// Built from the execution's own id and the INDEX the run gave the conversation, so it
/// satisfies the runtime's own `SessionId` shape (`@length(2, 100)`,
/// `@pattern(^[0-9a-zA-Z._:-]+$)`) whatever identifier the imported file carried — none of that
/// caller text reaches the address.
fn session_id(test_execution_id: &str, conversation: usize) -> String {
    format!("{test_execution_id}.c{conversation}")
}

/// What asking the runtime for one user turn came to: the output the bot gave, and the prompt
/// it answered with for the agent turn that may follow.
struct TakenTurn {
    answered: Result<BotOutput, ExecutionErrorDetails>,
    prompt: Option<String>,
}

/// What the bot made of one utterance: the intent it resolved to and the slot values it filled.
#[derive(Default)]
struct BotOutput {
    intent: String,
    slots: HashMap<String, UserTurnSlotOutput>,
}

/// Take one user turn: hand the utterance to the Amazon Lex V2 runtime in `session_id` and read
/// back what the bot made of it.
async fn take_user_turn(
    client: &::aws_sdk_lexruntimev2::Client,
    target: &BotAliasTestExecutionTarget,
    session_id: &str,
    utterance: &str,
) -> TakenTurn {
    let answer = client
        .recognize_text()
        .bot_id(&target.bot_id)
        .bot_alias_id(&target.bot_alias_id)
        .locale_id(&target.locale_id)
        .session_id(session_id)
        .text(utterance)
        .send()
        .await;
    let answer = match answer {
        Ok(answer) => answer,
        Err(error) => {
            return TakenTurn {
                answered: Err(refusal_details(&error)),
                prompt: None,
            }
        }
    };

    // The prompt the bot answered with, which is what the agent turn after this one is
    // compared against: the first message of the answer, as a conversation reads it.
    let prompt = answer
        .messages()
        .iter()
        .find_map(|message| message.content())
        .map(str::to_string);
    // The intent the turn RESOLVED TO: the interpretation the runtime put first, which is the
    // one it determined the utterance meant, and otherwise the intent the session is on.
    let intent = answer
        .interpretations()
        .iter()
        .find_map(::aws_sdk_lexruntimev2::types::Interpretation::intent)
        .or_else(|| {
            answer
                .session_state()
                .and_then(::aws_sdk_lexruntimev2::types::SessionState::intent)
        });
    let output = intent.map(|intent| BotOutput {
        intent: intent.name().to_string(),
        slots: intent
            .slots()
            .iter()
            .flat_map(|slots| slots.iter())
            .filter_map(|(name, slot)| slot_output(slot).map(|output| (name.clone(), output)))
            .collect(),
    });
    TakenTurn {
        answered: Ok(output.unwrap_or_default()),
        prompt,
    }
}

/// How deeply one slot value may nest inside another: a composite slot's own sub-slots, and
/// the sub-slots of those.
///
/// A CHOSEN bound, and the one that keeps a nesting a caller chose off this process's STACK:
/// both the value the bot filled a slot with and the value the test set expects of it are
/// self-referential modelled shapes (`UserTurnSlotOutput`, and the runtime's own `Slot`), so
/// without it the depth either side nests would decide how deep this walk recurses — and a
/// stack this deep is not an error a run could report. Amazon Lex V2 nests a composite slot's
/// sub-slots one level, so this is several times the nesting a bot can be authored with: a
/// value nested past it is reported no further, and an EXPECTATION nested past it is a value
/// no slot can hold and so matches nothing.
const MAX_SLOT_NESTING: usize = 4;

/// One filled slot as a turn's result reports it: the value the bot determined for it, and the
/// values of its own sub-slots. A slot the bot filled with nothing at all is not a value.
fn slot_output(slot: &::aws_sdk_lexruntimev2::types::Slot) -> Option<UserTurnSlotOutput> {
    slot_output_within(slot, MAX_SLOT_NESTING)
}

/// [`slot_output`] with the nesting it may still descend, which is what bounds the walk.
fn slot_output_within(
    slot: &::aws_sdk_lexruntimev2::types::Slot,
    depth: usize,
) -> Option<UserTurnSlotOutput> {
    let value = slot
        .value()
        // `Value$interpretedValue` is "the value that Amazon Lex V2 determines for the slot",
        // which is the reading a result compares; the model requires it of a filled value.
        .map(|value| value.interpreted_value().to_string())
        .filter(|value| !value.is_empty());
    // At the bound the value itself is still reported; what it holds BELOW is not, because
    // reading it would descend further than one slot value may nest.
    let (values, sub_slots) = match depth.checked_sub(1) {
        None => (Vec::new(), HashMap::new()),
        Some(below) => (
            slot.values()
                .iter()
                .filter_map(|value| slot_output_within(value, below))
                .collect(),
            slot.sub_slots()
                .iter()
                .flat_map(|sub| sub.iter())
                .filter_map(|(name, sub)| {
                    slot_output_within(sub, below).map(|output| (name.clone(), output))
                })
                .collect(),
        ),
    };
    if value.is_none() && values.is_empty() && sub_slots.is_empty() {
        return None;
    }
    Some(UserTurnSlotOutput {
        value,
        values: (!values.is_empty()).then_some(values),
        sub_slots: (!sub_slots.is_empty()).then_some(sub_slots),
    })
}

/// How the runtime refused a turn, as the modelled `ExecutionErrorDetails` the turn's result
/// carries: the error code and the message that service answered, so the result states what
/// happened rather than that something did.
fn refusal_details<E, R>(error: &::aws_smithy_runtime_api::client::result::SdkError<E, R>) -> ExecutionErrorDetails
where
    ::aws_smithy_runtime_api::client::result::SdkError<E, R>:
        ::aws_smithy_types::error::metadata::ProvideErrorMetadata,
{
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
    ExecutionErrorDetails {
        error_code: error.code().unwrap_or("InternalServerException").to_string(),
        error_message: error
            .message()
            .map_or_else(|| "the turn could not be taken".to_string(), str::to_string),
    }
}

/// One user turn's result: what the set expected, what the bot gave, and whether the two
/// matched.
///
/// The intent matches when the bot resolved to the intent the set names. The slots match when
/// every slot value the set expects is the value the bot filled that slot with, compared
/// ignoring surrounding space and letter case — a slot's value is what the bot RESOLVED, so a
/// reading that differs only in how it was typed is the same value. A turn that expects no slot
/// value has none to compare, so its slots match. The two together are the end-to-end result,
/// and a turn the runtime refused has no actual output to compare at all.
fn compared(
    user: &crate::ops::types::UserTurnSpecification,
    answered: Result<BotOutput, ExecutionErrorDetails>,
    utterance: &str,
) -> UserTurnResult {
    let expected = user.expected.clone();
    match answered {
        Err(error_details) => UserTurnResult {
            input: user.input.clone(),
            expected_output: expected,
            actual_output: None,
            error_details: Some(error_details),
            end_to_end_result: Some(super::TEST_RESULT_EXECUTION_ERROR.to_string()),
            intent_match_result: Some(super::TEST_RESULT_EXECUTION_ERROR.to_string()),
            slot_match_result: Some(super::TEST_RESULT_EXECUTION_ERROR.to_string()),
            speech_transcription_result: None,
            conversation_level_result: None,
        },
        Ok(output) => {
            let intent_matched = output.intent == expected.intent.name;
            let slots_matched = expected
                .intent
                .slots
                .iter()
                .flat_map(|slots| slots.iter())
                .all(|(name, slot)| slot_matches(slot, output.slots.get(name)));
            UserTurnResult {
                input: user.input.clone(),
                expected_output: expected,
                actual_output: Some(UserTurnOutputSpecification {
                    intent: UserTurnIntentOutput {
                        name: output.intent,
                        slots: (!output.slots.is_empty()).then_some(output.slots),
                    },
                    active_contexts: None,
                    // "The transcript that is output for the user turn by the test execution":
                    // the turn was taken as TEXT, so what the bot heard is that text.
                    transcript: (!utterance.is_empty()).then(|| utterance.to_string()),
                }),
                error_details: None,
                end_to_end_result: Some(
                    match_status(intent_matched && slots_matched).to_string(),
                ),
                intent_match_result: Some(match_status(intent_matched).to_string()),
                slot_match_result: Some(match_status(slots_matched).to_string()),
                // Nothing was transcribed: a text turn carries no speech to transcribe.
                speech_transcription_result: None,
                conversation_level_result: None,
            }
        }
    }
}

/// Does the slot value the bot filled in carry what the test set expected of it?
///
/// The comparison one SLOT of a turn is graded by, which is also what the per-slot views of an
/// execution's results report ([`super::test_execution_results`]): a slot is read the same way
/// there as it was when the turn was taken.
#[must_use]
pub fn slot_matches(expected: &UserTurnSlotOutput, actual: Option<&UserTurnSlotOutput>) -> bool {
    slot_matches_within(expected, actual, MAX_SLOT_NESTING)
}

/// [`slot_matches`] with the nesting it may still descend, which is what bounds the walk: an
/// expectation nested deeper than [`MAX_SLOT_NESTING`] is a value no slot of a bot can hold, so
/// nothing the bot filled in matches it.
fn slot_matches_within(
    expected: &UserTurnSlotOutput,
    actual: Option<&UserTurnSlotOutput>,
    depth: usize,
) -> bool {
    let Some(below) = depth.checked_sub(1) else {
        return false;
    };
    let Some(actual) = actual else {
        // A slot the set expects a value for and the bot filled with nothing does not match;
        // one the set expects nothing of is not compared at all.
        return expected.value.is_none()
            && expected.values.is_none()
            && expected.sub_slots.is_none();
    };
    let value_matches = match (&expected.value, &actual.value) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(expected), Some(actual)) => expected.trim().eq_ignore_ascii_case(actual.trim()),
    };
    let sub_slots_match = expected
        .sub_slots
        .iter()
        .flat_map(|slots| slots.iter())
        .all(|(name, sub)| {
            slot_matches_within(
                sub,
                actual.sub_slots.as_ref().and_then(|slots| slots.get(name)),
                below,
            )
        });
    value_matches && sub_slots_match
}

/// The member of the modelled `TestResultMatchStatus` enum a comparison came to.
fn match_status(matched: bool) -> &'static str {
    if matched {
        super::TEST_RESULT_MATCHED
    } else {
        super::TEST_RESULT_MISMATCHED
    }
}

/// Move the stored execution to `status`. An execution a delete removed while its run was in
/// flight is not re-created: the run writes onto the record it was started for, or onto
/// nothing.
fn report(
    state: &::engine::ServiceState<
        super::ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State,
    >,
    test_execution_id: &str,
    status: &str,
    reasons: Vec<String>,
) {
    if let Some(execution) = state.lock().test_executions.get_mut(test_execution_id) {
        execution.report_status(status, reasons, SystemTime::now());
    }
}

/// Record what one turn came to on the stored execution, under the same rule as [`report`].
fn push_result(
    state: &::engine::ServiceState<
        super::ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State,
    >,
    test_execution_id: &str,
    result: UtteranceLevelTestResultItem,
) {
    if let Some(execution) = state.lock().test_executions.get_mut(test_execution_id) {
        execution.results.push(result);
    }
}

#[cfg(test)]
mod tests {
    //! The COMPARISON one turn's result carries, over a table spanning what the rule
    //! generalises over. The run itself is driven end to end, against the Amazon Lex V2
    //! runtime this emulator mounts, in `tests/all/test_execution_start.rs`.

    use super::*;

    /// A slot value the test set expects, or that the bot filled in.
    fn value(value: &str) -> UserTurnSlotOutput {
        UserTurnSlotOutput {
            value: Some(value.to_string()),
            values: None,
            sub_slots: None,
        }
    }

    /// A composite slot value holding `subs`, each a scalar value.
    fn composite(subs: &[(&str, &str)]) -> UserTurnSlotOutput {
        UserTurnSlotOutput {
            value: None,
            values: None,
            sub_slots: Some(
                subs.iter()
                    .map(|(name, held)| ((*name).to_string(), value(held)))
                    .collect(),
            ),
        }
    }

    /// A slot value nesting `depth` levels of sub-slots under one another, which is how a
    /// caller's own file can grow the comparison's work.
    fn nested(depth: usize) -> UserTurnSlotOutput {
        let mut held = value("leaf");
        for _ in 0..depth {
            held = UserTurnSlotOutput {
                value: None,
                values: None,
                sub_slots: Some([("Under".to_string(), held)].into_iter().collect()),
            };
        }
        held
    }

    /// RULE: the slot value a test set expects matches the value the bot filled the slot with
    /// when the two read the same ignoring surrounding space and letter case; a slot the set
    /// expects a value for and the bot did not fill does not match, and a slot the set expects
    /// nothing of is not compared.
    #[test]
    fn a_slot_matches_the_value_the_bot_filled_it_with() {
        // Rows differ along what the rule generalises over: whether the bot filled the slot at
        // all, how the two readings differ (not at all, in case, in surrounding space, in the
        // value itself), and the shape of the value (a scalar, a composite one, and one nested
        // deeper than a slot value may nest).
        let rows: [(&str, UserTurnSlotOutput, Option<UserTurnSlotOutput>, bool); 13] = [
            ("the same value", value("roses"), Some(value("roses")), true),
            (
                "the same value in another case",
                value("Roses"),
                Some(value("roses")),
                true,
            ),
            (
                "the same value with surrounding space",
                value(" roses "),
                Some(value("roses")),
                true,
            ),
            (
                "another value",
                value("roses"),
                Some(value("tulips")),
                false,
            ),
            (
                "a value the bot filled with nothing",
                value("roses"),
                Some(UserTurnSlotOutput::default()),
                false,
            ),
            ("a slot the bot did not fill", value("roses"), None, false),
            (
                "a slot the set expects nothing of",
                UserTurnSlotOutput::default(),
                None,
                true,
            ),
            (
                "a slot the set expects nothing of, which the bot filled",
                UserTurnSlotOutput::default(),
                Some(value("roses")),
                true,
            ),
            (
                "a composite value whose sub-slots agree",
                composite(&[("Street", "Main"), ("City", "Seattle")]),
                Some(composite(&[("Street", "main"), ("City", "Seattle")])),
                true,
            ),
            (
                "a composite value whose sub-slot differs",
                composite(&[("Street", "Main"), ("City", "Seattle")]),
                Some(composite(&[("Street", "Main"), ("City", "Boston")])),
                false,
            ),
            (
                "a value nested as deeply as a slot value may nest",
                nested(MAX_SLOT_NESTING - 1),
                Some(nested(MAX_SLOT_NESTING - 1)),
                true,
            ),
            (
                "an expectation nested one level past that bound",
                nested(MAX_SLOT_NESTING),
                Some(nested(MAX_SLOT_NESTING)),
                false,
            ),
            (
                "an expectation nested far past that bound",
                nested(MAX_SLOT_NESTING * 8),
                Some(nested(MAX_SLOT_NESTING * 8)),
                false,
            ),
        ];

        for (case, expected, actual, matches) in rows {
            let read = slot_matches(&expected, actual.as_ref());
            assert_eq!(
                read, matches,
                "case {case:?}: expected the comparison to be {matches}, got {read} for \
                 {expected:?} against {actual:?}"
            );
        }
    }

    /// RULE: a comparison answers the member of the modelled `TestResultMatchStatus` enum it
    /// came to, and the session a conversation's turns are taken in is addressed by this
    /// emulator's own identifiers alone.
    #[test]
    fn a_comparison_and_a_session_carry_only_this_services_own_values() {
        assert_eq!(
            (match_status(true), match_status(false)),
            (super::super::TEST_RESULT_MATCHED, super::super::TEST_RESULT_MISMATCHED),
            "a comparison must answer a member of the modelled enum"
        );
        // Rows differ in the conversation's index, including the first and a high one: the
        // session id is built from the execution's own id and that index, so it satisfies the
        // runtime's `SessionId` shape (len 2..100, pattern `^[0-9a-zA-Z._:-]+$`) whatever
        // identifier the imported file carried.
        for conversation in [0_usize, 1, 9, 12_345] {
            let id = session_id("ABCDE12345", conversation);
            assert!(
                (2..=100).contains(&id.len())
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte)),
                "case {conversation}: the session id must satisfy the runtime's own shape, \
                 got {id:?}"
            );
        }
    }
}
