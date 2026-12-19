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
//!   function ARN inside it names a partition or a Region this endpoint does not serve, or one
//!   of the two parts the infix leads is wider than the model declares the thing it names to
//!   be — so no execution of this endpoint is addressed at all: a parameter violation
//!   ([`invalid_durable_execution_arn_message`]), stated before anything is looked up;
//! * the FUNCTION the identifier names is not one this account holds at the version it names —
//!   or is not a DURABLE function at that version, which holds no durable execution either:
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
//! the infix, the function part is a FULL function ARN carrying a version, the PARTITION and
//! the Region that ARN names are the ones this endpoint serves — an ARN of any other partition
//! or Region addresses no execution this endpoint could resolve — and each of the parts the
//! model writes as an unbounded run of its alphabet is no WIDER than the thing it names may
//! be: the function's bare name ([`super::MAX_BARE_FUNCTION_NAME_LEN`]) and the execution's own
//! id ([`MAX_EXECUTION_ID_LEN`]), while the version the function part is qualified by names one
//! this endpoint could have minted ([`names_a_mintable_version`]). The EXECUTION's name is not
//! one of them: a handle carrying a name no execution was started under addresses the execution
//! that is missing, not a value that is no identifier.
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

/// What `StopDurableExecution` answers for a well-formed handle this account holds no
/// execution under: the whole sentence, naming the resource that is missing and nothing of the
/// request — not the handle the caller sent and not the ARN this service read it as.
///
/// Which sentence an operation words an absent resource with is RECORDED per operation rather
/// than derived, exactly as the sentence a listing words an unissued `Marker` with is
/// ([`super::INVALID_DURABLE_MARKER_MESSAGE`]): the stop states this one.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.stop-durable-execution-unknown-execution-rejected` and
/// `lambda.stop-durable-execution-name-past-64-chars-rejected`, where a stop naming an
/// execution the function never ran is answered `404 ResourceNotFoundException` with `Message`
/// exactly this.
pub const DURABLE_EXECUTION_DOES_NOT_EXIST_MESSAGE: &str = "Durable Execution does not exist";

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

/// Whether the function ARN `function_reference` carries names the PARTITION this endpoint
/// serves.
///
/// Every ARN this emulator mints carries that one partition
/// ([`super::runtime_version::SERVED_PARTITION`], the one statement of that fact in this
/// crate), so a durable execution of this account lives in it and nowhere else: a handle whose
/// partition field names another one addresses a resource of another partition, which this
/// endpoint could never resolve. The field is read off the ARN by the tree's one reading of
/// one (`service_common::arn`), so nothing here indexes untrusted text.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.get-durable-execution-arn-in-a-foreign-partition-rejected`, where a read of a
/// durable execution whose handle names another partition is refused rather than answered
/// with the execution of this one.
fn names_the_served_partition(function_reference: &str) -> bool {
    ::service_common::arn::parse(function_reference)
        .is_some_and(|arn| arn.partition == super::runtime_version::SERVED_PARTITION)
}

/// Whether `qualifier` names a VERSION this endpoint could have minted.
///
/// The function part of the handle is qualified by the version the execution runs under, and
/// the member's `@pattern` writes that part as `$LATEST`, its published pointer, or an
/// UNBOUNDED run of digits. A published version is a NUMBER, and this service reads one as the
/// whole number its own versions are counted in ([`super::FunctionRecord::resolved_version`] and
/// every other reading of a version qualifier in this crate parse it as a `u64`), so a run of
/// digits that is no such number is a version no function of this account could be at: the
/// handle carrying it addresses nothing this endpoint could resolve, while every digit run that
/// IS one is looked up and answers the function it fails to find.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.checkpoint-durable-execution-arn-over-1024-chars-rejected`, where a handle padded
/// out to the member's own 1024-character maximum is refused as the identifier it fails to be
/// rather than looked up.
fn names_a_mintable_version(qualifier: &str) -> bool {
    qualifier == VERSION_LATEST
        || qualifier == VERSION_LATEST_PUBLISHED
        || qualifier.parse::<u64>().is_ok()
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
    // The value has to SPLIT into the parts the identifier composes; which characters each
    // part may carry is the member's `@pattern`, walked ahead of this handler.
    if name.is_empty() || execution_id.is_empty() {
        return Err(invalid());
    }
    // …and each of those two parts is no WIDER than the model declares the thing it names to
    // be: the execution's id is the id its own operation is identified by
    // ([`MAX_EXECUTION_ID_LEN`]). The member's `@pattern` writes the part as an unbounded run,
    // so this is the one thing about its width the model states elsewhere — and a part past
    // its bound names nothing this endpoint could ever have minted, so the value is read as
    // the identifier it fails to be rather than looked up. `@length` counts characters, so the
    // part is measured in characters too.
    //
    // The execution's NAME is not bounded here: the width of the name inside the handle is not
    // part of the identifier's grammar, so a handle carrying a name wider than any execution
    // was started under addresses an execution the function does not hold — the missing
    // resource — rather than a value that is no identifier. Recorded behaviour: corpus
    // `simparity-behavioral-aws-v1`, trace
    // `lambda.stop-durable-execution-name-past-64-chars-rejected`, where a stop naming a
    // 65-character execution name is answered the not-found of the EXECUTION.
    if execution_id.chars().count() > MAX_EXECUTION_ID_LEN {
        return Err(invalid());
    }
    // The function part of the identifier is a FULL function ARN qualified by the version the
    // execution runs under, and a durable execution is a resource of the PARTITION and the
    // Region that ARN names: an ARN of any other partition or Region addresses no execution
    // this endpoint could resolve, so it is read as the identifier it fails to be rather than
    // looked up. Those two are the facts about the parts the model cannot state — its
    // `@pattern` writes the partition and the Region as unbounded runs of the ARN alphabet.
    let addresses_this_endpoint = parse_function_reference(function_reference)
        .is_some_and(|reference| {
            reference.was_arn
                && reference.region.as_deref() == Some(region)
                && reference
                    .qualifier
                    .as_deref()
                    .is_some_and(names_a_mintable_version)
                // …and the FUNCTION the ARN names is one a function could be named: the
                // handle carries the BARE name ("if you specify only the function name, it is
                // limited to 64 characters in length", `super::MAX_BARE_FUNCTION_NAME_LEN`),
                // so a wider run of the pattern's alphabet names no function this account
                // could hold and the handle addresses nothing — the same reading the
                // execution's id is given above.
                && reference.name.chars().count() <= super::MAX_BARE_FUNCTION_NAME_LEN
        })
        && names_the_served_partition(function_reference);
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
    // …and neither does a function that is not a DURABLE function at the version named: a
    // durable execution is a resource OF a function configured for durable execution ("durable
    // functions", `DurableConfig`), so a handle whose function part names a function without
    // one names no function this API could hold an execution under — the FUNCTION is the
    // missing resource, exactly as it is for a function nobody created.
    if record
        .config_of(&version)
        .is_none_or(|config| config.durable_config.is_none())
    {
        return Err(DurableExecutionFailure::FunctionAbsent(
            DURABLE_FUNCTION_NOT_FOUND_MESSAGE.to_string(),
        ));
    }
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
