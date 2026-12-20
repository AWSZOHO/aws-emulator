// SPDX-License-Identifier: CC0-1.0

//! The refusals a BACKUP-JOB START states about the windows and the index it is asked for:
//! for each condition, the `Code` AWS Backup numbers it with, the fixed sentence it states it
//! in, and what it carries in `Context`.
//!
//! # The rules this module implements
//!
//! Every client-input error of this service declares `{Code, Message, Type, Context}`
//! (`smithy_query(query="shape", shape="InvalidParameterValueException")`), and AWS Backup
//! fills them per CONDITION rather than per member, exactly as the copy-job start's conditions
//! are filled (`super::copy_job_start`): `Code` is the token of the condition, `Message` is
//! that condition's sentence, and `Context` carries the LIMIT the condition was decided
//! against where the condition has one — the same reading as the lifecycle interval's
//! ([`super::rejected_lifecycle`], whose `Context` is the number of days it requires).
//!
//! Three conditions live here:
//!
//! * a window stated BELOW the minimum documented for that member is its own condition, stated
//!   with that condition's token, a sentence that names the member and the minimum, and that
//!   same minimum in `Context` ([`rejected_window_below_minimum`]) — rather than the range
//!   sentence a value outside the documented span earns, which states a span and nothing a
//!   client can branch on;
//! * a completion window that leaves no room beyond the start window is a condition BETWEEN the
//!   two members: a backup "must complete, or else Backup will cancel the job", and the
//!   completion window "does not add additional time for StartWindowMinutes" (the model's docs
//!   for the pair), so a completion window that is not at least
//!   [`MIN_COMPLETE_WINDOW_OVER_START_MINUTES`] minutes past the start window leaves a job that
//!   cannot run ([`rejected_complete_window_minutes`]);
//! * an `Index` outside the set the model lists is that member's own condition
//!   ([`rejected_index_value`]), stated with its token and its fixed sentence rather than with
//!   the boundary's constraint report, which carries neither (it is answered ahead of that
//!   boundary — `crate::ops::start_backup_job::refused_at_the_boundary`).

use super::InvalidParameterValueException;

/// `Code` for "a backup window is below the minimum documented for that member".
///
/// AWS Backup numbers a condition by the class it is refused in and the member of the call it
/// was decided on, as [`super::ERROR_CODE_COPY_RECOVERY_POINT_ARN_INVALID`] explains; this is
/// the token the parameter-value refusal of a start window below its floor carries.
pub const ERROR_CODE_WINDOW_BELOW_MINIMUM: &str = "ERROR_3006";

/// The sentence AWS states for that condition, over `member` and the `minimum` it was judged
/// against.
///
/// Two sentences: the condition, then the limit it was decided against. The member's NAME and
/// the minimum are its only variable parts — both read from the member being judged and the
/// floor documented for it — and the rest is fixed text, so a client that string-matches the
/// condition matches one form whichever window was refused.
#[must_use]
pub fn window_below_minimum_message(member: &str, minimum: i64) -> String {
    format!("{member} parameter is below minimum value. {member} minimum value is: {minimum} minutes")
}

/// The modelled refusal for a window below the minimum documented for `member` — see
/// [`window_below_minimum_message`], with that condition's own token and the minimum in
/// `Context`.
///
/// `Context` carries the violated limit as a bare string, as the lifecycle interval's refusal
/// carries the interval it requires ([`super::rejected_lifecycle`]), so a client surfaces the
/// limit without parsing the sentence.
#[must_use]
pub fn rejected_window_below_minimum(member: &str, minimum: i64) -> InvalidParameterValueException {
    InvalidParameterValueException {
        code: Some(ERROR_CODE_WINDOW_BELOW_MINIMUM.to_string()),
        message: Some(window_below_minimum_message(member, minimum)),
        context: Some(minimum.to_string()),
        ..Default::default()
    }
}

/// How far past the start window a backup job's completion window has to reach, in minutes.
///
/// The span between the two members, which the sentence
/// [`MESSAGE_COMPLETE_WINDOW_BELOW_START`] states: a completion window "begins counting down
/// from when the backup was scheduled" and "does not add additional time for
/// StartWindowMinutes" (the model's doc for `CompleteWindowMinutes`), so the two windows are
/// measured from the same instant and the job has only what the completion window leaves
/// beyond the start window to run in. The amount is the service's own, not a modelled
/// constraint.
pub const MIN_COMPLETE_WINDOW_OVER_START_MINUTES: i64 = 60;

/// The sentence AWS states for "the completion window leaves no room beyond the start window"
/// — FIXED text: it names the two members and the span it requires between them, and nothing
/// from the request.
pub const MESSAGE_COMPLETE_WINDOW_BELOW_START: &str =
    "CompleteWindowMinutes must be at least 60 minutes greater than StartWindowMinutes";

/// `Code` for that condition — the token on the completion-window member, numbered beside the
/// start window's own ([`ERROR_CODE_WINDOW_BELOW_MINIMUM`]).
pub const ERROR_CODE_COMPLETE_WINDOW_BELOW_START: &str = "ERROR_3007";

/// The modelled refusal for a backup job whose completion window is not at least
/// [`MIN_COMPLETE_WINDOW_OVER_START_MINUTES`] minutes past its start window, or `None` when it
/// is (including a call that states only one of the two).
///
/// The condition is BETWEEN the two members, so it is asked only of a request that states
/// both: a request that leaves either unstated states no pair to measure, and the window the
/// service fills in for it is its own rather than the caller's. `Context` is unset — the
/// sentence already states the span, and there is no limit read off the request to carry.
///
/// Checked arithmetic: a start window at the far end of the type still has a sum to compare
/// against, and one no `i64` can express leaves no completion window that could clear it.
#[must_use]
pub fn rejected_complete_window_minutes(
    start_window_minutes: Option<i64>,
    complete_window_minutes: Option<i64>,
) -> Option<InvalidParameterValueException> {
    let (start, complete) = (start_window_minutes?, complete_window_minutes?);
    let required = start.checked_add(MIN_COMPLETE_WINDOW_OVER_START_MINUTES);
    if required.is_some_and(|required| complete >= required) {
        return None;
    }
    Some(InvalidParameterValueException {
        code: Some(ERROR_CODE_COMPLETE_WINDOW_BELOW_START.to_string()),
        message: Some(MESSAGE_COMPLETE_WINDOW_BELOW_START.to_string()),
        ..Default::default()
    })
}

/// `Code` for "the `Index` a backup job start names is not one the model lists" — the
/// parameter-value token on that member.
pub const ERROR_CODE_INDEX_INVALID: &str = "ERROR_3409";

/// The sentence AWS states for that condition — FIXED text: it names the member and neither
/// the value it refused nor the set it admits, where the boundary's own constraint report
/// states both, as this service words its other value conditions
/// ([`super::MESSAGE_BACKUP_VAULT_ARN_INVALID`]).
pub const MESSAGE_INDEX_INVALID: &str = "Invalid Index value";

/// The modelled refusal for an `Index` outside the set the model lists (`ENABLED | DISABLED`,
/// `smithy_query(query="shape", shape="Index")`) — see [`MESSAGE_INDEX_INVALID`], with that
/// condition's own token. `Context` is unset: AWS states nothing there for this condition.
#[must_use]
pub fn rejected_index_value() -> InvalidParameterValueException {
    InvalidParameterValueException {
        code: Some(ERROR_CODE_INDEX_INVALID.to_string()),
        message: Some(MESSAGE_INDEX_INVALID.to_string()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the completion window has to reach at least the span past the start window the
    /// condition states, and the pair is judged only where the request states both.
    #[test]
    fn a_completion_window_clears_the_start_window_by_the_stated_span() {
        // (case, StartWindowMinutes, CompleteWindowMinutes, is it refused?)
        let cases: Vec<(&str, Option<i64>, Option<i64>, bool)> = vec![
            ("neither window stated", None, None, false),
            ("only a start window", Some(600), None, false),
            ("only a completion window", None, Some(1), false),
            ("exactly the span past the start window", Some(60), Some(120), false),
            ("one minute short of the span", Some(60), Some(119), true),
            ("equal windows", Some(600), Some(600), true),
            ("a completion window below the start window", Some(600), Some(60), true),
            ("far past the span", Some(60), Some(52_560_000), false),
            ("a start window the type cannot add the span to", Some(i64::MAX), Some(i64::MAX), true),
        ];
        for (case, start, complete, refused) in cases {
            let answered = rejected_complete_window_minutes(start, complete);
            assert_eq!(
                answered.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answered:?}"
            );
            if let Some(refusal) = answered {
                assert_eq!(
                    (refusal.code.as_deref(), refusal.message.as_deref(), refusal.context.as_deref()),
                    (
                        Some(ERROR_CODE_COMPLETE_WINDOW_BELOW_START),
                        Some(MESSAGE_COMPLETE_WINDOW_BELOW_START),
                        None,
                    ),
                    "case {case:?}: expected the condition's token and fixed sentence"
                );
            }
        }
    }

    /// RULE: the below-minimum sentence names the member it was stated for and the minimum
    /// that member was judged against, and carries that minimum in `Context`.
    #[test]
    fn a_below_minimum_window_states_the_member_and_its_minimum() {
        for (member, minimum) in [
            ("StartWindowMinutes", super::super::MIN_START_WINDOW_MINUTES),
            ("CompleteWindowMinutes", 0),
            ("CompletionWindowMinutes", 0),
        ] {
            let refusal = rejected_window_below_minimum(member, minimum);
            assert_eq!(
                (
                    refusal.code.as_deref(),
                    refusal.message.as_deref(),
                    refusal.context.as_deref(),
                ),
                (
                    Some(ERROR_CODE_WINDOW_BELOW_MINIMUM),
                    Some(
                        format!(
                            "{member} parameter is below minimum value. {member} minimum value \
                             is: {minimum} minutes"
                        )
                        .as_str(),
                    ),
                    Some(minimum.to_string().as_str()),
                ),
                "case {member:?} below {minimum}: expected the condition's token, sentence and \
                 Context"
            );
        }
    }
}
