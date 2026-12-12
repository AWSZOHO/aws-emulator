// SPDX-License-Identifier: CC0-1.0

//! The protected jobs of a membership: the stored jobs, and the SUMMARY a listing reports
//! each one through.
//!
//! A protected job is stored once, as the modelled `ProtectedJob`, in
//! `CleanRoomsState::protected_jobs` — like the modelled [`Membership`], because every one
//! of its members is absolute: nothing about a job depends on who is asking. Which
//! membership started it is on the record itself (`ProtectedJob$membershipId`), so a
//! listing is scoped by that rather than by a second index.
//!
//! `ProtectedJobSummary` is a PROJECTION of that one record, not a second copy: the
//! identity, the creation time, the status and the compute payer are the stored job's own
//! members, and the two members the summary adds are derived from the job's result
//! configuration — the intermediate table a job wrote to, and who receives the results —
//! so a job read through a listing cannot drift from the same job read on its own.

use super::*;

use crate::ops::types::{
    IntermediateTableOutputConfiguration, ProtectedJob, ProtectedJobConfigurationDetails,
    ProtectedJobDirectAnalysisConfigurationDetails, ProtectedJobOutputConfigurationOutput,
    ProtectedJobReceiverConfiguration, ProtectedJobSummary,
};

/// The one `ProtectedJobAnalysisType` the model declares
/// (`smithy_query(query="shape",shape="ProtectedJobAnalysisType")` reports
/// DIRECT_ANALYSIS as its only value), so the analysis a receiver configuration describes
/// is reported as that rather than left to a guess.
pub const PROTECTED_JOB_ANALYSIS_TYPE_DIRECT_ANALYSIS: &str = "DIRECT_ANALYSIS";

/// The intermediate table a protected job populated, when that is where its results went.
///
/// `ProtectedJobSummary$intermediateTableConfiguration` is "the intermediate table that the
/// protected job populated. This field is present when the protected job was triggered by a
/// `PopulateIntermediateTable` operation", and the job's own output configuration carries
/// that table under the same documented condition
/// (`ProtectedJobOutputConfigurationOutput$intermediateTable`) — so the member is read off
/// the stored job rather than recorded twice.
pub fn protected_job_intermediate_table(
    job: &ProtectedJob,
) -> Option<&IntermediateTableOutputConfiguration> {
    match &job.result_configuration.as_ref()?.output_configuration {
        ProtectedJobOutputConfigurationOutput::intermediateTable(table) => Some(table),
        ProtectedJobOutputConfigurationOutput::S3(_)
        | ProtectedJobOutputConfigurationOutput::Member(_) => None,
    }
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// Who receives the results of `job`, as the modelled receiver configurations.
    ///
    /// The analysis is the one type the model declares
    /// ([`PROTECTED_JOB_ANALYSIS_TYPE_DIRECT_ANALYSIS`]), and the accounts are read off
    /// where the job's results go (`ProtectedJobOutputConfigurationOutput`): a member
    /// output is delivered to the account it names, an S3 output is written to the location
    /// the SUBMITTING membership configured, so the account holding that membership is what
    /// receives it, and an intermediate-table output is delivered to no member at all — it
    /// populates a table of the collaboration — so that configuration names no receiver
    /// account rather than naming one that receives nothing.
    ///
    /// A job whose results have nowhere to go yet (no result configuration at all) has no
    /// receiver to report, which is the empty list
    /// `ProtectedJobSummary$receiverConfigurations` defaults to.
    pub fn protected_job_receiver_configurations(
        &self,
        job: &ProtectedJob,
    ) -> Vec<ProtectedJobReceiverConfiguration> {
        let Some(result_configuration) = job.result_configuration.as_ref() else {
            return Vec::new();
        };
        let receiver_account_ids = match &result_configuration.output_configuration {
            ProtectedJobOutputConfigurationOutput::Member(member) => {
                Some(vec![member.account_id.clone()])
            }
            ProtectedJobOutputConfigurationOutput::S3(_) => self
                .membership_owner(&job.membership_id)
                .map(|account_id| vec![account_id.to_string()]),
            ProtectedJobOutputConfigurationOutput::intermediateTable(_) => None,
        };
        vec![ProtectedJobReceiverConfiguration {
            analysis_type: PROTECTED_JOB_ANALYSIS_TYPE_DIRECT_ANALYSIS.to_string(),
            configuration_details: Some(
                ProtectedJobConfigurationDetails::directAnalysisConfigurationDetails(
                    ProtectedJobDirectAnalysisConfigurationDetails {
                        receiver_account_ids,
                    },
                ),
            ),
        }]
    }

    /// The summary a listing reports the stored job `job` through: its own members, plus
    /// the two the summary derives from where its results go (see
    /// [`Self::protected_job_receiver_configurations`] and
    /// [`protected_job_intermediate_table`]).
    pub fn protected_job_summary(&self, job: &ProtectedJob) -> ProtectedJobSummary {
        ProtectedJobSummary {
            id: job.id.clone(),
            membership_id: job.membership_id.clone(),
            membership_arn: job.membership_arn.clone(),
            create_time: job.create_time,
            status: job.status.clone(),
            receiver_configurations: self.protected_job_receiver_configurations(job),
            job_compute_payer_account_id: job.job_compute_payer_account_id.clone(),
            intermediate_table_configuration: protected_job_intermediate_table(job).cloned(),
        }
    }

    /// Every protected job of `membership_id`, MOST RECENT FIRST, as the summaries a
    /// listing pages — filtered to one `ProtectedJobStatus` when `status` names one.
    ///
    /// `ListProtectedJobs` "lists protected jobs, sorted by most recent job", so the order
    /// is the order jobs were started in, reversed: `protected_job_order` records that
    /// start order, so the sort is a stored fact rather than a comparison of timestamps two
    /// jobs started in the same millisecond could tie on. A job of another membership is
    /// not in this listing at all — a job is addressed under the membership that started
    /// it.
    pub fn protected_jobs_of_membership(
        &self,
        membership_id: &str,
        status: Option<&str>,
    ) -> Vec<ProtectedJobSummary> {
        self.protected_job_order
            .iter()
            .rev()
            .filter_map(|id| self.protected_jobs.get(id))
            .filter(|job| job.membership_id == membership_id)
            .filter(|job| status.is_none_or(|status| job.status == status))
            .map(|job| self.protected_job_summary(job))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use serde_json::{json, Value};

    use crate::ops::types::{
        IntermediateTableOutputConfiguration, ProtectedJob,
        ProtectedJobMemberOutputConfigurationOutput, ProtectedJobOutputConfigurationOutput,
        ProtectedJobParameters, ProtectedJobResultConfigurationOutput,
        ProtectedJobS3OutputConfigurationOutput,
    };
    use crate::state as st;
    use crate::state::test_emulator::{at, error_code, error_message, Emulator};

    /// Every `ProtectedJobStatus` the model declares
    /// (`smithy_query(query="shape",shape="ProtectedJobStatus")`: SUBMITTED | STARTED |
    /// CANCELLED | CANCELLING | FAILED | SUCCESS), so the status filter is exercised over
    /// the catalog rather than over one status.
    const ALL_PROTECTED_JOB_STATUSES: [&str; 6] = [
        "SUBMITTED",
        "STARTED",
        "CANCELLED",
        "CANCELLING",
        "FAILED",
        "SUCCESS",
    ];

    /// An account that is not the caller's, for a job whose results another member
    /// receives.
    const OTHER_ACCOUNT: &str = "210987654321";

    /// The membership a listing is taken under.
    struct Membership {
        id: String,
        arn: String,
    }

    /// A collaboration and the caller's membership in it.
    async fn membership(emulator: &Emulator, name: &str) -> Membership {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "job-owner",
                    "creatorMemberAbilities": ["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
                    "members": [],
                    "queryLogStatus": "DISABLED",
                    "jobLogStatus": "ENABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateCollaboration answered {collaboration}"
        );

        let (status, membership) = emulator
            .cleanrooms(
                "POST",
                "/memberships",
                Some(json!({
                    "collaborationIdentifier": at(&collaboration, "/collaboration/id"),
                    "queryLogStatus": "DISABLED",
                    "jobLogStatus": "ENABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateMembership answered {membership}"
        );
        Membership {
            id: at(&membership, "/membership/id").to_string(),
            arn: at(&membership, "/membership/arn").to_string(),
        }
    }

    /// One protected job to seed, as the store holds one.
    struct Seeded {
        status: &'static str,
        /// Where the job's results go, which is what the summary's receivers and
        /// intermediate table are derived from; `None` for a job carrying no result
        /// configuration at all.
        output: Option<ProtectedJobOutputConfigurationOutput>,
        job_compute_payer_account_id: Option<&'static str>,
        /// When the job was started, so "most recent first" is checked against times that
        /// really differ.
        created: SystemTime,
    }

    /// Write one protected job into the store and answer its id.
    ///
    /// The store is seeded directly because `StartProtectedJob` is still a scaffold stub:
    /// the rule under test here is which stored jobs a listing reports, in which order and
    /// through which projection, so the jobs it reports are put in the store the handler
    /// reads rather than through a call that answers 501.
    fn seed(emulator: &Emulator, membership: &Membership, seeded: &Seeded) -> String {
        let id = st::new_uuid();
        let job = ProtectedJob {
            id: id.clone(),
            membership_id: membership.id.clone(),
            membership_arn: membership.arn.clone(),
            create_time: st::to_timestamp(seeded.created),
            job_parameters: Some(ProtectedJobParameters {
                analysis_template_arn: format!(
                    "arn:aws:cleanrooms:{}:{}:membership/{}/analysistemplate/{}",
                    st::DEFAULT_REGION,
                    st::caller_account_id(),
                    membership.id,
                    st::new_uuid()
                ),
                parameters: None,
            }),
            status: seeded.status.to_string(),
            result_configuration: seeded.output.clone().map(|output_configuration| {
                ProtectedJobResultConfigurationOutput {
                    output_configuration,
                }
            }),
            statistics: None,
            result: None,
            error: None,
            compute_configuration: None,
            job_compute_payer_account_id: seeded
                .job_compute_payer_account_id
                .map(str::to_string),
        };
        let state = emulator.store();
        let mut store = state.lock();
        store.protected_jobs.insert(id.clone(), job);
        store.protected_job_order.push(id.clone());
        id
    }

    /// A job in `status` whose results go to another member, started `age` ago.
    fn job(status: &'static str, age: Duration) -> Seeded {
        Seeded {
            status,
            output: Some(ProtectedJobOutputConfigurationOutput::Member(
                ProtectedJobMemberOutputConfigurationOutput {
                    account_id: OTHER_ACCOUNT.to_string(),
                },
            )),
            job_compute_payer_account_id: None,
            created: SystemTime::now() - age,
        }
    }

    /// `GET /memberships/{membershipIdentifier}/protectedJobs`, with `query` as the query
    /// string (empty for none).
    async fn list(emulator: &Emulator, membership_id: &str, query: &str) -> (u16, Value) {
        let mut path = format!("/memberships/{membership_id}/protectedJobs");
        if !query.is_empty() {
            path.push('?');
            path.push_str(query);
        }
        emulator.cleanrooms("GET", &path, None).await
    }

    /// The job ids a listing reported, in the order it reported them.
    fn reported_ids(body: &Value) -> Vec<String> {
        body["protectedJobs"]
            .as_array()
            .unwrap_or_else(|| panic!("protectedJobs is a list: {body}"))
            .iter()
            .map(|summary| at(summary, "/id").to_string())
            .collect()
    }

    /// RULE: a listing reports the protected jobs of the membership in the path, most
    /// recent first — no job of another membership, whatever status it is in.
    ///
    /// The rows span the status catalog and two memberships, and the seeded jobs' creation
    /// times differ, so the order reported is checked against the times themselves rather
    /// than against the order the jobs happen to be stored in.
    #[tokio::test]
    async fn a_listing_reports_this_membership_s_jobs_most_recent_first() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-listing-collab").await;
        let other = membership(&emulator, "other-job-listing-collab").await;

        // Oldest first, one job per status of the catalog: each is started a minute
        // before the one after it, and a job of the OTHER membership is interleaved
        // between every pair.
        let mut expected: Vec<String> = Vec::new();
        for (index, status) in ALL_PROTECTED_JOB_STATUSES.iter().enumerate() {
            let age = Duration::from_secs(60 * (ALL_PROTECTED_JOB_STATUSES.len() - index) as u64);
            expected.push(seed(&emulator, &listed, &job(status, age)));
            seed(&emulator, &other, &job(status, age));
        }
        // Most recent first is the reverse of the order they were started in.
        expected.reverse();

        let (status, answered) = list(&emulator, &listed.id, "").await;
        assert_eq!(status, 200, "expected HTTP 200, got {status}: {answered}");
        let reported = reported_ids(&answered);
        assert_eq!(
            reported, expected,
            "case {:?}: expected {expected:?} most recent first, got {reported:?}",
            "every status, two memberships"
        );
        assert!(
            answered.get("nextToken").is_none(),
            "a listing that reported every job must hand out no token: {answered}"
        );

        let times: Vec<f64> = answered["protectedJobs"]
            .as_array()
            .expect("protectedJobs is a list")
            .iter()
            .map(|summary| {
                summary["createTime"]
                    .as_f64()
                    .unwrap_or_else(|| panic!("createTime is a timestamp: {summary}"))
            })
            .collect();
        assert!(
            times.windows(2).all(|pair| pair[0] > pair[1]),
            "expected strictly decreasing creation times, got {times:?}"
        );

        let (status, answered) = list(&emulator, &other.id, "").await;
        assert_eq!(status, 200, "expected HTTP 200, got {status}: {answered}");
        let reported = reported_ids(&answered);
        assert!(
            reported.iter().all(|id| !expected.contains(id)),
            "the other membership's listing reported this one's jobs: {reported:?}"
        );
    }

    /// RULE: `status` filters the listing to the jobs in exactly that
    /// `ProtectedJobStatus`; without it every job of the membership is reported.
    #[tokio::test]
    async fn a_status_filter_reports_only_the_jobs_in_that_status() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-status-filter-collab").await;

        // Two jobs per status, so a filter that reported one row per status by accident is
        // not mistaken for a filter.
        let mut seeded: Vec<(&str, String)> = Vec::new();
        for round in 0..2u64 {
            for (index, status) in ALL_PROTECTED_JOB_STATUSES.iter().enumerate() {
                let started_nth = round * 6 + index as u64;
                let age = Duration::from_secs(60 * (12 - started_nth));
                seeded.push((status, seed(&emulator, &listed, &job(status, age))));
            }
        }

        for status_filter in ALL_PROTECTED_JOB_STATUSES {
            let mut expected: Vec<String> = seeded
                .iter()
                .filter(|(status, _)| *status == status_filter)
                .map(|(_, id)| id.clone())
                .collect();
            expected.reverse();

            let (status, answered) =
                list(&emulator, &listed.id, &format!("status={status_filter}")).await;
            assert_eq!(
                status, 200,
                "case {status_filter:?}: expected HTTP 200, got {status}: {answered}"
            );
            let reported = reported_ids(&answered);
            assert_eq!(
                reported, expected,
                "case {status_filter:?}: expected {expected:?}, got {reported:?}"
            );
            let reported_statuses: Vec<String> = answered["protectedJobs"]
                .as_array()
                .expect("protectedJobs is a list")
                .iter()
                .map(|summary| at(summary, "/status").to_string())
                .collect();
            assert!(
                reported_statuses
                    .iter()
                    .all(|reported| reported == status_filter),
                "case {status_filter:?}: expected every row in that status, got \
                 {reported_statuses:?}"
            );
        }

        let (status, answered) = list(&emulator, &listed.id, "").await;
        assert_eq!(status, 200, "expected HTTP 200, got {status}: {answered}");
        assert_eq!(
            reported_ids(&answered).len(),
            seeded.len(),
            "case {:?}: expected every seeded job, got {answered}",
            "no status filter"
        );
    }

    /// RULE: `maxResults` bounds one page and the `nextToken` it hands back resumes the
    /// SAME listing at the row after it, so paging through reports each job once, in the
    /// order the unpaged listing reports them.
    ///
    /// The rows span the page sizes the model's `MaxResults` range admits around the
    /// listing's own size (1, a size that divides it, one that does not, exactly it, more
    /// than it, and the published maximum).
    #[tokio::test]
    async fn pages_resume_where_the_token_left_off() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-paging-collab").await;

        for (index, status) in ALL_PROTECTED_JOB_STATUSES.iter().enumerate() {
            let age = Duration::from_secs(60 * (ALL_PROTECTED_JOB_STATUSES.len() - index) as u64);
            seed(&emulator, &listed, &job(status, age));
        }
        let (_, whole) = list(&emulator, &listed.id, "").await;
        let whole = reported_ids(&whole);

        // 1 and 100 are the bounds the model declares on `MaxResults` (range 1..100).
        for page_size in [1usize, 2, 4, whole.len(), whole.len() + 1, 100] {
            let mut walked: Vec<String> = Vec::new();
            let mut query = format!("maxResults={page_size}");
            let mut pages = 0;
            loop {
                let (status, answered) = list(&emulator, &listed.id, &query).await;
                assert_eq!(
                    status, 200,
                    "case maxResults={page_size}: expected HTTP 200, got {status}: {answered}"
                );
                let reported = reported_ids(&answered);
                assert!(
                    reported.len() <= page_size,
                    "case maxResults={page_size}: a page reported {} rows: {answered}",
                    reported.len()
                );
                walked.extend(reported);
                pages += 1;
                assert!(
                    pages <= whole.len() + 1,
                    "case maxResults={page_size}: paging did not end after {pages} pages"
                );
                match answered.get("nextToken").and_then(Value::as_str) {
                    Some(token) => query = format!("maxResults={page_size}&nextToken={token}"),
                    None => break,
                }
            }
            assert_eq!(
                walked, whole,
                "case maxResults={page_size}: expected {whole:?}, got {walked:?}"
            );
        }
    }

    /// RULE: a `nextToken` this listing never handed out is refused as invalid input
    /// (`ValidationException`, naming the member), not answered with the first page.
    #[tokio::test]
    async fn a_token_from_no_page_of_this_listing_is_refused() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-bad-token-collab").await;
        seed(&emulator, &listed, &job("SUCCESS", Duration::from_secs(60)));

        let rows = [
            ("not a token at all", "zzzz".to_string()),
            ("a token naming a job of no listing", st::encode_page_token(&st::new_uuid())),
        ];
        for (label, token) in rows {
            let (status, answered) =
                list(&emulator, &listed.id, &format!("nextToken={token}")).await;
            assert_eq!(
                status, 400,
                "case {label:?}: expected HTTP 400, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ValidationException",
                "case {label:?}: expected ValidationException, got {code:?}"
            );
            assert_eq!(
                at(&answered, "/fieldList/0/name"),
                "nextToken",
                "case {label:?}: the refusal must name the member it is about: {answered}"
            );
        }
    }

    /// RULE: each row of a listing is the stored job projected onto the summary — its own
    /// identity, status, creation time and compute payer, plus who receives its results
    /// and the intermediate table it populated, both read off where the job's results go.
    ///
    /// The rows span the `ProtectedJobOutputConfigurationOutput` catalog (member, s3,
    /// intermediate table) and a job carrying no result configuration at all.
    #[tokio::test]
    async fn a_row_reports_the_stored_job_and_where_its_results_go() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-projection-collab").await;

        let table = IntermediateTableOutputConfiguration {
            id: st::new_uuid(),
            arn: format!(
                "arn:aws:cleanrooms:{}:{}:membership/{}/intermediatetable/{}",
                st::DEFAULT_REGION,
                st::caller_account_id(),
                listed.id,
                st::new_uuid()
            ),
            name: "grouped_rows".to_string(),
        };

        struct Row {
            label: &'static str,
            seeded: Seeded,
            /// The accounts the row must report as receiving the results, or `None` for a
            /// configuration that delivers to no member.
            receivers: Option<Vec<String>>,
            /// Whether the row must report an intermediate table.
            intermediate_table: bool,
        }

        let rows = vec![
            Row {
                label: "results to another member",
                seeded: Seeded {
                    status: "SUCCESS",
                    output: Some(ProtectedJobOutputConfigurationOutput::Member(
                        ProtectedJobMemberOutputConfigurationOutput {
                            account_id: OTHER_ACCOUNT.to_string(),
                        },
                    )),
                    job_compute_payer_account_id: Some(OTHER_ACCOUNT),
                    created: SystemTime::now() - Duration::from_secs(240),
                },
                receivers: Some(vec![OTHER_ACCOUNT.to_string()]),
                intermediate_table: false,
            },
            Row {
                label: "results to the submitting membership's own bucket",
                seeded: Seeded {
                    status: "STARTED",
                    output: Some(ProtectedJobOutputConfigurationOutput::S3(
                        ProtectedJobS3OutputConfigurationOutput {
                            bucket: "job-results".to_string(),
                            key_prefix: Some("runs".to_string()),
                        },
                    )),
                    job_compute_payer_account_id: None,
                    created: SystemTime::now() - Duration::from_secs(180),
                },
                receivers: Some(vec![st::caller_account_id().to_string()]),
                intermediate_table: false,
            },
            Row {
                label: "results into an intermediate table",
                seeded: Seeded {
                    status: "SUCCESS",
                    output: Some(ProtectedJobOutputConfigurationOutput::intermediateTable(
                        table.clone(),
                    )),
                    job_compute_payer_account_id: None,
                    created: SystemTime::now() - Duration::from_secs(120),
                },
                receivers: None,
                intermediate_table: true,
            },
            Row {
                label: "no result configuration at all",
                seeded: Seeded {
                    status: "SUBMITTED",
                    output: None,
                    job_compute_payer_account_id: None,
                    created: SystemTime::now() - Duration::from_secs(60),
                },
                receivers: None,
                intermediate_table: false,
            },
        ];

        let mut ids: Vec<(&str, String)> = Vec::new();
        for row in &rows {
            ids.push((row.label, seed(&emulator, &listed, &row.seeded)));
        }

        let (status, answered) = list(&emulator, &listed.id, "").await;
        assert_eq!(status, 200, "expected HTTP 200, got {status}: {answered}");
        let summaries = answered["protectedJobs"]
            .as_array()
            .expect("protectedJobs is a list")
            .clone();

        for (row, (label, id)) in rows.iter().zip(ids.iter()) {
            let summary = summaries
                .iter()
                .find(|summary| at(summary, "/id") == id)
                .unwrap_or_else(|| panic!("case {label:?}: {id} is not in {answered}"));

            assert_eq!(
                at(summary, "/membershipId"),
                listed.id,
                "case {label:?}: expected the submitting membership, got {summary}"
            );
            assert_eq!(
                at(summary, "/membershipArn"),
                listed.arn,
                "case {label:?}: expected the membership's ARN, got {summary}"
            );
            assert_eq!(
                at(summary, "/status"),
                row.seeded.status,
                "case {label:?}: expected the stored status, got {summary}"
            );
            let reported_time = summary["createTime"].as_f64().unwrap_or_default();
            let stored_time = st::to_timestamp(row.seeded.created).as_secs_f64();
            assert!(
                (reported_time - stored_time).abs() < 0.001,
                "case {label:?}: expected createTime {stored_time}, got {reported_time}"
            );
            match row.seeded.job_compute_payer_account_id {
                Some(payer) => assert_eq!(
                    at(summary, "/jobComputePayerAccountId"),
                    payer,
                    "case {label:?}: expected the stored compute payer, got {summary}"
                ),
                None => assert!(
                    summary.get("jobComputePayerAccountId").is_none(),
                    "case {label:?}: a job with no stored compute payer must report none: \
                     {summary}"
                ),
            }

            let receiver_configurations = summary["receiverConfigurations"]
                .as_array()
                .unwrap_or_else(|| panic!("case {label:?}: receiverConfigurations is a list: {summary}"));
            if row.seeded.output.is_none() {
                assert!(
                    receiver_configurations.is_empty(),
                    "case {label:?}: a job whose results have nowhere to go reports no \
                     receiver: {summary}"
                );
            } else {
                assert_eq!(
                    receiver_configurations.len(),
                    1,
                    "case {label:?}: expected one receiver configuration, got {summary}"
                );
                assert_eq!(
                    at(summary, "/receiverConfigurations/0/analysisType"),
                    super::PROTECTED_JOB_ANALYSIS_TYPE_DIRECT_ANALYSIS,
                    "case {label:?}: expected the modelled analysis type, got {summary}"
                );
                let reported_receivers = summary.pointer(
                    "/receiverConfigurations/0/configurationDetails/\
                     directAnalysisConfigurationDetails/receiverAccountIds",
                );
                match &row.receivers {
                    Some(receivers) => {
                        let reported: Vec<String> = reported_receivers
                            .and_then(Value::as_array)
                            .unwrap_or_else(|| {
                                panic!("case {label:?}: expected receiverAccountIds: {summary}")
                            })
                            .iter()
                            .map(|account| account.as_str().unwrap_or_default().to_string())
                            .collect();
                        assert_eq!(
                            &reported, receivers,
                            "case {label:?}: expected receivers {receivers:?}, got {reported:?}"
                        );
                    }
                    None => assert!(
                        reported_receivers.is_none(),
                        "case {label:?}: a configuration that delivers to no member must name \
                         no receiver account: {summary}"
                    ),
                }
            }

            if row.intermediate_table {
                assert_eq!(
                    at(summary, "/intermediateTableConfiguration/id"),
                    table.id,
                    "case {label:?}: expected the populated table, got {summary}"
                );
                assert_eq!(
                    at(summary, "/intermediateTableConfiguration/arn"),
                    table.arn,
                    "case {label:?}: expected the populated table's ARN, got {summary}"
                );
                assert_eq!(
                    at(summary, "/intermediateTableConfiguration/name"),
                    table.name,
                    "case {label:?}: expected the populated table's name, got {summary}"
                );
            } else {
                assert!(
                    summary.get("intermediateTableConfiguration").is_none(),
                    "case {label:?}: a job that populated no intermediate table must report \
                     none: {summary}"
                );
            }
        }
    }

    /// RULE: a membership the store does not hold has no listing at all — the request is
    /// refused as a missing resource, naming the membership it addressed.
    #[tokio::test]
    async fn an_unknown_membership_has_no_listing() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-unknown-membership-collab").await;
        seed(&emulator, &listed, &job("SUCCESS", Duration::from_secs(60)));

        let unknown = st::new_uuid();
        let rows = [
            ("a membership nothing was ever created under", unknown.clone()),
            // A listing is scoped by the membership in the PATH, so the id of another
            // kind of resource names no membership either.
            ("a collaboration's own id", st::new_uuid()),
        ];
        for (label, membership_id) in rows {
            let (status, answered) = list(&emulator, &membership_id, "").await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let stated = error_message(&answered);
            let expected =
                st::membership_not_found_message(&membership_id, st::caller_account_id());
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
            assert_eq!(
                at(&answered, "/resourceId"),
                membership_id,
                "case {label:?}: the refusal must name the membership addressed: {answered}"
            );
            assert_eq!(
                at(&answered, "/resourceType"),
                st::RESOURCE_TYPE_MEMBERSHIP,
                "case {label:?}: expected the membership resource type: {answered}"
            );
        }
    }
}
