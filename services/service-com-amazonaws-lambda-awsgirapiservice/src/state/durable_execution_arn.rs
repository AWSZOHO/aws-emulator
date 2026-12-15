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
//! * the value is not that form — it does not split into the parts the identifier composes, the
//!   function ARN inside it names a Region this endpoint does not serve, or one of the two
//!   parts the infix leads is wider than the model declares the thing it names to be — so no
//!   execution of this endpoint is addressed at all: a parameter violation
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
//! The FORM the member declares — its `@length(min: 1, max: 1024)` and its `@pattern`
//! (`smithy_query(query="shape",shape="DurableExecutionArn")`) — never reaches this module:
//! the framework's own boundary walk refuses a value outside it ahead of every handler, as the
//! modelled constraint violation it is. So the pattern already settles what each part of the
//! identifier may carry: the partition, the Region, the twelve-digit account, the function's
//! name, the version the execution runs under (`$LATEST`, its published pointer, or a run of
//! digits), the execution's name and the execution's own id.
//!
//! What is read HERE is only what the model cannot state: the value splits into those parts at
//! the infix, the function part is a FULL function ARN carrying a version, the Region that
//! ARN names is the one this endpoint serves — an ARN of any other Region addresses no
//! execution this endpoint could resolve — and each of the two parts the infix leads is no
//! WIDER than the model declares the thing it names to be
//! ([`MAX_EXECUTION_NAME_LEN`], [`MAX_EXECUTION_ID_LEN`]).
//!
//! Nothing beyond that is a parameter violation. The widths the parts happen to have in the
//! values this service MINTS are not part of the identifier's grammar, so an ARN whose parts
//! are within their declared widths is looked UP however those parts are written — and a
//! function this account does not hold at the version named is the missing resource, whatever
//! the shape of the execution name and id carried with it.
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

/// The widest the EXECUTION NAME part of a `DurableExecutionArn` may be written: the
/// `@length` maximum the model gives the member that name is submitted and reported under
/// (`smithy_query(query="shape",shape="DurableExecutionName")` — 1..64).
///
/// The composite identifier carries the execution's own name, so the name inside it is the
/// same value that member holds: a wider run of the pattern's alphabet is a name no execution
/// of this endpoint was ever started under, however the pattern spells the part.
pub const MAX_EXECUTION_NAME_LEN: usize = 64;

/// The widest the EXECUTION ID part of a `DurableExecutionArn` may be written: the `@length`
/// maximum the model gives the id an operation of an execution is identified by
/// (`smithy_query(query="shape",shape="Operation")`, `Operation$Id` — 1..64).
///
/// The execution's own operation IS the execution
/// ([`crate::ops::get_durable_execution_state`] reports it under exactly this id), so the id
/// the identifier ends in is bounded by the member that reports it: a wider run is an id no
/// execution of this endpoint was ever minted under.
///
/// Counted in CHARACTERS, the way `@length` counts a string — which is why this is not the same
/// constant as `super::durable_callbacks`'s own 64-wide bound on `OperationUpdate$OperationId`:
/// that one bounds a run of BYTES being split out of an opaque token, a different member read a
/// different way. Neither is a restatement of the other.
pub const MAX_EXECUTION_ID_LEN: usize = 64;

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
    // The value has to SPLIT into the parts the identifier composes; which characters each
    // part may carry is the member's `@pattern`, walked ahead of this handler.
    if name.is_empty() || execution_id.is_empty() {
        return Err(invalid());
    }
    // …and each of those two parts is no WIDER than the model declares the thing it names to
    // be: the execution's name is the member's own value ([`MAX_EXECUTION_NAME_LEN`]) and the
    // execution's id is the id its own operation is identified by ([`MAX_EXECUTION_ID_LEN`]).
    // The member's `@pattern` writes both parts as unbounded runs, so this is the one thing
    // about their width the model states elsewhere — and a part past its bound names nothing
    // this endpoint could ever have minted, so the value is read as the identifier it fails to
    // be rather than looked up. `@length` counts characters, so the parts are measured in
    // characters too.
    if name.chars().count() > MAX_EXECUTION_NAME_LEN
        || execution_id.chars().count() > MAX_EXECUTION_ID_LEN
    {
        return Err(invalid());
    }
    // The function part of the identifier is a FULL function ARN qualified by the version the
    // execution runs under, and a durable execution is a resource of the Region that ARN
    // names: an ARN of any other Region addresses no execution this endpoint could resolve,
    // so it is read as the identifier it fails to be rather than looked up. That Region is the
    // one fact about the parts the model cannot state.
    let addresses_this_endpoint =
        parse_function_reference(function_reference).is_some_and(|reference| {
            reference.was_arn
                && reference.region.as_deref() == Some(region)
                && reference.qualifier.is_some()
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
