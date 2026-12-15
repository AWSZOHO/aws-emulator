// SPDX-License-Identifier: CC0-1.0

//! How this plane states a refusal of a constraint the MODEL declares when one of its own
//! HANDLERS is the one applying it.
//!
//! RULE: a model-declared constraint is refused in the request-validation layer's counted
//! envelope and clause — the member path, the value the request carried and the requirement
//! that layer words, with an enumerated type's admissible values listed in the order that
//! layer's own table of them is walked — whoever applies the constraint, the boundary walk or
//! a handler of this plane. A handler therefore states no sentence of its own for one, and
//! the two handler-applied declared constraints of this crate state the same sentence the
//! layer would have: `DescribeJobExecution$jobId`'s pattern, which the handler applies
//! because the model's own text admits any value carrying an admissible prefix, and
//! `UpdateJobExecution$status`'s enumerated value set, which the handler applies to keep the
//! store's invariant local.
//!
//! The rows span what the rule generalises over: WHICH constraint class was violated (a
//! `@pattern`, an enumerated value set), WHICH operation applies it, WHICH binding carried
//! the value (a URI label, a body member) and the FORM of the rejected value (where the
//! inadmissible character sits, a wrong case, a misspelling, a single character, the empty
//! string). Each row is asserted twice: on the wire, as a device agent reads it, and on the
//! crate's own handler-applied check, which must state exactly that same sentence.

use serde_json::{json, Value};
use service_com_amazonaws_iotjobsdataplane_iotlaserthingjobmanagerexternalservice::state;

use crate::support::{error_code, error_message, Emulator};

/// The client-input error shape the device-facing operations declare
/// (`smithy_query(query="digest")`: `InvalidRequestException`, `@httpError 400`).
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The opening of the counted envelope the request-validation layer words one finding in.
const ONE_FINDING: &str = "1 validation error detected: ";

/// The expression a `jobId` refusal of a read quotes, as this plane publishes it: the
/// model's own alternation, grouped inside one pair of anchors.
const JOB_ID_EXPRESSION: &str = r"^([a-zA-Z0-9_-]+|\$next)$";

/// The order a refusal lists `JobExecutionStatus`'s admissible values in: the ascending
/// bucket of each value's own string hash, which is the order the validation layer's table of
/// them is walked and neither the model's declaration order nor a sort of the values. Pinned
/// here so the wire text is asserted independently of the code that derives it.
const STATED_STATUS_VALUE_SET: &str =
    "REMOVED, SUCCEEDED, TIMED_OUT, IN_PROGRESS, QUEUED, CANCELED, FAILED, REJECTED";

/// Which handler-applied declared constraint a row exercises.
#[derive(Debug, Clone, Copy)]
enum Applied {
    /// `DescribeJobExecution$jobId`'s `@pattern`, applied by that read's handler.
    JobIdPattern,
    /// `UpdateJobExecution$status`'s enumerated value set, applied by that update's handler.
    StatusEnumValueSet,
}

impl Applied {
    /// The member a refusal of this constraint names, as the model spells it on the wire.
    fn member(self) -> &'static str {
        match self {
            Self::JobIdPattern => "jobId",
            Self::StatusEnumValueSet => "status",
        }
    }

    /// The requirement the clause states for this constraint class.
    fn requirement(self) -> String {
        match self {
            Self::JobIdPattern => {
                format!("Member must satisfy regular expression pattern: {JOB_ID_EXPRESSION}")
            }
            Self::StatusEnumValueSet => {
                format!("Member must satisfy enum value set: [{STATED_STATUS_VALUE_SET}]")
            }
        }
    }

    /// The crate's own handler-applied check of this constraint, as the handler calls it.
    fn checked(self, value: &str) -> Result<(), String> {
        match self {
            Self::JobIdPattern => state::check_describe_job_id(value),
            Self::StatusEnumValueSet => state::check_job_execution_status(value),
        }
    }
}

/// The whole sentence a refusal of `value` at this constraint's member states.
fn refusal_message(applied: Applied, value: &str) -> String {
    format!(
        "{ONE_FINDING}Value '{value}' at '{}' failed to satisfy constraint: {}",
        applied.member(),
        applied.requirement()
    )
}

/// The request a row sends: the read addressing `value` as its `jobId` label, or the update
/// of a stored execution reporting `value` as its `status` body member.
async fn answer_of(
    emulator: &Emulator,
    applied: Applied,
    thing: &str,
    job_id: &str,
    value: &str,
) -> (u16, Value) {
    match applied {
        Applied::JobIdPattern => emulator.describe(thing, value, "").await,
        Applied::StatusEnumValueSet => {
            emulator
                .update(thing, job_id, json!({ "status": value }))
                .await
        }
    }
}

/// RULE (above): one sentence states a refused model-declared constraint, whoever applies it.
#[tokio::test]
async fn a_handler_applied_declared_constraint_is_refused_in_the_layers_envelope() {
    let emulator = Emulator::new();
    let thing = "laser-stated-constraints";
    let job_id = emulator.start_command_on(thing, None).await;
    // Nothing a row sends is admissible, so the execution it addresses must be exactly as it
    // was started once every row has been answered.
    let before = emulator.stored_execution(thing, &job_id);

    for (case, applied, value) in [
        (
            "a dot inside the read's job id",
            Applied::JobIdPattern,
            "not.a.job",
        ),
        (
            "a trailing dot on the read's job id",
            Applied::JobIdPattern,
            "job-id.",
        ),
        (
            "a colon, which only a thing name admits",
            Applied::JobIdPattern,
            "job:id",
        ),
        (
            "a status outside the enumerated type",
            Applied::StatusEnumValueSet,
            "BOGUS_STATUS",
        ),
        (
            "a status in the wrong case",
            Applied::StatusEnumValueSet,
            "in_progress",
        ),
        (
            "a misspelled status",
            Applied::StatusEnumValueSet,
            "SUCCEDED",
        ),
        ("a one-character status", Applied::StatusEnumValueSet, "Q"),
    ] {
        let expected = refusal_message(applied, value);

        let (status, body) = answer_of(&emulator, applied, thing, &job_id, value).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_REQUEST,
            "case {case:?}: expected the body to name {INVALID_REQUEST:?}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );

        // The handler's own check of the same constraint states that same sentence, so the
        // handler adds no wording of its own to the one the layer reports a declared
        // constraint in.
        let checked = applied.checked(value);
        assert_eq!(
            checked.as_ref().err().map(String::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected the handler's check to state {expected:?}, got {checked:?}"
        );
    }

    // Every admissible value of the same members is still admitted: the shared wording is
    // reached only by a value its constraint rejects.
    for (case, applied, value) in [
        ("the read's label itself", Applied::JobIdPattern, "$next"),
        (
            "a job id of the characters the member admits",
            Applied::JobIdPattern,
            "a_job-id-9",
        ),
        (
            "a status the enumerated type declares",
            Applied::StatusEnumValueSet,
            "IN_PROGRESS",
        ),
    ] {
        let checked = applied.checked(value);
        assert!(
            checked.is_ok(),
            "case {case:?}: {value:?} is admissible, got {checked:?}"
        );
    }

    let after = emulator.stored_execution(thing, &job_id);
    assert_eq!(
        after, before,
        "a refused request must leave the execution as it was, got {after:?} from {before:?}"
    );
}
