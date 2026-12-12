// SPDX-License-Identifier: CC0-1.0

//! How a `DurableExecutionArn` is READ, and the three answers a value that addresses no
//! execution of this endpoint gets.
//!
//! # The rule this module implements
//!
//! The operations of the durable-execution API date address ONE execution by a single
//! composite identifier — `<function-arn>:<version>/durable-execution/<name>/<id>`, the one
//! form the model's `DurableExecutionArn` pattern admits — so the value is read as a REQUEST
//! first and as a resource second, and the three things that can be wrong with it are three
//! different answers:
//!
//! * the value is not that form, or a PART of it is outside the value this endpoint could have
//!   for that part, or the function ARN inside it names a Region this endpoint does not serve,
//!   so no execution of this endpoint is addressed at all: a parameter violation
//!   ([`invalid_durable_execution_arn_message`]), stated before anything is looked up;
//! * the FUNCTION the identifier names is not one this account holds at the version it names:
//!   the missing resource is the function, named with the whole sentence this API date gives
//!   it ([`DURABLE_FUNCTION_NOT_FOUND_MESSAGE`], the same one
//!   `ListDurableExecutionsByFunction` answers for a `FunctionName` that resolves to nothing);
//! * the function is held and holds no such execution: the missing resource is the execution
//!   ([`durable_execution_not_found_message`]).
//!
//! Which modelled error each operation answers them with is the operation's own: the reads
//! and the lifecycle moves carry `ResourceNotFoundException` for the two absent resources,
//! while `CheckpointDurableExecution` and `GetDurableExecutionState` model no 404 at all and
//! refuse every one of the three as the parameter value it is.
//!
//! ## Which PARTS are read, and against what
//!
//! A value past the maximum the WHOLE member declares (`@length(min: 1, max: 1024)`,
//! `smithy_query(query="shape",shape="DurableExecutionArn")`) never reaches this module: the
//! framework's own boundary walk refuses it ahead of every handler. What is read here is
//! therefore what each part of a value INSIDE that bound has to be — the parts the member's
//! `@pattern` composes it from, each against the value this endpoint could have for it: the
//! execution's name ([`MAX_DURABLE_EXECUTION_NAME_CHARS`]), the function's name
//! ([`MAX_FUNCTION_NAME_CHARS`]), the version the execution runs under ([`is_minted_version`])
//! and the execution's own id ([`is_minted_form`]). A value whose part is outside that
//! addresses no execution of this endpoint however well formed the rest of it is, which is why
//! it is the first of the three answers above and not a resource that could not be found.
//!
//! Nothing here can panic: the value a caller sends is UNTRUSTED text, and it is only ever
//! split on `/` and `:` and compared — the ARN form goes through the crate's one shared
//! reading of a `FunctionName` ([`super::parse_function_reference`]).

use super::*;

/// Why a `DurableExecutionArn` names no durable execution this emulator holds. Each variant
/// carries the sentence the condition is refused with; see the module header.
#[derive(Debug, Clone)]
pub enum DurableExecutionFailure {
    /// The value is not a durable-execution ARN of this endpoint.
    InvalidArn(String),
    /// The ARN is well formed and the function it names, at the version it names, is not one
    /// this account holds.
    FunctionAbsent(String),
    /// The function is held; it holds no execution under the name and id the ARN carries.
    ExecutionAbsent(String),
}

impl DurableExecutionFailure {
    /// The sentence this failure is refused with, for an operation that answers all three
    /// through one modelled error.
    #[must_use]
    pub fn into_message(self) -> String {
        match self {
            Self::InvalidArn(message)
            | Self::FunctionAbsent(message)
            | Self::ExecutionAbsent(message) => message,
        }
    }
}

/// The longest execution name the identifier may carry, from the shape the name is
/// (`DurableExecutionName`, `@length(min: 1, max: 64)`). See the module header for why the
/// parts are read at all.
const MAX_DURABLE_EXECUTION_NAME_CHARS: usize = 64;

/// The longest FUNCTION name the identifier may carry: the ARN carries the function as a bare
/// name, and "if you specify only the function name, it is limited to 64 characters in length"
/// (`FunctionName`), so a longer one names no function this account could hold.
const MAX_FUNCTION_NAME_CHARS: usize = 64;

/// Whether `version` is a version label an execution of this endpoint could run under.
///
/// The member's `@pattern` admits the unpublished version, that version's published pointer and
/// a run of digits — but a published version is NUMBERED, by the counter this service mints
/// versions from ([`FunctionRecord::latest_version`], a `u64`), so a run of digits that is no
/// such number names a version no function could ever have had.
fn is_minted_version(version: &str) -> bool {
    version == VERSION_LATEST
        || version == VERSION_LATEST_PUBLISHED
        || version.parse::<u64>().is_ok()
}

/// How many characters the execution ID this service mints is
/// ([`super::mint_durable_execution_id`]: the lower-case hexadecimal of one UUID).
const MINTED_EXECUTION_ID_CHARS: usize = 32;

/// Whether `execution_id` is the form this service MINTS an execution's id in — the one form
/// an id of this endpoint can be.
///
/// The id is minted as the lower-case hexadecimal of a fresh UUID
/// ([`super::mint_durable_execution_id`]), so a value of any other width, or carrying anything
/// but those characters, identifies no execution this emulator ever started: it is read as the
/// id it fails to be, before anything is looked up — the same reading a `CheckpointToken`
/// outside the form this service mints gets. An id OF that form that no execution holds is a
/// different answer: the execution is the missing resource
/// ([`durable_execution_not_found_message`]).
fn is_minted_form(execution_id: &str) -> bool {
    execution_id.len() == MINTED_EXECUTION_ID_CHARS
        && execution_id
            .chars()
            .all(|glyph| glyph.is_ascii_digit() || matches!(glyph, 'a'..='f'))
}

/// The refusal a value that is no durable-execution ARN of this endpoint gets: the fixed
/// text with the value the REQUEST carried quoted after it, which is the only variable part.
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `lambda-get-durable-execution-well-formed-arn-refusals`, step `task#3`, where
/// `GetDurableExecution` on an ARN whose Region field this endpoint does not serve is
/// answered `400 InvalidParameterValueException` with `message` exactly this — rather than
/// with the not-found of an execution, which such a value never addressed.
#[must_use]
pub fn invalid_durable_execution_arn_message(value: &str) -> String {
    format!("Invalid durable execution arn: '{value}'")
}

/// The WHOLE sentence the durable-execution API date answers for a function it cannot
/// resolve: it names the resource that is missing and nothing of the request — not the
/// identifier the caller sent, and not the ARN this service resolved it to.
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `lambda-get-durable-execution-well-formed-arn-refusals`, step `task#1`, where
/// `GetDurableExecution` on an ARN naming a function nobody created is answered `404
/// ResourceNotFoundException` with `Message` exactly this; the same sentence
/// `ListDurableExecutionsByFunction` answers for a `FunctionName`/`Qualifier` pair that
/// resolves to no function (fixture `lambda-durable-execution-list-and-callback-errors`,
/// step `task#1`).
pub const DURABLE_FUNCTION_NOT_FOUND_MESSAGE: &str = "Function not found";

/// The refusal a `DurableExecutionArn` that names no execution OF A FUNCTION THIS EMULATOR
/// HOLDS gets: the canonical sentence every Lambda resource-shaped refusal follows, naming
/// the resource the request asked about so the caller recovers the ARN it sent by stripping
/// the fixed prefix (compare the `Function not found: <arn>` [`super::resolve_function`]
/// builds).
#[must_use]
pub fn durable_execution_not_found_message(arn: &str) -> String {
    format!("Durable execution not found: {arn}")
}

/// Resolve a `DurableExecutionArn` to the function record that holds the execution and the
/// name the execution is keyed by.
///
/// The ARN is read as the composite identifier the module header states: the function ARN it
/// carries (resolved exactly the way every other operation resolves a `FunctionName`, which
/// is also what brings the record up to whatever the clock made due) plus the execution's
/// name and id. The id is CHECKED against the stored execution, because an ARN that names the
/// right name under a different id names an execution this emulator never started.
pub fn resolve_durable_execution<'a>(
    store: &'a mut ComAmazonawsLambdaAwsgirapiserviceState,
    execution_arn: &str,
    region: &str,
    now: SystemTime,
) -> Result<(&'a mut FunctionRecord, String), DurableExecutionFailure> {
    let invalid = || {
        DurableExecutionFailure::InvalidArn(invalid_durable_execution_arn_message(execution_arn))
    };
    let infix = format!("/{DURABLE_EXECUTION_ARN_INFIX}/");
    let Some((function_reference, execution)) = execution_arn.split_once(infix.as_str()) else {
        return Err(invalid());
    };
    let Some((name, execution_id)) = execution.split_once('/') else {
        return Err(invalid());
    };
    if name.is_empty() || execution_id.is_empty() || execution_id.contains('/') {
        return Err(invalid());
    }
    // Each part of the composite identifier is read against the SHAPE it is: a name past the
    // maximum its own member declares, a function name past the limit the documented bare form
    // carries, and an id outside the form this service mints name no execution this emulator
    // could hold under them.
    if name.chars().count() > MAX_DURABLE_EXECUTION_NAME_CHARS || !is_minted_form(execution_id) {
        return Err(invalid());
    }
    // The function part of the identifier is a FULL function ARN qualified by the version the
    // execution runs under, and a durable execution is a resource of the Region that ARN
    // names: an ARN of any other Region addresses no execution this endpoint could resolve,
    // so it is read as the identifier it fails to be rather than looked up. Each part of that
    // ARN is read against the value this endpoint could have for it, for the reason the bound
    // constants above state.
    let addresses_this_endpoint =
        parse_function_reference(function_reference).is_some_and(|reference| {
            reference.was_arn
                && reference.region.as_deref() == Some(region)
                && reference.name.chars().count() <= MAX_FUNCTION_NAME_CHARS
                && reference.qualifier.as_deref().is_some_and(is_minted_version)
        });
    if !addresses_this_endpoint {
        return Err(invalid());
    }
    let (record, version) = resolve_function(store, function_reference, None, region, now)
        // A function this emulator does not hold — at the version the identifier names —
        // holds no execution either, and this API date names the FUNCTION as the missing
        // resource rather than the execution derived from it.
        .map_err(|_| {
            DurableExecutionFailure::FunctionAbsent(DURABLE_FUNCTION_NOT_FOUND_MESSAGE.to_string())
        })?;
    let held = record
        .durable_executions
        .get(name)
        .filter(|held| held.execution_id == execution_id && held.version == version);
    match held {
        Some(_) => Ok((record, name.to_string())),
        None => Err(DurableExecutionFailure::ExecutionAbsent(
            durable_execution_not_found_message(execution_arn),
        )),
    }
}
