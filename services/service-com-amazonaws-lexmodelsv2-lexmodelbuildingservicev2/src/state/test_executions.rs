// SPDX-License-Identifier: CC0-1.0

//! The test set executions this control plane holds: what `StartTestExecution` records, what
//! the run of a test set writes onto that record, and what `DescribeTestExecution` and
//! `ListTestExecutions` serve out of it.
//!
//! One record per execution, keyed by the `testExecutionId` the start minted. Every member a
//! read reports is held on that record ([`TestExecution::summary`]) — the test set the
//! execution runs, the name that set carried when it started, the target it runs against, the
//! API mode and the modality it was started with, its status, the reasons it failed and the
//! instants it was created and last updated at — so a read states what the store holds and
//! nothing it invented.
//!
//! An execution is STARTED [`TEST_EXECUTION_STATUS_PENDING`] and then RUN: the turns of its
//! test set are driven against the target bot through the Amazon Lex V2 runtime of this
//! emulator ([`super::test_execution_run`]), which moves it to
//! [`TEST_EXECUTION_STATUS_IN_PROGRESS`] while the turns are being taken and leaves it
//! [`TEST_EXECUTION_STATUS_COMPLETED`] once every turn has been taken. What each turn came to
//! is kept beside it ([`TestExecution::results`]), one modelled `UtteranceLevelTestResultItem`
//! per turn of the set, so the execution's status is backed by the turns that were actually
//! taken.
//!
//! The map is BOUNDED in both directions a caller can grow it: at most
//! [`TEST_EXECUTIONS_RUNNING_QUOTA`] executions may be running at once, which is the quota a
//! start past it reports, and the history holds at most [`TEST_EXECUTIONS_HELD`] records — a
//! start makes room by dropping the executions that finished longest ago, since this model
//! declares no operation that deletes one. No read adds or drops a record.

use super::*;
use crate::ops::types::{
    TestExecutionSummary, TestExecutionTarget, UtteranceLevelTestResultItem,
};

/// Every member of the modelled `TestExecutionSortAttribute` enum
/// (`smithy_query(query="shape",shape="TestExecutionSortAttribute")`), which is what a
/// `ListTestExecutions` request may name: a value outside this set is not a member of the
/// enum at all. Which of them the listing actually sorts by is
/// [`SUPPORTED_TEST_EXECUTION_SORT_ATTRIBUTES`].
pub const TEST_EXECUTION_SORT_ATTRIBUTES: [&str; 2] = ["TestSetName", "CreationDateTime"];

/// The attributes `ListTestExecutions` SORTS BY — the subset of
/// [`TEST_EXECUTION_SORT_ATTRIBUTES`] this listing supports, and the order a listing that
/// asks for none is returned in (the first).
///
/// The sort member's own documentation is what bounds it:
/// `smithy_query(query="doc",shape="TestExecutionSortBy",member="attribute")` says it
/// "Specifies whether to sort the test set executions by the date and time at which the test
/// sets were created" — the creation instant and nothing else — so the other member of the
/// enum is a value the listing does not support, and asking for it is refused
/// ([`sort_by_attribute_not_supported`]) rather than served in some arbitrary order.
pub const SUPPORTED_TEST_EXECUTION_SORT_ATTRIBUTES: [&str; 1] = ["CreationDateTime"];

/// `TestExecutionStatus` members this crate names. The full modelled set is
/// `smithy_query(query="shape",shape="TestExecutionStatus")`: Pending | Waiting | InProgress |
/// Completed | Failed | Stopping | Stopped. This is the one a start records: nothing of the
/// test set has been taken yet.
pub const TEST_EXECUTION_STATUS_PENDING: &str = "Pending";

/// See [`TEST_EXECUTION_STATUS_PENDING`]: the status of an execution whose turns are being
/// taken against the target bot.
pub const TEST_EXECUTION_STATUS_IN_PROGRESS: &str = "InProgress";

/// See [`TEST_EXECUTION_STATUS_PENDING`]: the status of an execution every turn of which has
/// been taken, whatever each turn came to — a turn whose outcome did not match what the test
/// set expected is a result of the execution, not a failure of it.
pub const TEST_EXECUTION_STATUS_COMPLETED: &str = "Completed";

/// See [`TEST_EXECUTION_STATUS_PENDING`]: the status of an execution whose run did not get
/// through the test set, which is what [`TestExecution::failure_reasons`] states the reason
/// for.
pub const TEST_EXECUTION_STATUS_FAILED: &str = "Failed";

/// Every member of the modelled `TestResultMatchStatus` enum
/// (`smithy_query(query="shape",shape="TestResultMatchStatus")`), which is what a turn's
/// result carries for each thing the execution compared.
pub const TEST_RESULT_MATCHED: &str = "Matched";
/// See [`TEST_RESULT_MATCHED`]: the expected and the actual output differ.
pub const TEST_RESULT_MISMATCHED: &str = "Mismatched";
/// See [`TEST_RESULT_MATCHED`]: the turn could not be taken at all, so there is no actual
/// output to compare.
pub const TEST_RESULT_EXECUTION_ERROR: &str = "ExecutionError";

/// How many test set executions this account may have RUNNING at once.
///
/// A CHOSEN bound — AWS publishes a test-execution quota per account but this model states
/// none — and the one the modelled `ServiceQuotaExceededException` reports: a start made while
/// this many executions are still running records none. It is charged against the executions
/// that have not reached a terminal status ([`TestExecution::is_running`]) rather than against
/// the history, so an account that waits for its runs to finish is never permanently refused,
/// and it is also what bounds the runs in flight.
pub const TEST_EXECUTIONS_RUNNING_QUOTA: usize = 10;

/// How many test set executions this account's history holds.
///
/// A CHOSEN bound, and the one that keeps the store from growing without end: this model
/// declares no operation that DELETES a test execution, so a start that would record one past
/// this drops the oldest execution that has finished to make room
/// ([`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::room_for_test_execution`]). An
/// execution still running is never dropped, which [`TEST_EXECUTIONS_RUNNING_QUOTA`] keeps
/// well inside this.
pub const TEST_EXECUTIONS_HELD: usize = 100;

/// A test set execution, as the start recorded it, the run wrote onto it and the
/// test-execution reads serve it.
#[derive(Debug, Clone)]
pub struct TestExecution {
    pub test_execution_id: String,
    /// The test set the execution ran, and the name that set carried when it was started:
    /// a listing reports both, and the name is held beside the id because an execution
    /// states the set it ran as it ran it.
    pub test_set_id: String,
    pub test_set_name: String,
    /// The bot the execution ran against, exactly as the start specified it.
    pub target: TestExecutionTarget,
    pub api_mode: String,
    /// The modality the start asked for — `None` where it asked for none, which is not the
    /// same as a modality this service chose.
    pub test_execution_modality: Option<String>,
    pub test_execution_status: String,
    /// Why the execution did not get through its test set — empty for an execution that has
    /// none to report, which is what a read of it then omits.
    pub failure_reasons: Vec<String>,
    /// What each turn of the test set came to when it was taken against the target, one entry
    /// per turn in the order the set lays them out. Written by the run
    /// ([`super::test_execution_run`]) and nothing else.
    pub results: Vec<UtteranceLevelTestResultItem>,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
}

impl TestExecution {
    /// The execution a start records: pending, against the target and test set the request
    /// named, with nothing of the set taken yet.
    ///
    /// Every member comes from the REQUEST (the target, the API mode and the modality) or
    /// from the test set the request named (its id and the name it carries now), so nothing
    /// here is invented.
    #[must_use]
    pub fn started(
        test_execution_id: String,
        test_set_id: String,
        test_set_name: String,
        target: TestExecutionTarget,
        api_mode: String,
        test_execution_modality: Option<String>,
        now: SystemTime,
    ) -> Self {
        Self {
            test_execution_id,
            test_set_id,
            test_set_name,
            target,
            api_mode,
            test_execution_modality,
            test_execution_status: TEST_EXECUTION_STATUS_PENDING.to_string(),
            failure_reasons: Vec::new(),
            results: Vec::new(),
            creation_date_time: now,
            last_updated_date_time: now,
        }
    }

    /// This execution as a `ListTestExecutions` summary entry.
    #[must_use]
    pub fn summary(&self) -> TestExecutionSummary {
        TestExecutionSummary {
            test_execution_id: Some(self.test_execution_id.clone()),
            creation_date_time: Some(to_date_time(self.creation_date_time)),
            last_updated_date_time: Some(to_date_time(self.last_updated_date_time)),
            test_execution_status: Some(self.test_execution_status.clone()),
            test_set_id: Some(self.test_set_id.clone()),
            test_set_name: Some(self.test_set_name.clone()),
            target: Some(self.target.clone()),
            api_mode: Some(self.api_mode.clone()),
            test_execution_modality: self.test_execution_modality.clone(),
        }
    }

    /// Move the execution to `status`, stamping the instant it moved: the run reports where it
    /// has got to through here, so `lastUpdatedDateTime` is the instant of the last thing that
    /// happened to the execution rather than of whoever read it.
    pub fn report_status(&mut self, status: &str, reasons: Vec<String>, now: SystemTime) {
        self.test_execution_status = status.to_string();
        self.failure_reasons = reasons;
        self.last_updated_date_time = now;
    }

    /// Is this execution still running — in a status its own run owes something further from?
    ///
    /// The two statuses the run itself writes before it is done
    /// ([`TEST_EXECUTION_STATUS_PENDING`] and [`TEST_EXECUTION_STATUS_IN_PROGRESS`]); every
    /// other member of the modelled enum is one nothing further is owed from.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.test_execution_status == TEST_EXECUTION_STATUS_PENDING
            || self.test_execution_status == TEST_EXECUTION_STATUS_IN_PROGRESS
    }
}

impl ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State {
    /// Is there room for one more test set execution, and if the history is full, make it.
    ///
    /// `false` where [`TEST_EXECUTIONS_RUNNING_QUOTA`] executions are already running, which is
    /// the quota a start past it reports; otherwise the history is brought inside
    /// [`TEST_EXECUTIONS_HELD`] by dropping the executions that finished longest ago — this
    /// model declares no operation that deletes one, so that is what keeps the store bounded —
    /// and an execution still running is never dropped.
    ///
    /// Called by the START, which is where the store grows; no read drops anything.
    pub fn room_for_test_execution(&mut self) -> bool {
        let running = self
            .test_executions
            .values()
            .filter(|execution| execution.is_running())
            .count();
        if running >= TEST_EXECUTIONS_RUNNING_QUOTA {
            return false;
        }
        while self.test_executions.len() >= TEST_EXECUTIONS_HELD {
            let Some(oldest) = self
                .test_executions
                .values()
                .filter(|execution| !execution.is_running())
                .min_by(|left, right| {
                    left.last_updated_date_time
                        .cmp(&right.last_updated_date_time)
                        .then_with(|| left.test_execution_id.cmp(&right.test_execution_id))
                })
                .map(|execution| execution.test_execution_id.clone())
            else {
                return false;
            };
            self.test_executions.remove(&oldest);
        }
        true
    }

    /// Mint an unused `testExecutionId`, from the same counter and in the same
    /// `[0-9A-Z]{10}` space [`Self::mint_bot_id`] draws from, checked against the stored
    /// executions before it is handed out.
    pub fn mint_test_execution_id(&mut self) -> String {
        loop {
            self.id_seq += 1;
            let candidate = render_id(self.id_seq);
            if !self.test_executions.contains_key(&candidate) {
                return candidate;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! What bounds this store, over a table spanning what the rule generalises over. The
    //! operations that read and write it are driven end to end in
    //! `tests/all/test_execution_start.rs`.

    use super::*;

    /// One stored execution in `status`, last updated `ago` seconds before now.
    fn stored(id: &str, status: &str, ago: u64) -> TestExecution {
        let now = SystemTime::now();
        let mut execution = TestExecution::started(
            id.to_string(),
            "TESTSET001".to_string(),
            "Set".to_string(),
            TestExecutionTarget::default(),
            "NonStreaming".to_string(),
            None,
            now - Duration::from_secs(ago),
        );
        execution.test_execution_status = status.to_string();
        execution.last_updated_date_time = now - Duration::from_secs(ago);
        execution
    }

    /// A store holding `executions`.
    fn store(
        executions: Vec<TestExecution>,
    ) -> ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State {
        let mut store = ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::default();
        for execution in executions {
            store
                .test_executions
                .insert(execution.test_execution_id.clone(), execution);
        }
        store
    }

    /// RULE: a start has room for one more execution while fewer than
    /// [`TEST_EXECUTIONS_RUNNING_QUOTA`] are running, and the history it may leave behind is
    /// held to [`TEST_EXECUTIONS_HELD`] by dropping the executions that finished longest ago —
    /// so an account whose runs finish is never permanently refused, and one that has none
    /// running is never refused at all.
    #[test]
    fn the_store_is_bounded_by_the_runs_in_flight_and_the_history_it_holds() {
        // Catalog source: every member of the modelled `TestExecutionStatus` enum
        // (`smithy_query(query="shape",shape="TestExecutionStatus")`), of which the two the run
        // itself writes before it is done are the ones that count as running.
        let statuses = [
            ("Pending", true),
            ("InProgress", true),
            ("Waiting", false),
            ("Completed", false),
            ("Failed", false),
            ("Stopping", false),
            ("Stopped", false),
        ];
        for (status, running) in statuses {
            let execution = stored("EXEC000001", status, 0);
            assert_eq!(
                execution.is_running(),
                running,
                "case {status:?}: expected is_running to be {running}"
            );
        }

        // Rows differ in how many executions are running and how full the history is: at the
        // quota, one under it, and a full history of finished runs.
        let rows: [(&str, usize, usize, bool, usize); 5] = [
            ("an account holding nothing", 0, 0, true, 0),
            (
                "one run short of the quota",
                TEST_EXECUTIONS_RUNNING_QUOTA - 1,
                0,
                true,
                TEST_EXECUTIONS_RUNNING_QUOTA - 1,
            ),
            (
                "the quota running",
                TEST_EXECUTIONS_RUNNING_QUOTA,
                0,
                false,
                TEST_EXECUTIONS_RUNNING_QUOTA,
            ),
            (
                "a full history of finished runs",
                0,
                TEST_EXECUTIONS_HELD,
                true,
                TEST_EXECUTIONS_HELD - 1,
            ),
            (
                "a full history with one run still in flight",
                1,
                TEST_EXECUTIONS_HELD - 1,
                true,
                TEST_EXECUTIONS_HELD - 1,
            ),
        ];
        for (case, running, finished, room, held) in rows {
            let mut executions = Vec::new();
            for index in 0..running {
                executions.push(stored(
                    &format!("RUN{index:07}"),
                    TEST_EXECUTION_STATUS_IN_PROGRESS,
                    0,
                ));
            }
            for index in 0..finished {
                // The oldest finished execution is the one with the largest age, so the drop
                // is observable by which id survives.
                executions.push(stored(
                    &format!("DONE{index:06}"),
                    TEST_EXECUTION_STATUS_COMPLETED,
                    u64::try_from(finished - index).unwrap_or(1),
                ));
            }
            let mut store = store(executions);
            let made = store.room_for_test_execution();
            assert_eq!(
                (made, store.test_executions.len()),
                (room, held),
                "case {case:?}: expected room {room} leaving {held} executions, got {made} \
                 leaving {}",
                store.test_executions.len()
            );
            if finished == TEST_EXECUTIONS_HELD {
                // The one dropped is the execution that finished longest ago, and no newer one.
                assert!(
                    !store.test_executions.contains_key("DONE000000"),
                    "case {case:?}: the execution that finished longest ago must be the one \
                     dropped"
                );
                assert!(
                    store
                        .test_executions
                        .contains_key(&format!("DONE{:06}", finished - 1)),
                    "case {case:?}: the execution that finished most recently must be kept"
                );
            }
        }
    }
}
