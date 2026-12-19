// SPDX-License-Identifier: CC0-1.0

//! Which `ValidationExceptionType` a channel's input-switch and output-header blocks are
//! refused with, per input type, driven end to end over the same router the emulator
//! boots.
//!
//! The rule under test, asserted over a SET of channels rather than over one recorded
//! request: a member restricted to particular `InputType`s is refused on every other input
//! type with the discriminator the model declares for THAT input type — so where
//! `ValidationExceptionType` names a value for the member on a channel that composites its
//! video from other channels, that value answers such a channel, and the general
//! `ONLY_CMAF_*` value answers the remaining input types. One sentence states the
//! restriction for all of them, because what it states ("can only be configured when the
//! channel InputType is CMAF") is the same fact whichever input type asked.
//!
//! The model declares `ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_INPUT_SWITCHING`,
//! `ONLY_CMAF_INPUT_TYPE_ALLOW_PREFERRED_INPUT_CONFIGURATION` and
//! `ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_OUTPUT_CONFIGURATION` for the three members of those
//! two blocks, and `MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED` /
//! `MULTIVIEW_OUTPUT_HEADER_NOT_ALLOWED` for the blocks themselves on a MULTIVIEW channel
//! — one multiview value per BLOCK, covering both members of the input-switch one
//! (`smithy_query(query="shape",
//! shape="ValidationExceptionType,InputSwitchConfiguration,OutputHeaderConfiguration")`).
//!
//! The rows span the model's whole `InputType` enum (HLS | CMAF | MULTIVIEW) plus the
//! absent case, which `CreateChannelRequest$InputType` defaults to HLS, against each
//! member of the two blocks and against both members of the input-switch block at once.
//! `CreateChannel` and `UpdateChannel` are held to the same table: the stored input type
//! an update is read against is the one its create settled. The matrix of every restricted
//! channel member against every input type is the unit-level sibling of this suite, in
//! `src/state/tests.rs`.

use serde_json::{json, Value};

use crate::channel_lifecycle::{at, error_type, Emulator};
use crate::channel_members_by_input_type::multiview_members;

/// A restricted block, as a create or an update carries it, and the discriminator each
/// kind of channel refuses it with.
struct Block {
    label: &'static str,
    /// The members the request carries.
    body: fn() -> Value,
    /// What a channel that ACCEPTED the block reports for each member it named, as
    /// `(pointer, value)` — the accepting side of the same rule.
    stored: fn() -> Vec<(&'static str, Value)>,
    /// The value the model names for this block on a channel that composites its video
    /// from other channels.
    multiview_as: &'static str,
    /// The value the model names for the first restricted member of this block on every
    /// other input type that may not carry it.
    only_cmaf_as: &'static str,
}

/// The state the service applies to a channel that named neither block: both booleans off
/// and no preferred input. What a channel whose update was REFUSED must still report, since
/// nothing of that update reached it.
fn applied_state() -> Vec<(&'static str, Value)> {
    vec![
        ("/InputSwitchConfiguration/MQCSInputSwitching", json!(false)),
        ("/InputSwitchConfiguration/PreferredInput", Value::Null),
        ("/OutputHeaderConfiguration/PublishMQCS", json!(false)),
    ]
}

fn blocks() -> Vec<Block> {
    vec![
        Block {
            label: "MQCS input switching",
            body: || json!({"InputSwitchConfiguration": {"MQCSInputSwitching": true}}),
            stored: || vec![("/InputSwitchConfiguration/MQCSInputSwitching", json!(true))],
            multiview_as: "MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED",
            only_cmaf_as: "ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_INPUT_SWITCHING",
        },
        Block {
            label: "a preferred input",
            body: || json!({"InputSwitchConfiguration": {"PreferredInput": 1}}),
            stored: || vec![("/InputSwitchConfiguration/PreferredInput", json!(1))],
            multiview_as: "MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED",
            only_cmaf_as: "ONLY_CMAF_INPUT_TYPE_ALLOW_PREFERRED_INPUT_CONFIGURATION",
        },
        Block {
            label: "both members of the input-switch block",
            body: || {
                json!({
                    "InputSwitchConfiguration": {"MQCSInputSwitching": true, "PreferredInput": 2},
                })
            },
            stored: || {
                vec![
                    ("/InputSwitchConfiguration/MQCSInputSwitching", json!(true)),
                    ("/InputSwitchConfiguration/PreferredInput", json!(2)),
                ]
            },
            multiview_as: "MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED",
            // Both members are refused by one restriction, reported for the first of them.
            only_cmaf_as: "ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_INPUT_SWITCHING",
        },
        Block {
            label: "CMSD publication",
            body: || json!({"OutputHeaderConfiguration": {"PublishMQCS": true}}),
            stored: || vec![("/OutputHeaderConfiguration/PublishMQCS", json!(true))],
            multiview_as: "MULTIVIEW_OUTPUT_HEADER_NOT_ALLOWED",
            only_cmaf_as: "ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_OUTPUT_CONFIGURATION",
        },
    ]
}

/// The `InputType` a channel is created with: the model's whole enum (`INPUT_TYPE_VALUES` in
/// `ops::types`, from `smithy_query(query="shape", shape="InputType")`) plus the absent case,
/// which `CreateChannelRequest$InputType` defaults to HLS.
const INPUT_TYPES: [Option<&str>; 4] = [None, Some("HLS"), Some("CMAF"), Some("MULTIVIEW")];

/// Assert the rows span the model's whole `InputType` enum, so a value added to it cannot
/// escape this suite.
fn assert_input_types_span_the_enum() {
    let mut named: Vec<&str> = INPUT_TYPES.into_iter().flatten().collect();
    named.sort_unstable();
    let mut modelled =
        service_com_amazonaws_mediapackagev2_mediapackagev2::ops::types::INPUT_TYPE_VALUES.to_vec();
    modelled.sort_unstable();
    assert_eq!(
        named, modelled,
        "the rows must name every value of the model's InputType enum, got {named:?}"
    );
}

/// The discriminator a channel of `input_type` refuses `block` with, or `None` when that
/// input type may carry the block at all.
fn expected_type(block: &Block, input_type: Option<&str>) -> Option<&'static str> {
    match input_type {
        Some("CMAF") => None,
        Some("MULTIVIEW") => Some(block.multiview_as),
        // HLS, and the absent input type the create defaults to HLS.
        _ => Some(block.only_cmaf_as),
    }
}

/// The body a legal channel of this input type is created with: a MULTIVIEW channel
/// carries the configuration its own doc calls required on that input type, over the CMAF
/// tile source every case seeds.
fn legal_channel(input_type: Option<&str>) -> Value {
    let mut body = if input_type == Some("MULTIVIEW") {
        multiview_members()
    } else {
        json!({})
    };
    if let Some(input_type) = input_type {
        body["InputType"] = json!(input_type);
    }
    body
}

/// Merge the members of `extra` into `body`.
fn with_block(mut body: Value, extra: Value) -> Value {
    let members = extra
        .as_object()
        .expect("a block is a JSON object")
        .to_owned();
    for (key, value) in members {
        body[key] = value;
    }
    body
}

/// A group holding the CMAF tile source a multiview row needs.
async fn seeded_group(emulator: &Emulator, group: &str, label: &str) {
    let (status, body) = emulator.create_group(group, json!({})).await;
    assert_eq!(
        status, 200,
        "case {label:?}: CreateChannelGroup expected 200, got {status} {body}"
    );
    let (status, body) = emulator
        .create_channel(group, "tile-source", json!({"InputType": "CMAF"}))
        .await;
    assert_eq!(
        status, 200,
        "case {label:?}: seeding the CMAF tile source expected 200, got {status} {body}"
    );
}

/// Assert this service's own `ValidationException`: 400, the modeled code, the expected
/// discriminator, and the sentence that states which input types may configure the member.
fn assert_refusal(label: &str, status: u16, body: &Value, expected: &str) {
    assert_eq!(
        status, 400,
        "case {label:?}: expected 400, got {status} {body}"
    );
    assert_eq!(
        error_type(body),
        "ValidationException",
        "case {label:?}: expected ValidationException, got {body}"
    );
    assert_eq!(
        body["ValidationExceptionType"],
        json!(expected),
        "case {label:?}: expected ValidationExceptionType {expected}, got {body}"
    );
    let message = body["Message"].as_str().unwrap_or_default();
    assert!(
        message.starts_with("Validation error encountered at request")
            && message.contains("can only be configured when the channel InputType is CMAF"),
        "case {label:?}: expected the service's input-type sentence, got {message:?}"
    );
}

/// RULE — on a CREATE, each of the two blocks is refused on every input type that may not
/// carry it, with the discriminator the model names for that input type, and the refused
/// channel is not created.
#[tokio::test]
async fn a_create_naming_a_restricted_block_is_refused_with_its_input_types_discriminator() {
    assert_input_types_span_the_enum();
    for (index, block) in blocks().into_iter().enumerate() {
        for (position, input_type) in INPUT_TYPES.into_iter().enumerate() {
            let label = format!("{} on {input_type:?} at create", block.label);
            let emulator = Emulator::new();
            let group = format!("create-group-{index}-{position}");
            seeded_group(&emulator, &group, &label).await;

            let channel = "subject";
            let body = with_block(legal_channel(input_type), (block.body)());
            let (status, answer) = emulator.create_channel(&group, channel, body).await;

            match expected_type(&block, input_type) {
                Some(expected) => {
                    assert_refusal(&label, status, &answer, expected);
                    assert_eq!(
                        emulator.get_channel(&group, channel).await.0,
                        404,
                        "case {label:?}: a refused create must store nothing"
                    );
                }
                None => {
                    assert_eq!(
                        status, 200,
                        "case {label:?}: expected 200, got {status} {answer}"
                    );
                    let (status, read) = emulator.get_channel(&group, channel).await;
                    assert_eq!(
                        status, 200,
                        "case {label:?}: an accepted create must be readable, got {status} {read}"
                    );
                    // The accepting side: what the channel was created with is what it
                    // reports.
                    for (pointer, expected) in (block.stored)() {
                        let actual = at(&read, pointer);
                        assert_eq!(
                            actual, expected,
                            "case {label:?}: {pointer} expected {expected}, got {actual}"
                        );
                    }
                }
            }
        }
    }
}

/// RULE — the same table governs an UPDATE, read against the channel's STORED input type:
/// a block the stored input type may not carry is refused with that input type's
/// discriminator and the channel is left alone.
#[tokio::test]
async fn an_update_naming_a_restricted_block_is_refused_with_its_input_types_discriminator() {
    for (index, block) in blocks().into_iter().enumerate() {
        for (position, input_type) in INPUT_TYPES.into_iter().enumerate() {
            let label = format!("{} on {input_type:?} at update", block.label);
            let emulator = Emulator::new();
            let group = format!("update-group-{index}-{position}");
            seeded_group(&emulator, &group, &label).await;

            let channel = "subject";
            let (status, created) = emulator
                .create_channel(&group, channel, legal_channel(input_type))
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: CreateChannel expected 200, got {status} {created}"
            );

            let body = with_block(json!({}), (block.body)());
            let (status, answer) = emulator.update_channel(&group, channel, body, &[]).await;
            let (read_status, read) = emulator.get_channel(&group, channel).await;
            assert_eq!(
                read_status, 200,
                "case {label:?}: the channel must survive the update attempt, got \
                 {read_status} {read}"
            );

            match expected_type(&block, input_type) {
                Some(expected) => {
                    assert_refusal(&label, status, &answer, expected);
                    // Nothing of a refused update reaches the channel: it still reports
                    // the state the service applies, never the members the update named.
                    for (pointer, expected) in applied_state() {
                        let actual = at(&read, pointer);
                        assert_eq!(
                            actual, expected,
                            "case {label:?}: after a refused update {pointer} expected \
                             {expected}, got {actual}"
                        );
                    }
                }
                None => {
                    assert_eq!(
                        status, 200,
                        "case {label:?}: expected 200, got {status} {answer}"
                    );
                    // An accepted update is observable through the next read.
                    for (pointer, expected) in (block.stored)() {
                        let actual = at(&read, pointer);
                        assert_eq!(
                            actual, expected,
                            "case {label:?}: after the update {pointer} expected {expected}, \
                             got {actual}"
                        );
                    }
                }
            }
        }
    }
}
