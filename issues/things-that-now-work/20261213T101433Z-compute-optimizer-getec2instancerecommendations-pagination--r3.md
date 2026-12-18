Issue-Severity: HIGH
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 4899eb3387834cd64df57c3fd2b85c4db628437b

# A nextToken this service minted is refused once the instance it names leaves the live selection, the case the crate's own ordered-boundary rule says must end the walk

_Filed: 2026-12-13T10:14:33Z_
_Operation: GetEC2InstanceRecommendations | Class: pagination_

> _Note: this issue was identified against the code base at commit `4899eb3387834cd64df57c3fd2b85c4db628437b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

GetEC2InstanceRecommendations (and its siblings GetEBSVolumeRecommendations, GetLambdaFunctionRecommendations, GetRDSDatabaseRecommendations, GetAutoScalingGroupRecommendations, GetECSServiceRecommendations) pages with `crate::state::boundary_page`, whose token names the resource the page STOPPED BEFORE and which resumes AT that resource. When that resource is gone from the selection on the next call — the instance was terminated, stopped, lost its published utilization, or its derived finding no longer satisfies the request's filters — `boundary_page` returns `None` and the handler answers 400 InvalidParameterValueException with INVALID_NEXT_TOKEN_MESSAGE, i.e. it refuses a token it issued itself and the client can never finish the walk, even though instances AFTER that boundary are still selected and never reported.

The crate states the opposite rule for exactly this situation. `ordered_boundary_page` says a selection that is RE-DERIVED on every call must resume strictly after a record the caller was already told about, because "the key order is what still places a page boundary once the record it named is no longer among them", and that "a boundary the selection has run past ends the walk with the records that follow it, which is an empty last page when it holds none: the truthful answer". It also names `boundary_page`'s limitation precisely — it applies to "a sequence in no order of its key". The instance sequence here IS in key order and IS re-derived per call: `analysed_instances` is documented as "in instance-id order — the order every reader reports and pages them in" and is swept from the live Amazon EC2 store on every request, and the boundary key is the instance ARN built from that id (so ARN order == instance-id order). Two sibling readers of this very crate (DescribeRecommendationExportJobs, GetEnrollmentStatusesForOrganization) already use `ordered_boundary_page` with the stated reason that refusing a token the service itself minted is the wrong answer.

## Evidence

The rule, in this crate's state module — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state.rs:2733-2747:
```
/// The key the token names is a record the caller HAS been told about, and the walk resumes
/// strictly after it, which is what a selection RE-DERIVED on every call needs: the records of
/// such a sequence appear, disappear and change whether the request selects them between two
/// pages of one walk, and the key order is what still places a page boundary once the record it
/// named is no longer among them. ... A boundary the selection has run past ends the walk with
/// the records that follow it, which is an empty last page when it holds none: the truthful
/// answer, since what follows that key is nothing, not something this walk skipped.
///
/// Every token this walk minted stays resumable: unlike [`boundary_page`], whose boundary is a
/// record of a sequence in no order of its key and so names nothing once that record is gone, a
/// key order places every key, so a page is refused only for a token minted for another
/// selection
```
The sequence this reader pages IS in key order and IS re-derived per call — src/state/ec2_inventory.rs:175-177:
```
/// The analysed Amazon EC2 instances of one account at the endpoint of `region`, in instance-id
/// order — the order every reader reports and pages them in, so a page boundary is stable
/// across calls.
```
...yet the handler takes the other branch — src/ops/get_ec2_instance_recommendations.rs:352-367:
```
        // ([`crate::state::boundary_page`]). A token this service issued whose instance the
        // current selection does not hold cannot name a boundary of THIS result set — the
        // request changed its selection, or the analysis moved on — so it is refused rather
        // than answered with an empty final page ...
        let Some((page, next_token)) = crate::state::boundary_page(
            resolved, resume_at.as_deref(), page_size,
            |(_, arn, _)| arn.as_str(), ...
        ) else {
            return Err(invalid_parameter(
                crate::state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
            ));
        };
```
The sibling readers that already apply the ordered rule, with the reason spelled out — src/ops/describe_recommendation_export_jobs.rs:355-371: "a selection whose remainder has emptied ends the walk rather than refusing the token it minted"; src/ops/get_enrollment_statuses_for_organization.rs:288-306: "the token stays resumable — a walk whose selection has run past its boundary ends with the rows that follow it, which is an empty last page when it holds none, rather than a refusal of a token this service itself minted."
Same `boundary_page` call site in the siblings: src/ops/get_ebs_volume_recommendations.rs:345, src/ops/get_lambda_function_recommendations.rs:362, src/ops/get_rds_database_recommendations.rs:444, src/ops/get_auto_scaling_group_recommendations.rs:408, src/ops/get_ecs_service_recommendations.rs:451 (`boundary_page_tail`).
Test coverage: tests/all/shared_paging_rules.rs and tests/all/ec2_instance_recommendations.rs exercise the walk, but none terminates the boundary instance between two pages of one walk.

## Steps to Reproduce

1. Opt the account in with UpdateEnrollmentStatus(status=Active) and wait out ANALYSIS_DELAY so the analysis is due.
2. Have at least three running EC2 instances in the Region with CPU utilization published for them, so GetEC2InstanceRecommendations reports three recommendations in instance-id order.
3. Call GetEC2InstanceRecommendations with maxResults=1: the answer carries instance #1 plus a nextToken whose boundary is instance #2's ARN (the first instance NOT yet reported).
4. Terminate instance #2 in Amazon EC2 (or stop it, so `analysed_instances` no longer analyses it).
5. Call GetEC2InstanceRecommendations again with that nextToken: `boundary_page` finds no item whose ARN equals the boundary, returns None, and the handler answers 400 InvalidParameterValueException instead of continuing the walk with instance #3 — the walk can never be finished.
6. Compare with DescribeRecommendationExportJobs, where the same mid-walk disappearance ends the walk with the items that follow the boundary.
