// SPDX-License-Identifier: CC0-1.0

//! What a RUN of an Automated Reasoning policy test reports: the finding the run reached,
//! the result those findings aggregate to, and whether the run passed the result the test
//! expects.
//!
//! One file per concern of this service's store: the run's record and its lifecycle live
//! with the rest of the Automated Reasoning family
//! ([`super::automated_reasoning_policies`]), the projection of a run onto the
//! `AutomatedReasoningPolicyTestResult` a read reports lives in [`super::projections`], and
//! what a completed run reports as its OUTCOME is decided here.
//!
//! What this emulator can and cannot answer. A test carries `guardContent`, "the output
//! content to be validated by the policy, typically representing a foundation model
//! response" (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestCase")`): prose.
//! Amazon Bedrock validates it by TRANSLATING that prose into logic with a model and then
//! deciding the translated claims against the policy with a solver. The translation is model
//! work no in-process evaluation performs, and reading the prose for keywords instead would
//! report a verdict nothing decided — so this emulator translates nothing, and reports the
//! outcome the model defines for exactly that: `noTranslations`, which "identifies that some
//! or all of the input prompt wasn't translated into logic"
//! (`smithy_query(query="shape",shape="AutomatedReasoningCheckFinding")`), aggregating to
//! `NO_TRANSLATION`.
//!
//! What IS decided from stored state is the run's verdict: `testRunResult` compares the
//! result the run reached with the `expectedAggregatedFindingsResult` the test was stored
//! with, so a caller polling a run reads a terminal PASSED or FAILED that follows from the
//! test it created. A run the clock still owes its completion reports none of the three
//! members, because it has reached nothing yet.

use crate::ops::types::{
    AutomatedReasoningCheckFinding, AutomatedReasoningCheckNoTranslationsFinding,
};

/// `AutomatedReasoningCheckResult$NO_TRANSLATION` — nothing of the content was translated
/// into logic (`smithy_query(query="shape",shape="AutomatedReasoningCheckResult")`).
pub const CHECK_RESULT_NO_TRANSLATION: &str = "NO_TRANSLATION";

/// `AutomatedReasoningPolicyTestRunResult$PASSED` — the run's aggregated result is the one
/// the test expects
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestRunResult")`).
pub const TEST_RUN_RESULT_PASSED: &str = "PASSED";

/// `AutomatedReasoningPolicyTestRunResult$FAILED` — it is not.
pub const TEST_RUN_RESULT_FAILED: &str = "FAILED";

/// What a completed run of one test reported: the findings it reached and the result they
/// aggregate to.
#[derive(Debug, Clone)]
pub struct AutomatedReasoningPolicyCheck {
    /// The `AutomatedReasoningCheckResult` the findings aggregate to.
    pub result: &'static str,
    /// The `testFindings` of the run — one finding per checked content, since one test
    /// carries one piece of content to validate.
    pub findings: Vec<AutomatedReasoningCheckFinding>,
}

impl AutomatedReasoningPolicyCheck {
    /// The `testRunResult` a run of a test whose `expectedAggregatedFindingsResult` is
    /// `expected` reports: PASSED when the run reached the result the test expects, FAILED
    /// when it did not.
    ///
    /// The ONE use the expected result is put to: it decides whether the run passed, never
    /// what the run found.
    #[must_use]
    pub fn test_run_result(&self, expected: &str) -> &'static str {
        if self.result == expected {
            TEST_RUN_RESULT_PASSED
        } else {
            TEST_RUN_RESULT_FAILED
        }
    }
}

/// What a completed run of a policy test reports: the modelled no-translation finding, for
/// the reason this module's documentation states — the prose a test carries is translated
/// into logic by a model, which this emulator does not run, so nothing of it was translated.
///
/// Stated here rather than in the projection so every surface that reports a run's outcome
/// reports one outcome, and so the day a translation exists there is ONE place that decides
/// what a run found.
#[must_use]
pub fn automated_reasoning_policy_check() -> AutomatedReasoningPolicyCheck {
    AutomatedReasoningPolicyCheck {
        result: CHECK_RESULT_NO_TRANSLATION,
        findings: vec![AutomatedReasoningCheckFinding::noTranslations(
            AutomatedReasoningCheckNoTranslationsFinding::default(),
        )],
    }
}
