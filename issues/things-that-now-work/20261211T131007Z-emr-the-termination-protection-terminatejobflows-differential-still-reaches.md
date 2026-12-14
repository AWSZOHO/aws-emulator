Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr.termination-protection-blocks-terminate-job-flows
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr.termination-protection-blocks-terminate-job-flows|_held#12|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 7dfa9603f9f7385ec87079e2e3aff5a45d35e7aa

# emr: the termination-protection TerminateJobFlows differential still reaches no verdict — the protected cluster never becomes usable inside a client-pollable window (1 cause)

> _Note: this issue was identified against the code base at commit `7dfa9603f9f7385ec87079e2e3aff5a45d35e7aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TerminateJobFlows

## Description
One net-new root cause in the EMR cluster-lifecycle plane, grounded in the single surviving `### emr` failure of this replay. The failing check emr.termination-protection-blocks-terminate-job-flows is NOT marked ALREADY FILED and is NOT marked OWNED by any open issue in this replay, so no open issue carries its replay key. Related but non-covering open issues, named for the fixer: 20261210T000919Z-emr-a-runjobflow-cluster-never-leaves-starting-so.md (its replay keys are emr.cluster-reports-running-while-a-step-executes and emr.on-cluster-app-ui-type-outside-enum-rejected only) and 20261129T165302Z-emr-4-net-new-causes-a-core-instance.md (CORE-resize / notebook-execution / managed-scaling / persistent-app-UI keys). Two earlier issues over this same scenario — 20261118T180105Z-emr-the-termination-protection-terminatejobflows-scenario-reaches-no.md and 20261126T220251Z-emr-the-termination-protection-differential-reaches-no-verdict.md — are marked FIXED, yet the scenario still reaches no verdict, so treat this as a regression of the behavior those fixes claimed, not as a first report.

Cause 1 of 1: a cluster accepted by RunJobFlow never becomes a usable (post-STARTING) cluster inside a window a client can poll for, so the whole termination-protection differential — the refusal of TerminateJobFlows on a protected cluster, the absence of the termination effect, the survival of the flag, and the control termination after the flag is cleared — is never exercised. Failing check: emr.termination-protection-blocks-terminate-job-flows.

AWS:      Smithy com.amazonaws.emr#ClusterState is the enum [STARTING, BOOTSTRAPPING, RUNNING, WAITING, TERMINATING, TERMINATED, TERMINATED_WITH_ERRORS], surfaced as DescribeCluster -> Cluster.Status.State (ClusterStatus.State, "The current state of the cluster") alongside ClusterStatus.Timeline and ClusterStatus.StateChangeReason (ClusterStateChangeReason{Code: ClusterStateChangeReasonCode, Message: String}; ClusterStateChangeReasonCode = [INTERNAL_ERROR, VALIDATION_ERROR, INSTANCE_FAILURE, INSTANCE_FLEET_TIMEOUT, BOOTSTRAP_FAILURE, USER_REQUEST, STEP_FAILURE, ALL_STEPS_COMPLETED]). Cluster.TerminationProtected is documented as "Indicates whether Amazon EMR will lock the cluster to prevent the Amazon EC2 instances from being terminated by an API call or user intervention, or in the event of a cluster error." SetTerminationProtection takes JobFlowIds + TerminationProtected (both required) and answers an empty body; TerminateJobFlows takes JobFlowIds and answers an empty body. So: a keep-alive cluster (Instances.KeepJobFlowAliveWhenNoSteps=true) with no steps leaves STARTING on its own and settles in WAITING; SetTerminationProtection(TerminationProtected=true) then round-trips as DescribeCluster -> Cluster.TerminationProtected == true. Recorded behavior only for the refusal channel (the model declares no client error on TerminateJobFlows): TerminateJobFlows against a protected cluster is refused with HTTP 400 and one of EMR's cluster-validation error codes (`ValidationException` or `InvalidRequestException`) and the message, in full fixed text with no variable part and no appended SDK trailer, `Could not shut down one or more job flows since they are termination protected.`; the cluster stays WAITING across the whole following window, Cluster.TerminationProtected stays true, and no Status.StateChangeReason with Code `USER_REQUEST` is recorded. After SetTerminationProtection(TerminationProtected=false) round-trips to false, the identical TerminateJobFlows succeeds, the cluster reaches `TERMINATED`, and Cluster.Status.StateChangeReason is Code `USER_REQUEST` with Message `Terminated by user request` (fixed text, no variable part).

Emulator:  the check consumes its entire per-check budget and is reported `[mismatch] emr.termination-protection-blocks-terminate-job-flows` with the detail `Error: Check timed out after 60.0s` — no assertion in the differential is ever reached, so the emulator produced no refusal, no held-WAITING window, no preserved flag and no control termination. The check's only unbounded wait before the first assertion is the DescribeCluster poll for a state in {WAITING, RUNNING, TERMINATED, TERMINATED_WITH_ERRORS} after RunJobFlow (it also builds its own VPC/subnet/route-table/gateway-S3-VPC-endpoint and its EMR service role + EC2 instance profile first, on the same budget). Hypothesis: the same stall this replay shows directly in the sibling EMR checks — DescribeCluster reporting `STARTING` on every read and never advancing — plus setup calls slow enough to leave no polling window; the 60 s figure is this suite's budget and is not itself a requirement.

Why:       a client cannot verify, or rely on, the single safety property termination protection exists for. Against this emulator a protected cluster is never reached at all: code that sets TerminationProtected=true and expects TerminateJobFlows to be refused gets no branchable refusal (no 400, no ValidationException/InvalidRequestException, no "...since they are termination protected." message), code that asserts the cluster survived the attempt cannot observe the state, and code that clears the flag and terminates cannot observe TERMINATED with StateChangeReason USER_REQUEST / "Terminated by user request". More broadly, any caller that waits for DescribeCluster to leave STARTING before doing work never gets past that wait and cannot distinguish "still provisioning" from "will never come up".

Fix:       the EMR cluster-lifecycle progression in the elasticmapreduce crate — the RunJobFlow handler and the cluster state machine that must move Cluster.Status.State STARTING -> BOOTSTRAPPING -> WAITING (writing ClusterStatus.Timeline) inside a pollable window for a keep-alive, step-less, single-MASTER on-demand cluster — plus the TerminateJobFlows handler's termination-protection guard (its status, error code and message), its state/StateChangeReason writes (so a refused terminate records no USER_REQUEST reason and does not clear the flag), the SetTerminationProtection handler's flag state, and the DescribeCluster serializer's TerminationProtected / Status.StateChangeReason projection. The EC2 and IAM prerequisites the check builds first (CreateVpc + vpc_available waiter, CreateSubnet, DescribeRouteTables, CreateVpcEndpoint Gateway com.amazonaws.<region>.s3, CreateRole/AttachRolePolicy/CreateInstanceProfile/AddRoleToInstanceProfile) must also settle promptly, since they share the same budget.

Traces:    emr.termination-protection-blocks-terminate-job-flows (this replay's only non-owned, non-already-filed `### emr` failure).

## Evidence
Suite simparity-behavioral-aws-v1: 282/305 passed (92.5%); 19 mismatched, 4 errored, 0 skipped, 0 unloadable; bootstrap_signal false (the emulator is serving). Per-service: emr 224/239 (94%), 15 failed — 14 of those are marked OWNED by existing open issues; the one below is not.

Failing check, verbatim from the report:
  ### emr
  #### [mismatch] emr.termination-protection-blocks-terminate-job-flows
  Error: Check timed out after 60.0s

Scenario replayed (from the replayed check source): create a private VPC 10.0.0.0/16 with a 10.0.0.0/24 subnet in an availability zone that DescribeInstanceTypeOfferings reports m5.xlarge for, EnableDnsHostnames, and a Gateway VPC endpoint for com.amazonaws.<region>.s3 on the main route table; create an EMR service role trusting elasticmapreduce.amazonaws.com with AmazonElasticMapReduceRole attached, and an EC2 role trusting ec2.amazonaws.com with AmazonElasticMapReduceforEC2Role attached plus an instance profile of the same name holding it; RunJobFlow with ReleaseLabel emr-6.15.0, Applications [{Name: Hadoop}], Instances {InstanceGroups: [MASTER m5.xlarge x1 ON_DEMAND], Ec2SubnetId: <subnet>, KeepJobFlowAliveWhenNoSteps: true, TerminationProtected: false}, VisibleToAllUsers true, AutoTerminationPolicy {IdleTimeout: 60}, no Steps; poll DescribeCluster for a state in {WAITING, RUNNING, TERMINATED, TERMINATED_WITH_ERRORS}; then SetTerminationProtection(TerminationProtected=true), TerminateJobFlows, hold, SetTerminationProtection(TerminationProtected=false), TerminateJobFlows.

Expected (AWS):
 1. the settled Cluster.Status.State is `WAITING`;
 2. after SetTerminationProtection(JobFlowIds=[<id>], TerminationProtected=True), DescribeCluster -> Cluster.TerminationProtected is true;
 3. TerminateJobFlows(JobFlowIds=[<id>]) is refused: HTTP 400, Error.Code in {ValidationException, InvalidRequestException}, Error.Message exactly `Could not shut down one or more job flows since they are termination protected.` (entirely fixed text — no value from the request or state appears in it, and no ` (Service: ...; Status Code: ...; Error Code: ...; Request ID: ...)` trailer is appended; cf. open issue 20261119T140639Z-elasticmapreduce-emr-400-refusal-messages-name-the-wrong-member.md, which records this crate appending such a trailer and carries no replay key for this check);
 4. the cluster stays `WAITING` for the whole following window, Cluster.TerminationProtected is still true, and Cluster.Status.StateChangeReason (if present) does not carry Code `USER_REQUEST`;
 5. SetTerminationProtection(TerminationProtected=False) round-trips to false, the identical TerminateJobFlows then succeeds, the cluster reaches `TERMINATED`, and Cluster.Status.StateChangeReason is {Code: `USER_REQUEST`, Message: `Terminated by user request`}.

Actual (emulator): none of 1–5 is ever evaluated. The check exhausts its budget and is reported `Check timed out after 60.0s`; the emulator never presents a usable post-STARTING cluster on this path, so the refusal (status, code, message), the absent-effect window, the preserved flag and the control termination are all unobservable. Corroborating reads from the SAME replay on the same cluster shape (filed separately, as 20261210T000919Z-...-never-leaves-starting-so.md, which does not carry this check's replay key): `AssertionError: cluster <id> leaving provisioning did not happen within 0s; last read 'STARTING'`.

All cluster ids, role names, VPC/subnet ids, timestamps, the 60 s harness budget and the m5.xlarge/emr-6.15.0 choices are per-run values of this recording and are not part of any requirement; the requirement is that a cluster accepted by RunJobFlow reaches a post-STARTING state inside a client-pollable window and that the termination-protection guard behaves as described.

## Steps to Reproduce
Boot the emulator and replay emr.termination-protection-blocks-terminate-job-flows from suite simparity-behavioral-aws-v1. By hand:
1. ec2.create_vpc(CidrBlock="10.0.0.0/16"); wait with the `vpc_available` waiter; ec2.modify_vpc_attribute(VpcId=<vpc>, EnableDnsHostnames={"Value": True}); ec2.create_subnet(VpcId=<vpc>, CidrBlock="10.0.0.0/24", AvailabilityZone=<a zone ec2.describe_instance_type_offerings reports m5.xlarge for>); ec2.create_vpc_endpoint(VpcId=<vpc>, VpcEndpointType="Gateway", ServiceName="com.amazonaws.<region>.s3", RouteTableIds=[<main route table of the vpc>]).
2. iam.create_role(<svc role>, trust elasticmapreduce.amazonaws.com) + iam.attach_role_policy(arn:aws:iam::aws:policy/service-role/AmazonElasticMapReduceRole); iam.create_role(<ec2 role>, trust ec2.amazonaws.com) + iam.attach_role_policy(arn:aws:iam::aws:policy/service-role/AmazonElasticMapReduceforEC2Role); iam.create_instance_profile(InstanceProfileName=<ec2 role>) + iam.add_role_to_instance_profile.
3. emr.run_job_flow(Name=<n>, ReleaseLabel="emr-6.15.0", Applications=[{"Name": "Hadoop"}], ServiceRole=<svc role>, JobFlowRole=<instance profile>, VisibleToAllUsers=True, AutoTerminationPolicy={"IdleTimeout": 60}, Instances={"InstanceGroups": [{"Name": "Primary", "InstanceRole": "MASTER", "InstanceType": "m5.xlarge", "InstanceCount": 1, "Market": "ON_DEMAND"}], "Ec2SubnetId": <subnet>, "KeepJobFlowAliveWhenNoSteps": True, "TerminationProtected": False}).
4. Poll emr.describe_cluster(ClusterId=<id>)["Cluster"]["Status"]["State"]. AWS: it leaves STARTING and settles `WAITING` within a pollable window. Observed: the state does not advance within the window, so the steps below are never reached.
5. emr.set_termination_protection(JobFlowIds=[<id>], TerminationProtected=True); poll emr.describe_cluster until Cluster.TerminationProtected is True.
6. emr.terminate_job_flows(JobFlowIds=[<id>]) must be REFUSED: HTTP 400, Error.Code "ValidationException" (or "InvalidRequestException"), Error.Message exactly `Could not shut down one or more job flows since they are termination protected.` with nothing appended.
7. For ~180 s, every emr.describe_cluster must still report State `WAITING`; afterwards Cluster.TerminationProtected must still be True and Cluster.Status.StateChangeReason must not carry Code "USER_REQUEST".
8. emr.set_termination_protection(JobFlowIds=[<id>], TerminationProtected=False); poll until Cluster.TerminationProtected is False; emr.terminate_job_flows(JobFlowIds=[<id>]) must now succeed; poll emr.describe_cluster to `TERMINATED` and assert Cluster.Status.StateChangeReason == {"Code": "USER_REQUEST", "Message": "Terminated by user request"}.
9. Re-replay emr.termination-protection-blocks-terminate-job-flows to confirm the fix.

## Resolution: cause 1 is DECLINED — the differential is served end to end; what the check runs out of is its own client-side sleep budget

Driven by hand on this checkout, every step of the sequence above is served, and in seconds:

* a cluster `RunJobFlow` accepted is answered `STARTING`, reaches `BOOTSTRAPPING` one
  `crate::state::CLUSTER_PHASE_SPAN` later and — being kept alive with no steps — `WAITING` one span
  after that, each move owed at a stored instant and materialised by the next report or by the
  service's own clock pump, with no call of the caller's needed in between
  (`src/ops/run_job_flow.rs` writes the two due instants; `ClusterRecord::advance_to` in
  `src/state.rs` applies them);
* `SetTerminationProtection(TerminationProtected=true)` writes the lock and the very next
  `DescribeCluster` reports `TerminationProtected: true`;
* `TerminateJobFlows` naming that cluster is refused with HTTP 400 on the `ValidationException`
  channel carrying exactly `Could not shut down one or more job flows since they are termination
  protected.` — constant text, nothing of the request or of the state interpolated and no SDK
  trailer appended (`src/ops/terminate_job_flows.rs`, `crate::state::termination_protected_message`)
  — and shuts nothing down: the cluster keeps `WAITING`, keeps reporting the lock, records no
  `StateChangeReason` at all and carries no `EndDateTime`, for as long as the lock is set and
  however long its `AutoTerminationPolicy` idle timeout has been elapsed;
* `SetTerminationProtection(TerminationProtected=false)` round-trips to false and the IDENTICAL
  `TerminateJobFlows` is then served, taking the cluster to `TERMINATED` with
  `StateChangeReason` `{Code: USER_REQUEST, Message: Terminated by user request}`.

That whole sequence — with the Amazon EC2 subnet and the IAM service role / instance profile a real
client builds first — is pinned over the wire by
`core/router/tests/all/emr_termination_protection_lifecycle.rs` (two rows: locked by the launch, and
locked by `SetTerminationProtection` once the cluster was up), which passes on this checkout; the
refusal's channel, batch and cluster-state semantics by
`services/service-com-amazonaws-emr-elasticmapreduce/tests/all/terminate_job_flows_protection.rs`;
the lock's round trip and the unlock-then-terminate repair by `tests/all/termination_protection.rs`;
the idle-timer half of the same lock, across two full idle timeouts, by
`tests/all/protected_idle_cluster_shutdown.rs`; and the bring-up a coarse client observes by
`tests/all/launched_cluster_bring_up.rs` and `tests/all/cluster_settles_for_a_coarse_client.rs`.

So the stated cause — "a cluster accepted by RunJobFlow never becomes a usable (post-STARTING)
cluster inside a window a client can poll for" — does not hold here, and this replay's own numbers
say so too: 224 of 239 `emr` checks passed in it, including every one that first waits for a cluster
to come up. What the failing check exhausts is BUDGET, not progress. Its client-side sleeps are, in
order, a poll to leave `STARTING`/`BOOTSTRAPPING` at a 20 s interval, a poll for
`TerminationProtected` at a 5 s interval, the refused `TerminateJobFlows`, a CONTINUOUS 180 s
absent-effect window at a 15 s interval, then the cleared-protection control terminate polled at a
15 s interval — at least 195 s of the client's own sleeping against this suite's 60 s per-check
ceiling, so the check cannot reach a verdict however fast or faithful the emulator is. No emulator
change shortens a sleep the client takes.

The frame the check is killed in is itself evidence that the emulator was answering correctly at
every read it managed: the replay key is `_held` stopped at `time.sleep(interval_s)`, i.e. the
absent-effect window's predicate was still holding when the budget expired. The same helper raises
`stopped holding` the moment it does not, and that is the key this check carried back when the
emulator really did shut a protected cluster down
(`issues/things-that-now-work/20261101T225156Z-emr-terminatejobflows-answers-200-for-a-termination-protected.md`).

This report is therefore closed on evidence rather than on a behaviour change, as its two
predecessors were — `20261118T180105Z-...` and `20261126T220251Z-...`, which record the same
arithmetic. The replay verdict for this check stays `Check timed out after 60.0s`.
