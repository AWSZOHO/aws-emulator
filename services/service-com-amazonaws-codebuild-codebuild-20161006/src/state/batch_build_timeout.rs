// SPDX-License-Identifier: CC0-1.0

//! The window the wait a BATCH build gives each of its builds is held to.
//!
//! `StartBuildBatchInput$buildTimeoutInMinutesOverride` "overrides the build timeout specified
//! in the batch build project", and CodeBuild holds that override to a window of its own, a
//! shorter one than the `BuildTimeOut` shape the member targets declares
//! (`smithy_query(query="shape",shape="BuildTimeOut")`: `@range(min: 5, max: 2160)`): recorded
//! behaviour refuses 2160 minutes there, stating a ceiling of 480. The member is therefore
//! taken out of the boundary walk (`skip_validation` on the input's shape in
//! `crate::ops::types`) and judged here, so ONE window decides both bounds and a value past the
//! ceiling is refused with the ceiling the service enforces rather than with the shape's.
//!
//! The REFUSAL is the framework's own constraint rendering — recorded behaviour for this member
//! names the member, quotes the value the request sent and states the bound it broke — and it
//! is built from the framework's own clause and envelope rather than spelled here, so a value
//! this module refuses reads exactly as one the boundary walk refuses at any other bounded
//! member.

use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::{Violation, ViolationKind};

/// The name the model gives the member that overrides, for one batch build, how long each of
/// its builds may run.
pub const BATCH_BUILD_TIMEOUT_OVERRIDE_MEMBER: &str = "buildTimeoutInMinutesOverride";

/// The shortest wait that override may state, in minutes — the floor the model puts on the
/// shape the member targets (`BuildTimeOut`, `@range(min: 5, max: 2160)`), which recorded
/// behaviour states for a value under it.
pub const BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES: i32 = 5;

/// The longest wait that override may state, in minutes: the 8 hours CodeBuild enforces for the
/// builds of a batch, which is shorter than the shape's own ceiling — recorded behaviour refuses
/// a value of 2160 minutes there and states this bound.
pub const BATCH_BUILD_TIMEOUT_OVERRIDE_MAX_MINUTES: i32 = 480;

/// Why `minutes` cannot be the wait a batch build gives each of its builds, as the message the
/// modelled `InvalidInputException` carries — or `None` when it can.
///
/// The sentence is the constraint report the framework words for a bounded member: the position
/// the model gives the member, the value the request sent and the bound it broke, inside the
/// shared envelope. Both the clause and the envelope come from the framework, so nothing of the
/// wording is spelled here and the bound stated is the one this module enforces.
#[must_use]
pub fn batch_build_timeout_override_violation(minutes: i32) -> Option<String> {
    let kind = if minutes < BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES {
        ViolationKind::MinValue(BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES.to_string())
    } else if minutes > BATCH_BUILD_TIMEOUT_OVERRIDE_MAX_MINUTES {
        ViolationKind::MaxValue(BATCH_BUILD_TIMEOUT_OVERRIDE_MAX_MINUTES.to_string())
    } else {
        return None;
    };
    let clause = Violation {
        path: path::member(BATCH_BUILD_TIMEOUT_OVERRIDE_MEMBER),
        kind,
        value: Some(minutes.to_string()),
        sensitive: false,
    }
    .message();
    ::service_common::validation_message::envelope_over(&[clause])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a wait inside the window is served, and one outside it is refused with the
    /// framework's constraint report — the member, the value the request sent and the bound it
    /// broke — whichever bound it broke.
    ///
    /// The rows span what the rule generalises over: each published bound, one minute inside
    /// each, one minute outside each, a value far past the ceiling (the shape's own, which this
    /// window is shorter than) and a value no wait can be at all.
    #[test]
    fn a_wait_outside_the_window_is_refused_stating_the_bound_it_broke() {
        for served in [
            BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES,
            BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES + 1,
            BATCH_BUILD_TIMEOUT_OVERRIDE_MAX_MINUTES - 1,
            BATCH_BUILD_TIMEOUT_OVERRIDE_MAX_MINUTES,
        ] {
            let stated = batch_build_timeout_override_violation(served);
            assert_eq!(
                stated, None,
                "case {served}: a wait inside the window must be served, got {stated:?}"
            );
        }

        // (the wait, the requirement the clause must state)
        let refused: [(i32, String); 5] = [
            (
                BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES - 1,
                format!(
                    "Member must have value greater than or equal to \
                     {BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES}"
                ),
            ),
            (
                0,
                format!(
                    "Member must have value greater than or equal to \
                     {BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES}"
                ),
            ),
            (
                -1,
                format!(
                    "Member must have value greater than or equal to \
                     {BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES}"
                ),
            ),
            (
                BATCH_BUILD_TIMEOUT_OVERRIDE_MAX_MINUTES + 1,
                format!(
                    "Member must have value less than or equal to \
                     {BATCH_BUILD_TIMEOUT_OVERRIDE_MAX_MINUTES}"
                ),
            ),
            (
                2160,
                format!(
                    "Member must have value less than or equal to \
                     {BATCH_BUILD_TIMEOUT_OVERRIDE_MAX_MINUTES}"
                ),
            ),
        ];
        for (minutes, requirement) in refused {
            let stated = batch_build_timeout_override_violation(minutes)
                .unwrap_or_else(|| panic!("case {minutes}: expected a refusal"));
            assert_eq!(
                stated,
                format!(
                    "1 validation error detected: Value '{minutes}' at \
                     '{BATCH_BUILD_TIMEOUT_OVERRIDE_MEMBER}' failed to satisfy constraint: \
                     {requirement}"
                ),
                "case {minutes}: expected the framework's constraint report, got {stated:?}"
            );
        }
    }
}
