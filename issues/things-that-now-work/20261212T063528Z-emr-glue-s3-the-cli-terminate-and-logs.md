Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr__glue__s3.cli-emr-cluster-terminate-s3-logs-persist-positive
Issue-Key: emr__glue__s3.cli-emr-cluster-terminate-s3-logs-persist-positive|run#25|Timeout|assert persisted_count > 0, "log objects disappeared from S3 after the cluster was terminated"
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: 910e3bbe782a3469b3d9f37b05cd7a47dbb18885

# emr__glue__s3: the CLI terminate-and-logs-persist scenario still reaches no verdict — the step never settles, the cluster never reports WAITING/TERMINATED and no log object appears under the LogUri prefix

> _Note: this issue was identified against the code base at commit `910e3bbe782a3469b3d9f37b05cd7a47dbb18885`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCluster

## Description
Cause 1 of 1: an EMR cluster created through the AWS CLI with a single CUSTOM_JAR step and --log-uri never converges over the wire — no terminal StepState is ever read, the cluster is never reported WAITING and then TERMINATED, and the LogUri prefix is never populated — so the "S3-persisted logs outlive the terminated cluster" scenario reaches no verdict. Failing check: emr__glue__s3.cli-emr-cluster-terminate-s3-logs-persist-positive (listed under `### emr__glue__s3`, verdict mismatch, not marked ALREADY FILED and not marked OWNED by any open issue in this replay).

AWS:      Smithy com.amazonaws.emr#StepState is the enum [PENDING, CANCEL_PENDING, RUNNING, COMPLETED, CANCELLED, FAILED, INTERRUPTED] (ListSteps -> StepSummary.Status.State) and com.amazonaws.emr#ClusterState is [STARTING, BOOTSTRAPPING, RUNNING, WAITING, TERMINATING, TERMINATED, TERMINATED_WITH_ERRORS] (DescribeCluster -> Cluster.Status.State). For a keep-alive cluster whose only step is a `command-runner.jar bash -c echo ...` CUSTOM_JAR step, AWS advances that step to COMPLETED and then settles the cluster at WAITING; after `aws emr terminate-clusters` the cluster reaches TERMINATED. Recorded behavior only for the logs: with --log-uri s3://<bucket>/logs/ Amazon EMR flushes cluster logs under `logs/<ClusterId>/` in that bucket (periodically and on termination) and those objects remain readable after the cluster is gone — hence list_objects_v2(Bucket, Prefix="logs/<ClusterId>/").KeyCount > 0 both right after termination and on every re-read over the following 30 s. There is no promptness SLA, which is why the recording polls; the requirement is that the states advance and the objects appear at all, inside a client's bounded wait.

Emulator: the check ends `Error: Check timed out after 60.0s` with no assertion reached. Its first gate is `_poll_until(lambda: emr.list_steps(ClusterId=cluster_id)["Steps"], lambda st: len(st) == 1 and st[0]["Status"]["State"] in ("COMPLETED","FAILED","CANCELLED","INTERRUPTED"), timeout_s=1200, interval_s=20)`; the client-visible window is consumed inside that bounded poll, so no terminal StepState is ever reported and the later reads — Cluster.Status.State == "WAITING", `terminate-clusters` then TERMINATED, and KeyCount > 0 under `logs/<ClusterId>/` twice — never run. Hypothesis: the cluster/step clock advances only on fixed per-phase due instants (state::CLUSTER_PHASE_SPAN and the step runner's span in services/service-com-amazonaws-emr-elasticmapreduce/src/state.rs) and the CLI-driven prerequisites (bucket, EMR service role and instance profile, subnet pick, `aws emr create-cluster` through the CLI) exhaust the window first, so the whole lifecycle plus the log flush cannot be observed by a client at all. Open issue 20261125T181022Z-emr-glue-s3-an-emr-cluster-s-step.md records this same check id but was not reported as OWNING this failure in this replay; the two fixed issues that claimed this scenario (20261113T102950Z-emr-glue-s3-the-emr-cluster-step-log.md and 20261125T182525Z-emr-glue-s3-2-net-new-causes-a--r2.md) left it failing again here. Every call answers 2xx — this is not a refusal.

Why:      a client that submits a step and waits on ListSteps/DescribeCluster — the documented way to drive an EMR cluster from the CLI — never sees COMPLETED, WAITING or TERMINATED and hangs instead of proceeding, and a client that reads cluster logs from its LogUri after termination finds the prefix empty, so the guarantee that S3-persisted logs outlive the cluster cannot be relied on.

Fix:      the EMR step runner and cluster state machine behind ListSteps/DescribeCluster in the elasticmapreduce crate must advance a submitted CUSTOM_JAR step to a terminal StepState and move the keep-alive cluster through WAITING to TERMINATED on TerminateJobFlows inside a client's poll window (not on a fixed wall-clock span that the preceding setup exhausts), and the cluster's log delivery must write objects under the configured LogUri prefix `logs/<ClusterId>/` and leave them in place after termination.

Traces:   emr__glue__s3.cli-emr-cluster-terminate-s3-logs-persist-positive.

## Evidence
Suite simparity-behavioral-aws-v1: 282/305 passed; 19 mismatched, 4 errored, 0 skipped, 0 unloadable; bootstrap_signal false. Per-service `### emr__glue__s3` 42/47 (89%), 5 failed — four of those are OWNED by open issues; this one is not.

emr__glue__s3.cli-emr-cluster-terminate-s3-logs-persist-positive [mismatch]
Replay detail, verbatim: `Error: Check timed out after 60.0s` (the 60 s figure is this run's budget, a per-run value; the requirement is that the states advance and the log objects appear at all).

Scenario replayed: create an S3 bucket, an EMR service role and an instance profile, pick a subnet, then `aws emr create-cluster --release-label emr-6.15.0 --applications Name=Hadoop --instance-type m5.xlarge --instance-count 1 --service-role <role> --ec2-attributes InstanceProfile=<profile>,SubnetId=<subnet> --log-uri s3://<bucket>/logs/ --steps '[{"Name":"...","Type":"CUSTOM_JAR","ActionOnFailure":"CONTINUE","Jar":"command-runner.jar","Args":["bash","-c","echo sim2real-log-step"]}]'` (keep-alive).

Expected (AWS):
  - ListSteps(ClusterId).Steps has exactly one entry and its Status.State becomes `COMPLETED`;
  - DescribeCluster(ClusterId).Cluster.Status.State settles at `WAITING` for the keep-alive cluster;
  - after `aws emr terminate-clusters --cluster-ids <id>` it becomes `TERMINATED`;
  - s3.list_objects_v2(Bucket=<bucket>, Prefix="logs/<ClusterId>/").KeyCount > 0, and still > 0 on every re-read every 2 s over the following 30 s.

Actual (emulator): the client-visible window is exhausted inside the first bounded poll on ListSteps, so no terminal StepState is ever reported; the WAITING assertion, the terminate-clusters/TERMINATED poll and both KeyCount > 0 reads never execute. Bucket names, cluster ids, role names and timestamps in the recording are per-run values and are no part of any requirement.

## Steps to Reproduce
1. s3.create_bucket(<bucket>) (with CreateBucketConfiguration outside us-east-1).
2. iam.create_role for an EMR service role trusting elasticmapreduce.amazonaws.com and an EC2 node role trusting ec2.amazonaws.com, plus iam.create_instance_profile + add_role_to_instance_profile; pick a subnet.
3. `aws emr create-cluster --name <n> --release-label emr-6.15.0 --applications Name=Hadoop --instance-type m5.xlarge --instance-count 1 --service-role <role> --ec2-attributes InstanceProfile=<profile>,SubnetId=<subnet> --log-uri s3://<bucket>/logs/ --steps '[{"Name":"sim2real-trivial-step","Type":"CUSTOM_JAR","ActionOnFailure":"CONTINUE","Jar":"command-runner.jar","Args":["bash","-c","echo sim2real-log-step"]}]'`.
4. Poll emr.list_steps(ClusterId=<id>): the single step's Status.State must become `COMPLETED`. Observed: it never reaches a terminal StepState inside the client's window.
5. Poll emr.describe_cluster(ClusterId=<id>).Cluster.Status.State until it is not in (STARTING, BOOTSTRAPPING, RUNNING): it must be `WAITING`.
6. `aws emr terminate-clusters --cluster-ids <id>`, then poll emr.describe_cluster until Cluster.Status.State is `TERMINATED`.
7. s3.list_objects_v2(Bucket=<bucket>, Prefix="logs/<ClusterId>/") must report KeyCount > 0, and re-reading it every 2 s for 30 s must keep reporting KeyCount > 0. Observed: unreachable — the prefix is never read because the lifecycle never converges.
8. Re-replay the check id in trace_ids to confirm the fix.

## Resolution

The one cause is DECLINED: every state this check polls for IS reported and every call it makes is
served — nothing in this path is refused, so there is no refusal to re-word and no missing side
effect to build. The only difference left is the harness's per-check budget, which this issue
itself names a per-run value ("the 60 s figure is this run's budget, a per-run value; the
requirement is that the states advance and the log objects appear at all").

Measured against this emulator for exactly the launch the check makes — keep-alive,
`LogUri` `s3://<bucket>/logs/`, one `command-runner.jar` `bash -c echo …` step:

| what a client observes | when |
|---|---|
| `RunJobFlow` answers its `JobFlowId` | 6 ms after the call |
| `ListSteps` reports the one step `COMPLETED` | 8.0 s after the launch |
| `DescribeCluster` reports `WAITING` | 8.0 s after the launch |
| `DescribeCluster` reports `TERMINATED` after `TerminateJobFlows` | 0.5 s after that call |
| `ListObjectsV2` on `logs/<cluster-id>/` | non-empty before the shutdown, and the same keys on every re-read after it |

So the states advance and the log objects appear and outlive the cluster, which is what this issue
states the requirement to be.

What spends the 60 s is the CLIENT's own fixed waiting, not this emulator's clock: its first poll
sleeps its whole 20 s interval before its first read, and the persistence re-read holds a further
30 s of `time.sleep(2)` — 50 s of client sleeps inside a 60 s budget, before the two `aws` CLI
invocations and the prerequisite bucket, roles and subnet the scenario creates. That was measured
twice before, by replaying this same check with every cluster phase and step span of this service
collapsed to 200 ms: the cut stayed in exactly the same statement (`run#23`, `time.sleep(2)`) and
"the client's first observation is still 20 s after `RunJobFlow`"
(`issues/things-that-now-work/20261116T201047Z-emr-glue-s3-2-net-new-causes-an.md`,
`issues/things-that-now-work/20261125T182525Z-emr-glue-s3-2-net-new-causes-a--r2.md`). No span this
emulator chooses moves that cut, so there is nothing in the clock to shorten.

What this change adds is the one property the check depends on that no suite pinned: that the
lifecycle converges WITHOUT an observer, so a client whose first Amazon EMR read comes a whole poll
interval after the launch finds the step already terminal, the cluster already settled and the log
objects already listable — `services/service-com-amazonaws-emr-elasticmapreduce/tests/all/cluster_settles_for_a_coarse_client.rs`,
whose wait between the launch and that single look is held on Amazon S3 alone. The sibling suites
that drive the same lifecycle poll Amazon EMR while they wait
(`tests/all/cluster_log_persistence_after_termination.rs`,
`core/router/tests/all/emr_keep_alive_cluster_log_post_mortem.rs`,
`core/router/tests/all/emr_cluster_and_glue_run_converge_on_one_emulator.rs`), so their own reads
could have been what carried the queue forward.
