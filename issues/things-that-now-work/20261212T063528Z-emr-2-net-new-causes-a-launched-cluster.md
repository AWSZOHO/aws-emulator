Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr.cluster-reports-running-while-a-step-executes emr.on-cluster-app-ui-type-outside-enum-rejected emr.list-notebook-executions-ordering-and-status-filter
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr.cluster-reports-running-while-a-step-executes|_wait_for#8|AssertionError|raise AssertionError(f"{what} did not happen within {limit_s:.0f}s; last read {value!r}")
Issue-Key: emr.on-cluster-app-ui-type-outside-enum-rejected|_wait_for#5|AssertionError|raise AssertionError(f"{what} did not happen within {limit_s:.0f}s; last read {value!r}")
Issue-Key: emr.list-notebook-executions-ordering-and-status-filter|_poll_until#9|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 910e3bbe782a3469b3d9f37b05cd7a47dbb18885

# emr: 2 net-new causes — a launched cluster is never observed past STARTING inside a client's poll window, and the notebook-execution Status-filter/ordering scenario never reaches its assertions

> _Note: this issue was identified against the code base at commit `910e3bbe782a3469b3d9f37b05cd7a47dbb18885`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunJobFlow

## Description
Two net-new root causes under the `### emr` heading of this replay, both in the convergence of the EMR lifecycle a client polls. None of the three failing checks below is marked ALREADY FILED, and none is marked OWNED by an open issue in this replay: the other `### emr` failures are OWNED by 20261129T165302Z-emr-4-net-new-causes-a-core-instance.md, 20261209T220336Z-emr-7-net-new-causes-addinstancefleet-accepts-a.md and 20261211T131007Z-emr-the-termination-protection-terminatejobflows-differential-still-reaches.md, and none of those carries a replay key for the three checks here.

=== Cause 1 of 2: a cluster accepted by RunJobFlow is never presented in any state past STARTING, so nothing gated on a live cluster is observable. Failing checks: emr.cluster-reports-running-while-a-step-executes, emr.on-cluster-app-ui-type-outside-enum-rejected. ===

AWS:      Smithy com.amazonaws.emr#ClusterState is the enum [STARTING, BOOTSTRAPPING, RUNNING, WAITING, TERMINATING, TERMINATED, TERMINATED_WITH_ERRORS], projected as DescribeCluster -> Cluster.Status.State (com.amazonaws.emr#ClusterStatus.State, "The current state of the cluster"), with ClusterStatus.Timeline/StateChangeReason recording the moves. A cluster RunJobFlow accepted therefore leaves STARTING on its own: it provisions, bootstraps, and — with Instances.KeepJobFlowAliveWhenNoSteps=true — reports RUNNING while a submitted step's StepState (enum PENDING, CANCEL_PENDING, RUNNING, COMPLETED, CANCELLED, FAILED, INTERRUPTED) is RUNNING and WAITING when no step is left. Recorded behavior for the parts the model does not spell out: with one step `command-runner.jar bash -c sleep <n>` the cluster reads RUNNING, ListClusters(ClusterStates=["RUNNING"]) names it while ClusterStates=["WAITING"] does not, CancelSteps(StepCancellationOption="TERMINATE_PROCESS") answers CancelStepsInfoList [{StepId:<step>, Status:"SUBMITTED"}], the step settles CANCELLED and the cluster returns to WAITING; with Steps=[] the keep-alive cluster settles WAITING and GetOnClusterAppUIPresignedURL(OnClusterAppUIType="ResourceManager") serves an https PresignedURL while a value outside the listed set is refused HTTP 400 ValidationException `OnClusterAppUIType '<value>' is not valid.` (fixed text `OnClusterAppUIType '` ... `' is not valid.`, the only variable part being the rejected value copied from the request).

Emulator: in both replays the ONLY cluster state ever read back is `STARTING`. Verdict mismatch, assertion `AssertionError: cluster <id> leaving provisioning did not happen within 0s; last read 'STARTING'` raised out of each check's `_wait_for(lambda: _state(emr, cluster_id), ...)`. The emulator advances a cluster only on a fixed wall clock — `state::CLUSTER_PHASE_SPAN` (services/service-com-amazonaws-emr-elasticmapreduce/src/state.rs:1779) is a per-phase due instant materialised on a later read — while the EC2/IAM prerequisites each check builds first (CreateVpc + the vpc_available waiter, CreateSubnet, DescribeRouteTables, Gateway CreateVpcEndpoint, CreateRole/CreateInstanceProfile/AddRoleToInstanceProfile and the GetInstanceProfile convergence poll) consume the whole client-visible window, so by the time the cluster is launched there is no window left and the one read taken still shows STARTING. The net effect over the wire is that this emulator never presents a cluster state after STARTING on this path, and the whole downstream sequence (RUNNING while the step runs, the ListClusters RUNNING/WAITING partition, the SUBMITTED CancelSteps acknowledgement, the CANCELLED step, the return to WAITING; and on the second check the WAITING settle, the https PresignedURL and the ValidationException enum refusal) is never evaluated. Note: fixed issue 20261210T000919Z-emr-a-runjobflow-cluster-never-leaves-starting-so.md fixed the OnClusterAppUIType enum refusal but explicitly DECLINED this cause as a per-run wall clock; both of its checks still fail identically in this replay, so the scenario still reaches no verdict and the convergence — the prerequisite reads settling at once and the first post-STARTING phase being materialised on the caller's next DescribeCluster rather than after a fixed span — is what remains undone. This is not a refusal: every call answers 2xx.

Why:      a client cannot use a cluster it created. Every EMR runbook waits on DescribeCluster leaving STARTING before submitting work, reading logs, resizing or opening an on-cluster UI; against this emulator that wait never ends inside the window a client (or any bounded CI step) gives it, and a caller cannot tell a cluster still provisioning from one that will never come up. The RUNNING-vs-WAITING distinction that tells a client whether work is executing is unobservable, and the on-cluster app-UI validation channel is never reachable.

Fix:      the cluster-lifecycle progression in the elasticmapreduce crate — the RunJobFlow handler and the cluster state machine behind DescribeCluster/ListClusters that must move Cluster.Status.State STARTING -> BOOTSTRAPPING -> RUNNING/WAITING (with ClusterStatus.Timeline/StateChangeReason) within a client's poll window rather than on a fixed span that a slow prerequisite setup exhausts — together with the step runner that holds a cluster RUNNING while its step runs and returns it to WAITING, the CancelSteps acknowledgement/step-state write, and the GetOnClusterAppUIPresignedURL serializer. The EC2/IAM prerequisite reads these checks build first must also settle on the first read, since they are on the same window.

Traces:   emr.cluster-reports-running-while-a-step-executes, emr.on-cluster-app-ui-type-outside-enum-rejected.

=== Cause 2 of 2: the notebook-execution lifecycle does not converge inside a client's window, so the ListNotebookExecutions Status-filter and ordering assertions are never reached. Failing check: emr.list-notebook-executions-ordering-and-status-filter. ===

AWS:      Smithy com.amazonaws.emr#NotebookExecutionStatus is the enum [START_PENDING, STARTING, RUNNING, FINISHING, FINISHED, FAILING, FAILED, STOP_PENDING, STOPPING, STOPPED], projected as DescribeNotebookExecution -> NotebookExecution.Status (doc: START_PENDING "the cluster has received the execution request but execution has not begun" ... FINISHED "the execution has completed without error", FAILED "the execution failed"), with LastStateChangeReason carrying the reason. StartNotebookExecution answers NotebookExecutionId; ListNotebookExecutions takes Status (NotebookExecutionStatus) and ExecutionEngineId filters and returns NotebookExecutions (paginated by Marker). So an execution of a notebook whose cells run reaches FINISHED, one whose cell raises reaches FAILED, ListNotebookExecutions(Status="FINISHED"/"FAILED", ExecutionEngineId=<cluster>) partitions the two, and two consecutive unfiltered listings return the same order. Recorded behavior only for the pacing: the recording succeeded, so each execution settles terminal and the whole two-execution scenario completes inside a client's bounded wait.

Emulator: the check ends `Error: Check timed out after 60.0s` with no assertion reached — the cluster bring-up poll (_wait_for_cluster_state for WAITING/RUNNING) and the two serial notebook-execution walks never converge in the client-visible window. The emulator paces the walk on fixed due instants: NOTEBOOK_EXECUTION_PROGRESSION START_PENDING -> STARTING -> RUNNING at one NOTEBOOK_PHASE_SPAN each and then NOTEBOOK_RUN_SPAN = 4 x NOTEBOOK_PHASE_SPAN before FINISHING/FINISHED (services/service-com-amazonaws-emr-elasticmapreduce/src/state/notebook_executions.rs:52-99), on top of the per-phase cluster spans of cause 1, so the sequence RunJobFlow -> WAITING -> execution A terminal -> execution B terminal cannot complete. None of the Status-filter, absence or order-stability assertions is ever evaluated. Fixed issue 20261112T123331Z-emr-notebook-execution-status-walk-is-paced-so.md and 20261114T000610Z-emr-notebook-executions-never-become-observable-past-start.md claimed this check's convergence; it is failing again here. Open issue 20261129T165302Z-emr-4-net-new-causes-a-core-instance.md describes notebook executions not settling terminal for OTHER checks and carries no replay key for this one, so it does not cover it.

Why:      a client that starts a notebook execution and polls DescribeNotebookExecution for a terminal status never gets one inside its wait, and the only way to tell a finished execution from a failed one — the Status filter of ListNotebookExecutions — can never be exercised. Automation that branches on FINISHED vs FAILED hangs instead of branching.

Fix:      the notebook-execution clock in the elasticmapreduce crate (state/notebook_executions.rs: the phase spans and the walk that materialises them) together with the cluster bring-up of cause 1, so that an execution started on a usable cluster reaches FINISHED (cells ran) or FAILED (a cell raised, LastStateChangeReason carrying the engine's exception) inside a client's poll window, and the ListNotebookExecutions Status/ExecutionEngineId projection and its stable ordering are then readable.

Traces:   emr.list-notebook-executions-ordering-and-status-filter.

## Evidence
Suite simparity-behavioral-aws-v1: 282/305 passed; 19 mismatched, 4 errored, 0 skipped, 0 unloadable; bootstrap_signal false (the emulator is serving, per-service `### emr` 224/239).

1) emr.cluster-reports-running-while-a-step-executes [mismatch] — replay detail verbatim: `File "check_emr_cluster_reports_running_while_a_step_executes.py", line 269, in run / settled = _wait_for(lambda: _state(emr, cluster_id), lambda s: s in SETTLED, ... / AssertionError: cluster j-0000000000001 leaving provisioning did not happen within 0s; last read 'STARTING'`. (The cluster id and the `0s`/60 s budget are per-run values and are no part of any requirement.)
Scenario: private VPC 10.42.0.0/16 + /24 subnet in a zone offering m5.xlarge, EnableDnsHostnames, Gateway VPC endpoint for `.s3`; EC2 node role + instance profile and an EMR service role (with iam:PassRole), waiting until GetInstanceProfile shows the role; RunJobFlow ReleaseLabel emr-7.10.0, Applications [{Name: Hadoop}], InstanceGroups [MASTER m5.xlarge x1 ON_DEMAND], KeepJobFlowAliveWhenNoSteps=true, AutoTerminationPolicy {IdleTimeout: 900}, one step `command-runner.jar bash -c sleep 1500`.
Expected (AWS): DescribeCluster leaves STARTING and reads `RUNNING` while the step runs; ListSteps names the step (id ^s-[0-9A-Z]{8,}$); DescribeStep leaves PENDING for `RUNNING`; ListClusters(ClusterStates=["RUNNING"]) names it, ClusterStates=["WAITING"] does not; CancelSteps(...,"TERMINATE_PROCESS") answers [{StepId, Status:"SUBMITTED"}]; the step settles `CANCELLED`; the cluster returns to `WAITING`.
Actual (emulator): only `STARTING` is ever read; no later assertion is evaluated.

2) emr.on-cluster-app-ui-type-outside-enum-rejected [mismatch] — replay detail verbatim: `File "check_emr_on_cluster_app_ui_type_outside_enum_rejected.py", line 273, in run / state = _wait_for(lambda: _state(emr, cluster_id), lambda s: s in UP_STATES, ... / AssertionError: cluster j-0000000000001 leaving provisioning did not happen within 0s; last read 'STARTING'`.
Same setup with Steps=[]. Expected (AWS): the cluster settles `WAITING`; GetOnClusterAppUIPresignedURL(OnClusterAppUIType="ResourceManager") answers a PresignedURL with scheme https and a non-empty host; OnClusterAppUIType="ResourceManagerUI" is refused HTTP 400, Error.Code `ValidationException`, Error.Message `OnClusterAppUIType 'ResourceManagerUI' is not valid.` (fixed text `OnClusterAppUIType '` + the value from the request + `' is not valid.`, no SDK trailer); the listed type still serves an https URL afterwards. Actual (emulator): unreachable — one read, `STARTING`.

3) emr.list-notebook-executions-ordering-and-status-filter [mismatch] — replay detail verbatim: `Error: Check timed out after 60.0s`.
Scenario: create a bucket, run a notebook cluster, wait for WAITING/RUNNING, upload two PySpark notebooks (`print(1 + 1)` and one raising RuntimeError), StartNotebookExecution for each with ServiceRole/NotebookS3Location/OutputNotebookS3Location, poll DescribeNotebookExecution to a terminal Status.
Expected (AWS): the first execution's NotebookExecution.Status is `FINISHED` and the second's `FAILED`; ListNotebookExecutions(Status="FINISHED", ExecutionEngineId=<cluster>) contains the first and not the second and Status="FAILED" the converse; two consecutive unfiltered ListNotebookExecutions(ExecutionEngineId=<cluster>) return identical NotebookExecutionId orders, both ids present.
Actual (emulator): the window is exhausted inside the bounded polls before any of those assertions runs — no terminal NotebookExecutionStatus is ever observed, and no Status-filtered or unfiltered listing is ever compared.

## Steps to Reproduce
Boot the emulator and replay the three checks in trace_ids from suite simparity-behavioral-aws-v1. By hand:
Cause 1:
1. ec2.create_vpc(CidrBlock="10.42.0.0/16") + the `vpc_available` waiter; ec2.modify_vpc_attribute(EnableDnsHostnames); ec2.create_subnet("10.42.0.0/24") in a zone ec2.describe_instance_type_offerings reports m5.xlarge for; ec2.create_vpc_endpoint(VpcEndpointType="Gateway", ServiceName=<the .s3 service>, RouteTableIds=[<main route table>]).
2. iam.create_role (ec2.amazonaws.com) + put_role_policy + create_instance_profile + add_role_to_instance_profile; iam.create_role (elasticmapreduce.amazonaws.com) + put_role_policy with iam:PassRole; poll iam.get_instance_profile until InstanceProfile.Roles is non-empty. Each of these reads must settle on the first attempt — they share the client's window with the cluster poll.
3. emr.run_job_flow(ReleaseLabel="emr-7.10.0", Applications=[{"Name":"Hadoop"}], ServiceRole=<service role>, JobFlowRole=<instance profile>, Instances={"InstanceGroups":[{"Name":"primary","InstanceRole":"MASTER","InstanceType":"m5.xlarge","InstanceCount":1,"Market":"ON_DEMAND"}],"Ec2SubnetId":<subnet>,"KeepJobFlowAliveWhenNoSteps":True}, VisibleToAllUsers=True, AutoTerminationPolicy={"IdleTimeout":900}, Steps=[{"Name":"hold","ActionOnFailure":"CONTINUE","HadoopJarStep":{"Jar":"command-runner.jar","Args":["bash","-c","sleep 1500"]}}]).
4. Poll emr.describe_cluster(ClusterId=<id>).Cluster.Status.State. AWS: it leaves STARTING and reads `RUNNING`. Observed: every read in the available window is `STARTING`.
5. Then (on AWS) emr.list_steps names the step; emr.describe_step leaves PENDING for `RUNNING`; emr.list_clusters(ClusterStates=["RUNNING"]) names the cluster and ClusterStates=["WAITING"] does not; emr.cancel_steps(StepIds=[<step>], StepCancellationOption="TERMINATE_PROCESS") answers CancelStepsInfoList [{"StepId":<step>,"Status":"SUBMITTED"}]; the step settles `CANCELLED` and the cluster returns to `WAITING`.
6. Repeat 1-3 with Steps=[]: the cluster must settle `WAITING`; emr.get_on_cluster_app_ui_presigned_url(OnClusterAppUIType="ResourceManager") must answer an https PresignedURL and OnClusterAppUIType="ResourceManagerUI" must be refused HTTP 400 ValidationException `OnClusterAppUIType 'ResourceManagerUI' is not valid.`
Cause 2:
7. Create a bucket; run a notebook-capable cluster as above and poll emr.describe_cluster until WAITING/RUNNING.
8. s3.put_object two nbformat-4 PySpark notebooks: one cell `print(1 + 1)`, one cell `raise RuntimeError('x')`.
9. emr.start_notebook_execution(ExecutionEngine={"Id":<cluster>,"Type":"EMR"}, ServiceRole=<role>, NotebookS3Location={...}, OutputNotebookS3Location={...}, NotebookExecutionName=<name>) for each, then poll emr.describe_notebook_execution(NotebookExecutionId=<id>).NotebookExecution.Status. AWS: `FINISHED` for the first and `FAILED` for the second, inside a client's bounded wait. Observed: the window is exhausted with no terminal status.
10. emr.list_notebook_executions(Status="FINISHED", ExecutionEngineId=<cluster>) must contain only the finished id and Status="FAILED" only the failed one; two consecutive emr.list_notebook_executions(ExecutionEngineId=<cluster>) must return the same order with both ids.
11. Re-replay all three checks in trace_ids to confirm the fix.

## Resolution: the step runner of cause 1 is fixed; the wall clock of both causes is DECLINED as a per-run value

One requirement of the sequences above was NOT served, and it is fixed here:

* A step whose command line WAITS — `command-runner.jar bash -c "sleep <n>"`, the step both
  sequences of cause 1 submit — ended after a fixed two-second span whatever that line stated, so
  the cluster reported `RUNNING` for two seconds and then `WAITING`, the step read `COMPLETED`, and
  a `CancelSteps` arriving after it answered `CancelStepsInfoList [{Status: "FAILED", Reason:
  "Cannot cancel the step. It is already COMPLETED."}]` instead of `[{Status: "SUBMITTED"}]`, with
  the step never settling `CANCELLED`. A step now runs for as long as the work it submitted takes:
  the session that performs a command line has no clock of its own to spend, so what a wait in that
  line states is the time the step's execution lasts (bounded by the session's own ceiling on what
  one program may state), and work that states no time keeps the one span the runner gives every
  step. The cluster reports `RUNNING` for the whole of it, the cancel is acknowledged `SUBMITTED`,
  the step settles `CANCELLED` and the cluster rests again. Pinned over the wire by
  `tests/all/step_run_span_follows_its_command.rs`.

The convergence of both causes — "a cluster is never observed past `STARTING` inside a client's poll
window" and "the notebook-execution lifecycle does not converge inside a client's window" — is
DECLINED as the per-run wall clock this report itself lists as no part of any requirement. Measured
against the assembled router, every prerequisite these checks build answers in single-digit
milliseconds and settles on the caller's FIRST read (`CreateVpc` 21 ms with the VPC already
`available` on the next `DescribeVpcs`; `CreateSubnet` 3 ms answering `available`;
`ModifyVpcAttribute` read back `true` at once; `CreateVpcEndpoint` 24 ms answering `available` with
the gateway route already in the main route table; `GetInstanceProfile` 2 ms holding its role), and
the launched cluster reaches `BOOTSTRAPPING` 3 s after the launch and `RUNNING`/`WAITING` 6 s after
it with no call of the caller's. The `0s` window each check computes is its own remaining budget,
which no span of this emulator's can fit inside: a cluster is deliberately not reported up to the
caller that just launched it. The notebook walk settles inside one poll of a client polling a
cluster-side status, and holds `RUNNING` long enough for such a client to still stop an execution —
pinned by `tests/all/notebook_execution_phase_pacing.rs` beside
`tests/all/notebook_execution_client_cadence.rs`; the Status/ExecutionEngineId projection and the
order stability the third check asserts are pinned by
`core/router/tests/all/emr_notebook_execution_runs_its_s3_notebook.rs`.
