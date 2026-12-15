// SPDX-License-Identifier: CC0-1.0

//! What this service stores one stage variable, and one stage's set of them, from: the
//! character sets each half of a variable is spelled from, the published length of each
//! half, how many variables one stage may carry, and the sentence each refusal states.
//!
//! Shared by every call that sets a stage variable — `CreateStage`, the stage
//! `CreateDeployment` creates, a `/variables/{name}` patch, a canary's
//! `stageVariableOverrides` and the promotion that merges them onto the stage — so one
//! rejected variable is refused the same way wherever it rides.

use super::*;

/// The characters a STAGE VARIABLE's value is spelled from: the punctuation the member's
/// own documentation publishes — "Variable names can have alphanumeric and underscore
/// characters, and the values must match `[A-Za-z0-9-._~:/?#&=,]+`"
/// (`smithy_query(query="doc", shape="Stage", member="variables")`) — plus the SPACE,
/// which the service's own refusal of a rejected value names first among the symbols a
/// value may carry ([`invalid_stage_variable_value`]) and which it stores verbatim. The
/// set the service ENFORCES is the one its refusal enumerates, so a value a space appears
/// in is a value this service stores rather than one it rejects.
const STAGE_VARIABLE_VALUE_PUNCTUATION: &str = " -._~:/?#&=,";

/// Refuse one stage variable this service will not store.
///
/// A NAME is spelled from "alphanumeric and underscore characters" — the WORD characters
/// the service's own refusal of a rejected name asks for
/// ([`invalid_stage_variable_name`]) — and is bounded in length by
/// [`MAX_STAGE_VARIABLE_NAME_CHARS`]; a VALUE is spelled from the set the service stores a
/// value from ([`STAGE_VARIABLE_VALUE_PUNCTUATION`]). Each published pattern is a `+`, so
/// neither an empty name nor an empty value is one — a variable the stage could resolve to
/// nothing is refused rather than stored.
///
/// WHICH HALF broke its rule decides the sentence: a name outside its character set earns
/// the word-character sentence ([`invalid_stage_variable_name`]), one past the length bound
/// earns the too-long sentence ([`stage_variable_name_too_long`]), a value outside its
/// set earns the value refusal ([`invalid_stage_variable_value`]) and one past its own
/// length bound earns the value's too-long sentence
/// ([`stage_variable_value_too_long`]) — each naming the map key it was set under. The name
/// is checked before the value, so a variable whose name is not a name is reported as such
/// rather than by its value.
///
/// One check for every place a stage variable rides on a request — `CreateStage`, the
/// stage `CreateDeployment` creates, a patch of `/variables/{name}` and a canary's
/// `stageVariableOverrides` — so one value is refused the same way wherever it was set.
pub fn bound_stage_variable(name: &str, value: &str) -> Result<(), String> {
    let named = !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_');
    if !named {
        return Err(invalid_stage_variable_name(name));
    }
    if name.chars().count() > MAX_STAGE_VARIABLE_NAME_CHARS {
        return Err(stage_variable_name_too_long(name));
    }
    let valued = !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || STAGE_VARIABLE_VALUE_PUNCTUATION.contains(character)
        });
    if !valued {
        return Err(invalid_stage_variable_value(name));
    }
    if value.chars().count() > MAX_STAGE_VARIABLE_VALUE_CHARS {
        return Err(stage_variable_value_too_long(name));
    }
    Ok(())
}

/// Refuse a set of stage variables larger than one stage may hold.
///
/// The COUNT is bounded by the service's own published quota rather than by the emulator's
/// generic collection guard ([`MAX_COLLECTION_ENTRIES`]): the service publishes a per-stage
/// variable quota, so a map at that quota is a configuration the service serves and the
/// emulator stores. `count` is the number of entries the stage would END UP with, so a
/// patch that adds one entry passes the resulting total.
///
/// One check for every place a set of stage variables rides — `CreateStage`, the stage
/// `CreateDeployment` creates, a `/variables/{name}` patch, a canary's overrides and the
/// promotion that merges them onto the stage — so one over-sized map is refused the same
/// way wherever it was set.
pub fn bound_stage_variables(count: usize) -> Result<(), String> {
    if count > MAX_STAGE_VARIABLES_PER_STAGE {
        return Err(too_many_stage_variables());
    }
    Ok(())
}

/// The `BadRequestException` message for a set of stage variables past that quota.
///
/// FIXED TEXT IN FULL: API Gateway states the rule and its own bound and interpolates
/// NOTHING from the request — neither the count submitted nor any variable's name appears in
/// it (the two spaces before "Limit" are API Gateway's own and are reproduced as served).
/// Shared, so every call that sets stage variables refuses an over-sized map the same way.
pub fn too_many_stage_variables() -> String {
    format!("Too many stage variables defined.  Limit is {MAX_STAGE_VARIABLES_PER_STAGE}.")
}

/// The `BadRequestException` message for a stage variable whose NAME is outside the
/// character set a name is spelled from.
///
/// API Gateway NAMES THE REJECTED NAME and then states the rule as the characters a name
/// may be spelled from — `Invalid stage variable name: <name>.  Please use names with only
/// word characters.` — so the message is BUILT FROM THE REQUEST: the name is the only
/// variable part, everything else is fixed text (the double space after the period is AWS's
/// own and is reproduced as served). "Word characters" is the same set the member
/// documents, "alphanumeric and underscore characters". The VALUE half of the member has a
/// refusal of its own ([`invalid_stage_variable_value`]), and a name past the length bound
/// has another ([`stage_variable_name_too_long`]).
///
/// Shared, so every call that sets a stage variable reports one rejected name the same way.
pub fn invalid_stage_variable_name(name: &str) -> String {
    format!("Invalid stage variable name: {name}.  Please use names with only word characters.")
}

/// The longest a stage variable's NAME may be, as the service states the bound in its own
/// refusal of a longer one: "The maximum length is 64"
/// ([`stage_variable_name_too_long`]). A name AT the bound is one the service stores; one
/// PAST it is refused.
pub const MAX_STAGE_VARIABLE_NAME_CHARS: usize = 64;

/// The `BadRequestException` message for a stage variable name past that bound.
///
/// API Gateway reports the NAME as the map's KEY here, quoted, and then states the bound —
/// `The stage variable key '<key>' is too long.  The maximum length is <max>.` — so the
/// message is BUILT FROM THE REQUEST: the key is its only variable part, the sentence and
/// the bound are fixed text (the two spaces before "The maximum" are AWS's own). Shared by
/// every call that sets a stage variable, so one over-long key is refused the same way
/// wherever it rides.
pub fn stage_variable_name_too_long(key: &str) -> String {
    format!(
        "The stage variable key '{key}' is too long.  The maximum length is \
         {MAX_STAGE_VARIABLE_NAME_CHARS}."
    )
}

/// The `BadRequestException` message for a stage variable whose VALUE is outside the set
/// the service stores a value from — the empty string included.
///
/// API Gateway reports the value separately from the name and names the MAP KEY the
/// rejected value was set under, then lists the characters a value may be spelled from:
/// `Invalid stage variable value of key <key>.  Please use values with alphanumeric
/// characters and the symbols ' ', -', '.', '_', ':', '/', '?', '&', '=', and ','.` so the
/// message is BUILT FROM THE REQUEST — the key is the only variable part and is taken from
/// the map the call carried, everything else is fixed text (the double space after the
/// period and the unbalanced `-'` are AWS's own and are reproduced as served). An operator
/// reading it can tell WHICH of a stage's variables was rejected, which is what a sentence
/// stating only the rule cannot say.
///
/// Shared, so every call that sets a stage variable — a create, the stage a deployment
/// creates, a `/variables/{name}` patch, a canary's overrides — names the offending key the
/// same way.
pub fn invalid_stage_variable_value(key: &str) -> String {
    format!(
        "Invalid stage variable value of key {key}.  Please use values with alphanumeric \
         characters and the symbols ' ', -', '.', '_', ':', '/', '?', '&', '=', and ','."
    )
}

/// The longest a stage variable's VALUE may be, as the service states the bound in its own
/// refusal of a longer one: "The maximum length is 512"
/// ([`stage_variable_value_too_long`]). A value AT the bound is one the service stores; one
/// PAST it is refused, exactly as the NAME half is bounded by
/// [`MAX_STAGE_VARIABLE_NAME_CHARS`].
pub const MAX_STAGE_VARIABLE_VALUE_CHARS: usize = 512;

/// The `BadRequestException` message for a stage variable value past that bound.
///
/// API Gateway names the MAP KEY the over-long value was set under, quoted, and then states
/// the bound — `The stage variable value of key '<key>' is too long.  The maximum length is
/// <max>.` — so the message is BUILT FROM THE REQUEST: the key is its only variable part,
/// the sentence and the bound are fixed text (the two spaces before "The maximum" are AWS's
/// own), and the length submitted appears nowhere in it. It is the VALUE's counterpart of
/// [`stage_variable_name_too_long`], and is shared by every call that sets a stage variable.
pub fn stage_variable_value_too_long(key: &str) -> String {
    format!(
        "The stage variable value of key '{key}' is too long.  The maximum length is \
         {MAX_STAGE_VARIABLE_VALUE_CHARS}."
    )
}
