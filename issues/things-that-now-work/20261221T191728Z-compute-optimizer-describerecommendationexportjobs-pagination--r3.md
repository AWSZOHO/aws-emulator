Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 68649f146968ffe20ac0199520e115b30607fb4c

# DescribeRecommendationExportJobs refuses its own nextToken once the named job leaves the reportable window

_Filed: 2026-12-21T19:17:28Z_
_Operation: DescribeRecommendationExportJobs | Class: pagination_

> _Note: this issue was identified against the code base at commit `68649f146968ffe20ac0199520e115b30607fb4c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The shared boundary-paging helper this handler calls, `crate::state::ordered_boundary_page`, states as its contract that a token it minted is ALWAYS resumable and that a page is refused only for a token minted for a DIFFERENT selection. `DescribeRecommendationExportJobs` breaks that contract: after decoding its own token it re-locates the named job by POSITION in the freshly derived `reportable` sequence and, when that job is no longer reportable (its seven-day reporting window has closed at this endpoint, or `create_export_job`'s `prune_expired` has dropped it), answers 400 `InvalidParameterValueException` with `INVALID_NEXT_TOKEN_MESSAGE` instead of continuing the walk with the jobs that follow.

Because `reportable` is in CREATION order and the window closes on the OLDEST job first, the jobs that remain ahead of the walk are exactly the ones the caller has not yet seen — so the refusal blocks a walk whose remainder is still fully reportable, rather than ending it.

The other caller of the same helper in this crate, `GetEnrollmentStatusesForOrganization`, resumes by the boundary KEY itself (`account_id`) and honours the contract: an account that has left the roster since the previous page neither repeats nor hides a row and the token stays resumable. The two callers of one shared rule therefore disagree about whether a token this service minted can be refused.

## Evidence

Helper contract — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:2874-2876:

    /// Every token this walk minted stays resumable, as [`boundary_page`]'s do: a key order places
    /// every key, so a page is refused only for a token minted for another selection
    /// ([`decode_resource_page_token`]).

Handler that breaks it — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/describe_recommendation_export_jobs.rs:326-336:

        let resume_after = match resume_at {
            None => None,
            Some(job_id) => {
                let Some(place) = reportable.iter().position(|job| job.job_id == job_id) else {
                    return Err(invalid_parameter(
                        crate::state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
                    ));
                };
                Some((place, job_id))
            }
        };

The sequence it is located in is itself window-filtered — describe_recommendation_export_jobs.rs:292-297:

        let reportable: Vec<&crate::state::ExportJob> = guard
            .export_jobs
            .iter_in_order()
            .filter(|job| job.region == region)
            .filter(|job| job.is_reported_at(now))
            .collect();

Sibling caller honouring the contract — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_enrollment_statuses_for_organization.rs:298-306 passes the key straight through (`resume_after.as_deref()`, boundary `account_id.as_str()`), with its own doc at lines 293-297: "the token stays resumable — a walk whose selection has run past its boundary ends with the rows that follow it, which is an empty last page when it holds none, rather than a refusal of a token this service itself minted."

Test coverage: tests/all/export_job_paging.rs and tests/all/offset_paged_resume_on_the_assembled_emulator.rs drive this reader's paging, but neither crosses the reporting window, so neither pins the refusal.

## Steps to Reproduce

1. Mount Compute Optimizer and Amazon S3 on one engine; opt the account in and create the destination bucket (as tests/all/offset_paged_resume_on_the_assembled_emulator.rs does).
2. Create three export jobs of different resource types at the us-east-1 endpoint so DescribeRecommendationExportJobs reports three rows.
3. Call DescribeRecommendationExportJobs with maxResults=1 and keep the returned nextToken (it names the first job).
4. Age the store so the job that token names has left its reporting window while the two newer jobs have not — e.g. move that job's stored `created_at` back past the reporting window, the same way tests/all/offset_paged_resume_on_the_assembled_emulator.rs::make_analysis_due moves a stored instant back.
5. Call DescribeRecommendationExportJobs again with maxResults=1 and that nextToken.
6. Observe 400 InvalidParameterValueException / "The value supplied for parameter nextToken is not valid." instead of a page carrying the two jobs that still follow the boundary.
