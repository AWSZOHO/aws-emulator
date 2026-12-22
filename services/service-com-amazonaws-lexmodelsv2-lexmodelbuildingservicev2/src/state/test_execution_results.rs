// SPDX-License-Identifier: CC0-1.0

//! GRADING a test set execution: the result items `ListTestExecutionResultItems` serves, each
//! one computed from the turns the run of that execution actually took.
//!
//! The run records one modelled `UtteranceLevelTestResultItem` per turn of the set
//! ([`super::TestExecution::results`]) — what the set expected of the turn, what the bot
//! answered, and whether the two matched. Every other view of a test execution's results is an
//! AGGREGATE of those turns, which is what this module computes: nothing here is stored beside
//! them, so a view is always the turns the run took and never a tally kept alongside them.
//!
//! The turns are grouped into CONVERSATIONS, because that is the unit a result is reported for:
//! the turns the test set put under one `conversationId` are one conversation, and a turn the
//! set put in no conversation is a conversation of its own (the run takes it in a session of its
//! own for the same reason — see [`super::test_execution_run`]). A conversation holding more
//! than one turn is a MULTI-TURN conversation, which is what the `multiTurnConversation` member
//! of the aggregates states.
//!
//! What a group of compared turns comes to is the WORST of them ([`combined`]): a group one turn
//! of which could not be taken reports the modelled `ExecutionError`, one with a turn that did
//! not match reports `Mismatched`, and only a group every turn of which matched reports
//! `Matched`. The model grades the USER turns — a turn's `intentMatchResult`,
//! `slotMatchResult` and `endToEndResult` are the members of a `UserTurnResult`, and the
//! modelled `AgentTurnResult` carries no match status at all — so an agent turn contributes its
//! prompt to the utterance-level view and nothing to a tally.
//!
//! Each aggregate is served in a TOTAL order (by the conversation's first turn, or by intent and
//! slot name), which is what makes the `nextToken` paging of them stable across calls.

use std::collections::{BTreeMap, HashMap};

use super::*;
use crate::ops::types::{
    ConversationLevelIntentClassificationResultItem, ConversationLevelResultDetail,
    ConversationLevelSlotResolutionResultItem, ConversationLevelTestResultItem,
    ConversationLevelTestResults, IntentClassificationTestResultItem,
    IntentClassificationTestResultItemCounts, IntentClassificationTestResults,
    IntentLevelSlotResolutionTestResultItem, IntentLevelSlotResolutionTestResults,
    OverallTestResultItem, OverallTestResults, SlotResolutionTestResultItem,
    SlotResolutionTestResultItemCounts, UserTurnResult, UtteranceLevelTestResultItem,
    UtteranceLevelTestResults,
};

/// Every member of the modelled `TestResultTypeFilter` enum
/// (`smithy_query(query="shape",shape="TestResultTypeFilter")`), which is the view of an
/// execution's results a request asks for. This one is the tally over whole conversations.
pub const TEST_RESULT_TYPE_OVERALL: &str = "OverallTestResults";
/// See [`TEST_RESULT_TYPE_OVERALL`]: one item per conversation of the execution.
pub const TEST_RESULT_TYPE_CONVERSATION_LEVEL: &str = "ConversationLevelTestResults";
/// See [`TEST_RESULT_TYPE_OVERALL`]: the tally per intent the set expected.
pub const TEST_RESULT_TYPE_INTENT_CLASSIFICATION: &str = "IntentClassificationTestResults";
/// See [`TEST_RESULT_TYPE_OVERALL`]: the tally per slot of each intent the set expected.
pub const TEST_RESULT_TYPE_SLOT_RESOLUTION: &str = "SlotResolutionTestResults";
/// See [`TEST_RESULT_TYPE_OVERALL`]: the turns themselves, one item each.
pub const TEST_RESULT_TYPE_UTTERANCE_LEVEL: &str = "UtteranceLevelResults";

/// Every member of the modelled `TestResultMatchStatus` enum
/// ([`TEST_RESULT_MATCHED`], [`TEST_RESULT_MISMATCHED`], [`TEST_RESULT_EXECUTION_ERROR`]),
/// which is what a `TestResultMatchStatusCountMap` is keyed by.
pub const TEST_RESULT_MATCH_STATUSES: [&str; 3] = [
    TEST_RESULT_MATCHED,
    TEST_RESULT_MISMATCHED,
    TEST_RESULT_EXECUTION_ERROR,
];

/// What one tally counted, turn by turn: what each comparison it counts came to, and what
/// transcribing the turn each of those was taken in came to.
#[derive(Default)]
struct Tally<'a> {
    compared: Vec<&'a str>,
    transcribed: Vec<&'a str>,
}

/// The tallies of one view, keyed by the intent the set expected and whether the conversation
/// the turn was taken in holds more than one turn.
type IntentTallies<'a> = BTreeMap<(&'a str, bool), Tally<'a>>;

/// The same, keyed by the slot of that intent as well.
type SlotTallies<'a> = BTreeMap<(&'a str, bool), BTreeMap<&'a str, Tally<'a>>>;

/// One conversation of an execution: the turns the test set put under one `conversationId`,
/// in the order the run took them.
struct Conversation<'a> {
    /// The conversation the set named, or `None` for a turn the set put in no conversation —
    /// which is a conversation of its own, but not one the modelled `conversationId` can be
    /// stated for.
    id: Option<&'a str>,
    turns: Vec<&'a UtteranceLevelTestResultItem>,
}

impl<'a> Conversation<'a> {
    /// Does this conversation hold more than one turn? That is what the modelled
    /// `multiTurnConversation` member states ("Indicates whether the conversation contains
    /// multiple turns or not").
    fn multi_turn(&self) -> bool {
        self.turns.len() > 1
    }

    /// The results of the turns the model grades: the USER turns, the only ones carrying a
    /// match status at all.
    fn user_turns(&self) -> impl Iterator<Item = &'a UserTurnResult> + '_ {
        self.turns
            .iter()
            .filter_map(|turn| turn.turn_result.user.as_ref())
    }

    /// What the whole conversation came to end to end, or `None` for one holding no graded
    /// turn at all.
    fn end_to_end_result(&self) -> Option<&'static str> {
        combined(
            self.user_turns()
                .filter_map(|user| user.end_to_end_result.as_deref()),
        )
    }

    /// What transcribing the conversation came to, or `None` where nothing was transcribed —
    /// a turn taken as text carries no speech transcription result.
    fn speech_transcription_result(&self) -> Option<&'static str> {
        combined(
            self.user_turns()
                .filter_map(|user| user.speech_transcription_result.as_deref()),
        )
    }

    /// The conversation-level detail a turn of a multi-turn conversation carries.
    fn result_detail(&self) -> Option<ConversationLevelResultDetail> {
        Some(ConversationLevelResultDetail {
            end_to_end_result: self.end_to_end_result()?.to_string(),
            speech_transcription_result: self
                .speech_transcription_result()
                .map(str::to_string),
        })
    }
}

/// The conversations `results` holds, in the order the run first took a turn of each.
fn conversations(results: &[UtteranceLevelTestResultItem]) -> Vec<Conversation<'_>> {
    let mut conversations: Vec<Conversation<'_>> = Vec::new();
    let mut named: HashMap<&str, usize> = HashMap::new();
    for item in results {
        match item.conversation_id.as_deref() {
            Some(id) => match named.get(id) {
                Some(&at) => conversations[at].turns.push(item),
                None => {
                    named.insert(id, conversations.len());
                    conversations.push(Conversation {
                        id: Some(id),
                        turns: vec![item],
                    });
                }
            },
            None => conversations.push(Conversation {
                id: None,
                turns: vec![item],
            }),
        }
    }
    conversations
}

/// What a group of compared turns comes to: the worst status any of them came to, and `None`
/// for a group with nothing compared in it.
///
/// A group one turn of which could not be taken at all reports [`TEST_RESULT_EXECUTION_ERROR`],
/// one holding a turn that did not match reports [`TEST_RESULT_MISMATCHED`], and only a group
/// every turn of which matched reports [`TEST_RESULT_MATCHED`].
fn combined<'a>(statuses: impl Iterator<Item = &'a str>) -> Option<&'static str> {
    let mut compared = false;
    let mut errored = false;
    let mut mismatched = false;
    for status in statuses {
        compared = true;
        if status == TEST_RESULT_EXECUTION_ERROR {
            errored = true;
        } else if status != TEST_RESULT_MATCHED {
            mismatched = true;
        }
    }
    if !compared {
        return None;
    }
    Some(if errored {
        TEST_RESULT_EXECUTION_ERROR
    } else if mismatched {
        TEST_RESULT_MISMATCHED
    } else {
        TEST_RESULT_MATCHED
    })
}

/// A modelled `TestResultMatchStatusCountMap` over `statuses`: how many of them came to each
/// status.
///
/// A status none of them came to is no entry of the map: the map counts what the comparison
/// CAME TO, so a status nothing came to is counted by nothing rather than by a zero.
fn status_counts<'a>(statuses: impl Iterator<Item = &'a str>) -> HashMap<String, i32> {
    let mut counts: HashMap<String, i32> = HashMap::new();
    for status in statuses {
        *counts.entry(status.to_string()).or_insert(0) += 1;
    }
    counts
}

/// How many results a tally counted, as the modelled `Count` member states it.
fn counted(results: usize) -> i32 {
    i32::try_from(results).unwrap_or(i32::MAX)
}

/// What comparing each slot the set expected of one user turn came to, by slot name.
///
/// A slot is compared the way the run compares one ([`super::slot_matches`]), so the value a
/// bot resolved is read the same here as it was when the turn was taken; a turn the runtime
/// refused has no actual output at all, so every slot of it reports
/// [`TEST_RESULT_EXECUTION_ERROR`].
fn slot_results(user: &UserTurnResult) -> Vec<(&str, &'static str)> {
    let actual = user
        .actual_output
        .as_ref()
        .and_then(|output| output.intent.slots.as_ref());
    user.expected_output
        .intent
        .slots
        .iter()
        .flat_map(|slots| slots.iter())
        .map(|(name, expected)| {
            let status = if user.error_details.is_some() {
                TEST_RESULT_EXECUTION_ERROR
            } else if slot_matches(expected, actual.and_then(|slots| slots.get(name))) {
                TEST_RESULT_MATCHED
            } else {
                TEST_RESULT_MISMATCHED
            };
            (name.as_str(), status)
        })
        .collect()
}

/// The OVERALL results of an execution: one item per kind of conversation the execution holds,
/// single-turn first, counting the conversations themselves.
#[must_use]
pub fn overall_test_results(results: &[UtteranceLevelTestResultItem]) -> OverallTestResults {
    let conversations = conversations(results);
    let mut items = Vec::new();
    for multi_turn in [false, true] {
        let of_kind = || {
            conversations
                .iter()
                .filter(move |conversation| conversation.multi_turn() == multi_turn)
        };
        let graded: Vec<&'static str> = of_kind()
            .filter_map(Conversation::end_to_end_result)
            .collect();
        // A kind of conversation the execution holds none of is no row of the tally: an item
        // counting nothing states nothing.
        if graded.is_empty() {
            continue;
        }
        let transcribed: Vec<&'static str> = of_kind()
            .filter_map(Conversation::speech_transcription_result)
            .collect();
        items.push(OverallTestResultItem {
            multi_turn_conversation: multi_turn,
            total_result_count: counted(graded.len()),
            speech_transcription_result_counts: (!transcribed.is_empty())
                .then(|| status_counts(transcribed.iter().copied())),
            end_to_end_result_counts: status_counts(graded.iter().copied()),
        });
    }
    OverallTestResults { items }
}

/// The CONVERSATION-level results of an execution: one item per conversation the test set
/// named, in the order the run first took a turn of each.
///
/// `end_to_end_filter` is the modelled `conversationLevelTestResultsFilterBy.endToEndResult`,
/// "the selection of matched or mismatched end-to-end status to filter test set results data at
/// the conversation level": a conversation that came to anything else is left out.
#[must_use]
pub fn conversation_level_test_results(
    results: &[UtteranceLevelTestResultItem],
    end_to_end_filter: Option<&str>,
) -> ConversationLevelTestResults {
    let items = conversations(results)
        .into_iter()
        .filter_map(|conversation| {
            // The modelled `conversationId` is required of an item, so a turn the set put in
            // no conversation is reported by the utterance-level view alone.
            let id = conversation.id?;
            let end_to_end = conversation.end_to_end_result()?;
            if end_to_end_filter.is_some_and(|wanted| wanted != end_to_end) {
                return None;
            }
            // One entry per intent the conversation expected, and one per slot of each, so a
            // conversation that expected the same intent twice is one entry stating what the
            // two together came to.
            let mut intents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
            let mut slots: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
            for user in conversation.user_turns() {
                let intent = user.expected_output.intent.name.as_str();
                if let Some(matched) = user.intent_match_result.as_deref() {
                    intents.entry(intent).or_default().push(matched);
                }
                for (slot, status) in slot_results(user) {
                    slots.entry((intent, slot)).or_default().push(status);
                }
            }
            Some(ConversationLevelTestResultItem {
                conversation_id: id.to_string(),
                end_to_end_result: end_to_end.to_string(),
                speech_transcription_result: conversation
                    .speech_transcription_result()
                    .map(str::to_string),
                intent_classification_results: intents
                    .into_iter()
                    .filter_map(|(intent, statuses)| {
                        Some(ConversationLevelIntentClassificationResultItem {
                            intent_name: intent.to_string(),
                            match_result: combined(statuses.into_iter())?.to_string(),
                        })
                    })
                    .collect(),
                slot_resolution_results: slots
                    .into_iter()
                    .filter_map(|((intent, slot), statuses)| {
                        Some(ConversationLevelSlotResolutionResultItem {
                            intent_name: intent.to_string(),
                            slot_name: slot.to_string(),
                            match_result: combined(statuses.into_iter())?.to_string(),
                        })
                    })
                    .collect(),
            })
        })
        .collect();
    ConversationLevelTestResults { items }
}

/// The INTENT CLASSIFICATION results of an execution: one item per intent the test set expected,
/// counting the user turns that expected it, with the single-turn and the multi-turn turns of
/// one intent counted as items of their own.
#[must_use]
pub fn intent_classification_test_results(
    results: &[UtteranceLevelTestResultItem],
) -> IntentClassificationTestResults {
    let mut tallies: IntentTallies<'_> = BTreeMap::new();
    for conversation in &conversations(results) {
        let multi_turn = conversation.multi_turn();
        for user in conversation.user_turns() {
            let tally = tallies
                .entry((user.expected_output.intent.name.as_str(), multi_turn))
                .or_default();
            if let Some(matched) = user.intent_match_result.as_deref() {
                tally.compared.push(matched);
            }
            if let Some(transcribed) = user.speech_transcription_result.as_deref() {
                tally.transcribed.push(transcribed);
            }
        }
    }
    IntentClassificationTestResults {
        items: tallies
            .into_iter()
            .filter(|(_, tally)| !tally.compared.is_empty())
            .map(|((intent, multi_turn), tally)| IntentClassificationTestResultItem {
                intent_name: intent.to_string(),
                multi_turn_conversation: multi_turn,
                result_counts: IntentClassificationTestResultItemCounts {
                    total_result_count: counted(tally.compared.len()),
                    speech_transcription_result_counts: (!tally.transcribed.is_empty())
                        .then(|| status_counts(tally.transcribed.into_iter())),
                    intent_match_result_counts: status_counts(tally.compared.into_iter()),
                },
            })
            .collect(),
    }
}

/// The SLOT RESOLUTION results of an execution: one item per intent the test set expected a slot
/// value of, each holding one entry per slot of that intent.
#[must_use]
pub fn intent_level_slot_resolution_test_results(
    results: &[UtteranceLevelTestResultItem],
) -> IntentLevelSlotResolutionTestResults {
    // (intent, multi-turn) -> slot -> what comparing that slot came to, turn by turn.
    let mut tallies: SlotTallies<'_> = BTreeMap::new();
    for conversation in &conversations(results) {
        let multi_turn = conversation.multi_turn();
        for user in conversation.user_turns() {
            let intent = user.expected_output.intent.name.as_str();
            for (slot, status) in slot_results(user) {
                let tally = tallies
                    .entry((intent, multi_turn))
                    .or_default()
                    .entry(slot)
                    .or_default();
                tally.compared.push(status);
                if let Some(transcribed) = user.speech_transcription_result.as_deref() {
                    tally.transcribed.push(transcribed);
                }
            }
        }
    }
    IntentLevelSlotResolutionTestResults {
        items: tallies
            .into_iter()
            .map(
                |((intent, multi_turn), slots)| IntentLevelSlotResolutionTestResultItem {
                    intent_name: intent.to_string(),
                    multi_turn_conversation: multi_turn,
                    slot_resolution_results: slots
                        .into_iter()
                        .map(|(slot, tally)| SlotResolutionTestResultItem {
                            slot_name: slot.to_string(),
                            result_counts: SlotResolutionTestResultItemCounts {
                                total_result_count: counted(tally.compared.len()),
                                speech_transcription_result_counts: (!tally.transcribed.is_empty())
                                    .then(|| status_counts(tally.transcribed.into_iter())),
                                slot_match_result_counts: status_counts(
                                    tally.compared.into_iter(),
                                ),
                            },
                        })
                        .collect(),
                },
            )
            .collect(),
    }
}

/// The UTTERANCE-level results of an execution: the turns `page` of them, in the order the run
/// took them, each turn of a multi-turn conversation also stating what that whole conversation
/// came to (the modelled `conversationLevelResult`).
///
/// `page` is the slice of the turns being served, because this is the one view whose items are
/// the turns themselves: a test set holds up to [`MAX_TEST_SET_RECORDS`] of them, so only the
/// turns a page carries are copied. What each turn STATES is still read off the whole run — a
/// conversation's own result is the result of every turn of it, inside the page or not.
#[must_use]
pub fn utterance_level_test_results(
    results: &[UtteranceLevelTestResultItem],
    page: ::std::ops::Range<usize>,
) -> UtteranceLevelTestResults {
    let mut details: HashMap<i64, ConversationLevelResultDetail> = HashMap::new();
    for conversation in conversations(results) {
        if !conversation.multi_turn() {
            continue;
        }
        let Some(detail) = conversation.result_detail() else {
            continue;
        };
        for turn in &conversation.turns {
            details.insert(turn.record_number, detail.clone());
        }
    }
    UtteranceLevelTestResults {
        items: results
            .get(page)
            .unwrap_or_default()
            .iter()
            .map(|item| {
                let mut item = item.clone();
                if let Some(user) = item.turn_result.user.as_mut() {
                    user.conversation_level_result = details.get(&item.record_number).cloned();
                }
                item
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    //! What the aggregates come to over a TABLE of graded turns. The operation that serves them
    //! is driven end to end, against a bot the turns are really taken against, in
    //! `tests/all/test_execution_results.rs`.

    use super::*;
    use crate::ops::types::{
        TestSetTurnResult, UserTurnInputSpecification, UserTurnIntentOutput,
        UserTurnOutputSpecification, UserTurnSlotOutput, UtteranceInputSpecification,
    };

    /// One graded user turn, as a run records it: the intent the set expected, the slot values
    /// it expected, and what comparing each of them came to.
    fn user_turn(
        record_number: i64,
        conversation_id: Option<&str>,
        intent: &str,
        expected_slots: &[(&str, &str)],
        actual_slots: &[(&str, &str)],
        intent_matched: bool,
    ) -> UtteranceLevelTestResultItem {
        let slots = |pairs: &[(&str, &str)]| {
            let slots: HashMap<String, UserTurnSlotOutput> = pairs
                .iter()
                .map(|(name, value)| {
                    (
                        (*name).to_string(),
                        UserTurnSlotOutput {
                            value: Some((*value).to_string()),
                            values: None,
                            sub_slots: None,
                        },
                    )
                })
                .collect();
            (!slots.is_empty()).then_some(slots)
        };
        let slots_matched = expected_slots.iter().all(|(name, value)| {
            actual_slots
                .iter()
                .any(|(other, actual)| other == name && actual == value)
        });
        let matched = |yes: bool| {
            Some(
                if yes {
                    TEST_RESULT_MATCHED
                } else {
                    TEST_RESULT_MISMATCHED
                }
                .to_string(),
            )
        };
        UtteranceLevelTestResultItem {
            record_number,
            conversation_id: conversation_id.map(str::to_string),
            turn_result: TestSetTurnResult {
                agent: None,
                user: Some(UserTurnResult {
                    input: UserTurnInputSpecification {
                        utterance_input: UtteranceInputSpecification {
                            text_input: Some("an utterance".to_string()),
                            audio_input: None,
                        },
                        request_attributes: None,
                        session_state: None,
                    },
                    expected_output: UserTurnOutputSpecification {
                        intent: UserTurnIntentOutput {
                            name: intent.to_string(),
                            slots: slots(expected_slots),
                        },
                        active_contexts: None,
                        transcript: None,
                    },
                    actual_output: Some(UserTurnOutputSpecification {
                        intent: UserTurnIntentOutput {
                            name: if intent_matched {
                                intent.to_string()
                            } else {
                                format!("Not{intent}")
                            },
                            slots: slots(actual_slots),
                        },
                        active_contexts: None,
                        transcript: None,
                    }),
                    error_details: None,
                    end_to_end_result: matched(intent_matched && slots_matched),
                    intent_match_result: matched(intent_matched),
                    slot_match_result: matched(slots_matched),
                    speech_transcription_result: None,
                    conversation_level_result: None,
                }),
            },
        }
    }

    /// One turn the runtime refused, which has no actual output to compare at all.
    fn errored_turn(
        record_number: i64,
        conversation_id: Option<&str>,
        intent: &str,
        expected_slots: &[(&str, &str)],
    ) -> UtteranceLevelTestResultItem {
        let mut item = user_turn(
            record_number,
            conversation_id,
            intent,
            expected_slots,
            &[],
            false,
        );
        if let Some(user) = item.turn_result.user.as_mut() {
            user.actual_output = None;
            user.error_details = Some(crate::ops::types::ExecutionErrorDetails {
                error_code: "ThrottlingException".to_string(),
                error_message: "the turn could not be taken".to_string(),
            });
            user.end_to_end_result = Some(TEST_RESULT_EXECUTION_ERROR.to_string());
            user.intent_match_result = Some(TEST_RESULT_EXECUTION_ERROR.to_string());
            user.slot_match_result = Some(TEST_RESULT_EXECUTION_ERROR.to_string());
        }
        item
    }

    /// One agent turn, which carries a prompt and no match status.
    fn agent_turn(record_number: i64, conversation_id: Option<&str>) -> UtteranceLevelTestResultItem {
        UtteranceLevelTestResultItem {
            record_number,
            conversation_id: conversation_id.map(str::to_string),
            turn_result: TestSetTurnResult {
                agent: Some(crate::ops::types::AgentTurnResult {
                    expected_agent_prompt: "What can I help you with?".to_string(),
                    actual_agent_prompt: None,
                    error_details: None,
                    actual_elicited_slot: None,
                    actual_intent: None,
                }),
                user: None,
            },
        }
    }

    /// What a tally assertion reads off one intent tally: the intent, whether the conversation
    /// its turns were taken in holds more than one turn, how many turns were counted, and how
    /// many of them came to each status.
    type IntentRow<'a> = (&'a str, bool, i32, Option<i32>, Option<i32>, Option<i32>);

    /// The same, for one slot of such a tally.
    type SlotCountRow<'a> = (&'a str, i32, Option<i32>, Option<i32>, Option<i32>);

    /// One slot tally: the intent, whether its conversation holds more than one turn, and one
    /// row per slot of it.
    type SlotRow<'a> = (&'a str, bool, Vec<SlotCountRow<'a>>);

    /// The count a map holds for `status`, and `None` where the map holds no entry for it.
    fn count(counts: &HashMap<String, i32>, status: &str) -> Option<i32> {
        counts.get(status).copied()
    }

    /// RULE: a group of compared turns comes to the worst status any of them came to, and a
    /// group with nothing compared in it comes to nothing.
    ///
    /// The rows span what the rule generalises over: the count of statuses in the group and
    /// which of the three members of the modelled enum they are.
    #[test]
    fn a_group_of_turns_comes_to_the_worst_status_in_it() {
        // (case, the statuses of the group, what the group comes to)
        let rows: &[(&str, &[&str], Option<&str>)] = &[
            ("nothing compared", &[], None),
            ("one matched", &[TEST_RESULT_MATCHED], Some(TEST_RESULT_MATCHED)),
            (
                "one mismatched",
                &[TEST_RESULT_MISMATCHED],
                Some(TEST_RESULT_MISMATCHED),
            ),
            (
                "one errored",
                &[TEST_RESULT_EXECUTION_ERROR],
                Some(TEST_RESULT_EXECUTION_ERROR),
            ),
            (
                "every turn matched",
                &[TEST_RESULT_MATCHED, TEST_RESULT_MATCHED, TEST_RESULT_MATCHED],
                Some(TEST_RESULT_MATCHED),
            ),
            (
                "one of three mismatched",
                &[TEST_RESULT_MATCHED, TEST_RESULT_MISMATCHED, TEST_RESULT_MATCHED],
                Some(TEST_RESULT_MISMATCHED),
            ),
            (
                "a mismatch and a refusal together",
                &[TEST_RESULT_MISMATCHED, TEST_RESULT_EXECUTION_ERROR],
                Some(TEST_RESULT_EXECUTION_ERROR),
            ),
        ];

        for (case, statuses, expected) in rows {
            let got = combined(statuses.iter().copied());
            assert_eq!(
                got, *expected,
                "case {case:?}: expected the group to come to {expected:?}, got {got:?}"
            );
        }
    }

    /// RULE: a count map counts what the comparisons CAME TO — one entry per status any of them
    /// came to, and no entry for a status none of them did.
    #[test]
    fn a_count_map_counts_the_statuses_the_comparisons_came_to() {
        let counts = status_counts(
            [
                TEST_RESULT_MISMATCHED,
                TEST_RESULT_MISMATCHED,
                TEST_RESULT_MATCHED,
            ]
            .into_iter(),
        );
        for (status, expected) in [
            (TEST_RESULT_MATCHED, Some(1)),
            (TEST_RESULT_MISMATCHED, Some(2)),
            (TEST_RESULT_EXECUTION_ERROR, None),
        ] {
            let got = count(&counts, status);
            assert_eq!(
                got, expected,
                "case {status:?}: expected {expected:?} of them, got {got:?} in {counts:?}"
            );
        }
        assert_eq!(
            counts.len(),
            2,
            "expected no entry for the status nothing came to, got {counts:?}"
        );
        assert!(
            status_counts([].into_iter()).is_empty(),
            "expected nothing compared to count nothing"
        );
    }

    /// RULE: the overall tally counts CONVERSATIONS, split by whether the conversation holds
    /// more than one turn, and a conversation matches end to end only when every graded turn of
    /// it did.
    #[test]
    fn the_overall_tally_counts_conversations_by_their_kind() {
        let results = vec![
            // A multi-turn conversation whose second user turn did not match: the whole
            // conversation is a mismatch.
            agent_turn(1, Some("c-1")),
            user_turn(2, Some("c-1"), "Greeting", &[], &[], true),
            user_turn(3, Some("c-1"), "OrderFlowers", &[], &[], false),
            // A multi-turn conversation every turn of which matched.
            user_turn(4, Some("c-2"), "Greeting", &[], &[], true),
            user_turn(5, Some("c-2"), "Greeting", &[], &[], true),
            // Two conversations of a single turn each, one of them in no conversation at all.
            user_turn(6, Some("c-3"), "Greeting", &[], &[], true),
            user_turn(7, None, "OrderFlowers", &[], &[], false),
        ];

        let items = overall_test_results(&results).items;
        assert_eq!(
            items.len(),
            2,
            "expected one item per kind of conversation, got {items:?}"
        );
        let single = &items[0];
        let multi = &items[1];
        assert_eq!(
            (single.multi_turn_conversation, single.total_result_count),
            (false, 2),
            "expected the single-turn row to count both single-turn conversations, got {single:?}"
        );
        assert_eq!(
            (
                count(&single.end_to_end_result_counts, TEST_RESULT_MATCHED),
                count(&single.end_to_end_result_counts, TEST_RESULT_MISMATCHED),
            ),
            (Some(1), Some(1)),
            "expected one matched and one mismatched single-turn conversation, got {single:?}"
        );
        assert_eq!(
            (multi.multi_turn_conversation, multi.total_result_count),
            (true, 2),
            "expected the multi-turn row to count both multi-turn conversations, got {multi:?}"
        );
        assert_eq!(
            (
                count(&multi.end_to_end_result_counts, TEST_RESULT_MATCHED),
                count(&multi.end_to_end_result_counts, TEST_RESULT_MISMATCHED),
            ),
            (Some(1), Some(1)),
            "expected the conversation holding a mismatched turn to count as mismatched, got \
             {multi:?}"
        );
        assert!(
            single.speech_transcription_result_counts.is_none()
                && multi.speech_transcription_result_counts.is_none(),
            "expected no transcription counts for turns taken as text, got {items:?}"
        );
    }

    /// RULE: the conversation-level view reports one item per conversation the set NAMED, with
    /// one entry per intent it expected and one per slot of each, and the end-to-end filter
    /// leaves out every conversation that came to another status.
    #[test]
    fn the_conversation_level_view_reports_each_named_conversation() {
        let results = vec![
            user_turn(
                1,
                Some("c-1"),
                "OrderFlowers",
                &[("FlowerType", "roses")],
                &[("FlowerType", "roses")],
                true,
            ),
            user_turn(
                2,
                Some("c-1"),
                "OrderFlowers",
                &[("FlowerType", "tulips")],
                &[("FlowerType", "roses")],
                true,
            ),
            user_turn(3, Some("c-2"), "Greeting", &[], &[], true),
            // A turn in no conversation has no `conversationId` to report, so it is no item of
            // this view.
            user_turn(4, None, "Greeting", &[], &[], true),
        ];

        let items = conversation_level_test_results(&results, None).items;
        let reported: Vec<(&str, &str)> = items
            .iter()
            .map(|item| (item.conversation_id.as_str(), item.end_to_end_result.as_str()))
            .collect();
        assert_eq!(
            reported,
            vec![
                ("c-1", TEST_RESULT_MISMATCHED),
                ("c-2", TEST_RESULT_MATCHED)
            ],
            "expected one item per named conversation in the order they were taken, got {items:?}"
        );
        let intents: Vec<(&str, &str)> = items[0]
            .intent_classification_results
            .iter()
            .map(|entry| (entry.intent_name.as_str(), entry.match_result.as_str()))
            .collect();
        assert_eq!(
            intents,
            vec![("OrderFlowers", TEST_RESULT_MATCHED)],
            "expected the two turns of one intent reported as one entry, got {items:?}"
        );
        let slots: Vec<(&str, &str, &str)> = items[0]
            .slot_resolution_results
            .iter()
            .map(|entry| {
                (
                    entry.intent_name.as_str(),
                    entry.slot_name.as_str(),
                    entry.match_result.as_str(),
                )
            })
            .collect();
        assert_eq!(
            slots,
            vec![("OrderFlowers", "FlowerType", TEST_RESULT_MISMATCHED)],
            "expected the slot the second turn missed reported as mismatched, got {items:?}"
        );

        for (case, wanted, expected) in [
            ("matched only", TEST_RESULT_MATCHED, vec!["c-2"]),
            ("mismatched only", TEST_RESULT_MISMATCHED, vec!["c-1"]),
            ("errored only", TEST_RESULT_EXECUTION_ERROR, Vec::new()),
        ] {
            let filtered = conversation_level_test_results(&results, Some(wanted));
            let reported: Vec<&str> = filtered
                .items
                .iter()
                .map(|item| item.conversation_id.as_str())
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                filtered.items
            );
        }
    }

    /// RULE: the intent and slot tallies count the user TURNS that expected each intent, and
    /// each slot of it, with the single-turn and multi-turn turns of one intent counted apart.
    #[test]
    fn the_intent_and_slot_tallies_count_the_turns_of_each_intent() {
        let results = vec![
            user_turn(
                1,
                Some("c-1"),
                "OrderFlowers",
                &[("FlowerType", "roses"), ("PickupCity", "Seattle")],
                &[("FlowerType", "roses"), ("PickupCity", "Seattle")],
                true,
            ),
            user_turn(
                2,
                Some("c-1"),
                "OrderFlowers",
                &[("FlowerType", "tulips")],
                &[("FlowerType", "roses")],
                true,
            ),
            // One single-turn conversation of the same intent, which is a row of its own.
            user_turn(
                3,
                None,
                "OrderFlowers",
                &[("FlowerType", "lilies")],
                &[("FlowerType", "lilies")],
                false,
            ),
            // A turn the runtime refused: every comparison of it is an execution error.
            errored_turn(4, None, "Greeting", &[("Salutation", "hi")]),
        ];

        let intents = intent_classification_test_results(&results).items;
        let reported: Vec<IntentRow<'_>> = intents
            .iter()
            .map(|item| {
                (
                    item.intent_name.as_str(),
                    item.multi_turn_conversation,
                    item.result_counts.total_result_count,
                    count(&item.result_counts.intent_match_result_counts, TEST_RESULT_MATCHED),
                    count(
                        &item.result_counts.intent_match_result_counts,
                        TEST_RESULT_MISMATCHED,
                    ),
                    count(
                        &item.result_counts.intent_match_result_counts,
                        TEST_RESULT_EXECUTION_ERROR,
                    ),
                )
            })
            .collect();
        assert_eq!(
            reported,
            vec![
                ("Greeting", false, 1, None, None, Some(1)),
                ("OrderFlowers", false, 1, None, Some(1), None),
                ("OrderFlowers", true, 2, Some(2), None, None),
            ],
            "expected one row per intent and kind of conversation, got {intents:?}"
        );

        let slots = intent_level_slot_resolution_test_results(&results).items;
        let reported: Vec<SlotRow<'_>> =
            slots
            .iter()
            .map(|item| {
                (
                    item.intent_name.as_str(),
                    item.multi_turn_conversation,
                    item.slot_resolution_results
                        .iter()
                        .map(|slot| {
                            (
                                slot.slot_name.as_str(),
                                slot.result_counts.total_result_count,
                                count(
                                    &slot.result_counts.slot_match_result_counts,
                                    TEST_RESULT_MATCHED,
                                ),
                                count(
                                    &slot.result_counts.slot_match_result_counts,
                                    TEST_RESULT_MISMATCHED,
                                ),
                                count(
                                    &slot.result_counts.slot_match_result_counts,
                                    TEST_RESULT_EXECUTION_ERROR,
                                ),
                            )
                        })
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            reported,
            vec![
                ("Greeting", false, vec![("Salutation", 1, None, None, Some(1))]),
                ("OrderFlowers", false, vec![("FlowerType", 1, Some(1), None, None)]),
                (
                    "OrderFlowers",
                    true,
                    vec![
                        ("FlowerType", 2, Some(1), Some(1), None),
                        ("PickupCity", 1, Some(1), None, None),
                    ],
                ),
            ],
            "expected one entry per slot of each intent, got {slots:?}"
        );
    }

    /// RULE: the utterance-level view is the turns themselves in the order they were taken, a
    /// page of them at a time, and a turn of a multi-turn conversation also states what that
    /// conversation came to.
    #[test]
    fn the_utterance_level_view_is_the_turns_themselves() {
        let results = vec![
            agent_turn(1, Some("c-1")),
            user_turn(2, Some("c-1"), "Greeting", &[], &[], true),
            user_turn(3, Some("c-1"), "OrderFlowers", &[], &[], false),
            user_turn(4, None, "Greeting", &[], &[], true),
        ];

        let items = utterance_level_test_results(&results, 0..results.len()).items;
        let numbers: Vec<i64> = items.iter().map(|item| item.record_number).collect();
        assert_eq!(
            numbers,
            vec![1, 2, 3, 4],
            "expected every turn in the order it was taken, got {items:?}"
        );
        // A page of the view carries the turns of that page alone, and each one still states
        // what the whole conversation it belongs to came to.
        for (case, page, expected) in [
            ("the opening turn", 0..1, vec![1]),
            ("the turns inside one conversation", 1..3, vec![2, 3]),
            ("the last turn", 3..4, vec![4]),
            ("past the last turn", 4..5, Vec::new()),
        ] {
            let paged = utterance_level_test_results(&results, page.clone());
            let numbers: Vec<i64> = paged.items.iter().map(|item| item.record_number).collect();
            assert_eq!(
                numbers, expected,
                "case {case:?}: expected the turns {expected:?} of page {page:?}, got \
                 {:?}",
                paged.items
            );
        }
        let details: Vec<Option<&str>> = items
            .iter()
            .map(|item| {
                item.turn_result
                    .user
                    .as_ref()
                    .and_then(|user| user.conversation_level_result.as_ref())
                    .map(|detail| detail.end_to_end_result.as_str())
            })
            .collect();
        assert_eq!(
            details,
            vec![
                None,
                Some(TEST_RESULT_MISMATCHED),
                Some(TEST_RESULT_MISMATCHED),
                None
            ],
            "expected the turns of the multi-turn conversation to state what it came to, got \
             {items:?}"
        );
    }
}
