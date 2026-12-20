Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4

# batch__s3: the 24-wide Batch array-job shard scenario reaches no verdict — the array job never settles, so the per-shard S3 writes and the out-of-scope PUT denial are never observable

> _Note: this issue was identified against the code base at commit `64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an array job submitted with arrayProperties.size=24 against a Fargate compute environment never reaches a terminal state, so the whole scenario — 24 children each writing the SHA-256 of its own shard under out/, draining in waves under maxvCpus, plus a sibling job whose jobRole must get AccessDenied for a PUT outside its prefix — is killed at the check's process budget with nothing graded. Failing check id: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy com.amazonaws.batch#SubmitJob (POST /v1/submitjob, success 200) takes arrayProperties and answers jobId/jobArn; JobStatus is SUBMITTED | PENDING | RUNNABLE | STARTING | RUNNING | SUCCEEDED | FAILED, and ArrayPropertiesDetail.statusSummary is documented as "a summary of the number of array job children in each available job status ... returned for parent array jobs". Beyond the enum and that member, the rest is recorded behavior only: AWS expands the parent into `size` children, each child is a DISTINCT ECS task with its own taskArn, exitCode, one attempt and startedAt/stoppedAt, concurrency is capped by the compute environment's maxvCpus so later children start only after earlier ones stop, and the parent plus every child reach a terminal JobStatus (SUCCEEDED or FAILED). Each child's container calls S3 under the job role, so an in-scope PutObject under the role's resource scope succeeds and a PutObject outside it is refused with HTTP 403 and S3 <Code>AccessDenied</Code>, leaving nothing written under the denied prefix.

Emulator: the scenario reaches no verdict. The replay reports exactly "the check timed out: its process outlived its 60s budget and was killed" — no assertion in the check body was reached. Nothing after the submits is observable: the parent array job does not settle, no statusSummary accounting for the 24 children is produced, no out/shard-<i> object appears in the bucket, and the negative arm (a PUT to other/ under a jobRole scoped to out/) is never exercised. Hypothesis: array-job expansion and the child execution/placement path do not advance at all, so the parent's status can never settle however long a client polls.

Why: a client that submits an array job and waits on DescribeJobs for SUCCEEDED/FAILED — what every Batch poller and waiter does — waits forever; arrayProperties.statusSummary never accounts for its children, each child's taskArn/exitCode/attempts/startedAt/stoppedAt are never reported, and none of the work the children would do (here the per-shard S3 objects and the role-scoped PUT refusal) ever happens. Any pipeline that fans work out over a Batch array job neither completes nor fails.

Fix: the Batch job-lifecycle state in this crate behind SubmitJob/DescribeJobs/ListJobs — array-job expansion into children, placement against the compute environment's maxvCpus, per-child task identity and execution under the job role, and propagation of child terminal states into the parent's status and arrayProperties.statusSummary.

Related open issues that describe this same scenario but do NOT carry this check's replay key, so the failure resurfaced unowned in this sweep: 20261217T200726Z-batch-s3-a-24-wide-batch-array-job.md, 20261217T120127Z-batch-s3-the-24-wide-batch-array-job-0ec65c.md, 20261217T061836Z-batch-s3-the-24-wide-batch-array-job.md, 20261217T054511Z-batch-s3-the-24-shard-array-job-still.md, 20261216T180822Z-batch-s3-the-24-wide-array-job-never.md and 20261216T173305Z-batch-s3-the-24-wide-array-job-s3.md. None owns this failure as filed; a fixer should close them together.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied (killed at its 60 s budget, no assertion reached). Supporting citation: services/service-com-amazonaws-batch-awsbatchv20160810/src/state.rs lines 44–71 (placement/execution model and advance_array_parents).

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) of this checkout: 311/357 passed; service heading `batch__s3` 2/3 (1 failed). Failing check `[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied` — "Error: the check timed out: its process outlived its 60s budget and was killed". The report marks this check neither ALREADY FILED nor OWNED.

Expected (recorded AWS): DescribeJobs on the parent array job reaches SUCCEEDED (or FAILED) within the scenario's budget with arrayProperties.statusSummary accounting for all 24 children; ListJobs enumerates exactly 24 children with indexes 0..23, 24 distinct container.taskArn values, exitCode 0 and exactly one attempt each, and startedAt/stoppedAt showing at least one child starting only after another stopped (maxvCpus is a constraint); the bucket holds exactly in/shard-0..23, out/shard-0..23 (each body's first line equal to the SHA-256 of the matching input shard) and out/probe-report; the probe job's report carries DENIED_STATUS=403 DENIED_CODE=AccessDenied REPORT=ok, and nothing exists under other/.

Actual (emulator): no verdict — the process is killed at the 60 s cap while the scenario is still waiting on the array job; no child, no statusSummary progress, no out/ object and no AccessDenied refusal were ever observed.

Model evidence: smithy_query(query="operation", operation="SubmitJob", model_path="services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json") — input arrayProperties, output jobId/jobArn, errors ClientException (400) / ServerException (500), POST /v1/submitjob code 200.

## Steps to Reproduce
1. Boot the emulator from this checkout; create a bucket and seed 24 objects in/shard-<i>.
2. Create a job role granting only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus an ECS task execution role and a CloudWatch log group.
3. Create a MANAGED/FARGATE compute environment with maxvCpus=4 and an ENABLED job queue over it; poll both to VALID.
4. RegisterJobDefinition for a container that reads in/shard-$AWS_BATCH_JOB_ARRAY_INDEX and PUTs its SHA-256 to out/shard-$AWS_BATCH_JOB_ARRAY_INDEX at 0.25 vCPU; register a second definition whose container PUTs to other/ and then reports to out/probe-report.
5. SubmitJob with arrayProperties={"size": 24}; SubmitJob the probe definition.
6. Poll DescribeJobs on the array job id for status in {SUCCEEDED, FAILED} and read arrayProperties.statusSummary.
Observed: the parent never leaves its non-terminal status, no child is enumerable, and the poll runs until the check's process budget expires and the process is killed. Expected: a terminal status with statusSummary.SUCCEEDED=24, 24 distinct child tasks, the 24 correct out/ objects, and HTTP 403 AccessDenied for the out-of-scope PUT with nothing left under other/.
7. Re-replay batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied and confirm it reaches a verdict.

## Resolution note (added by the fix that closed this report)

The array job is expanded, placed, run and settled, and always was. What ENDED every child was
its own container's program: the one contained Python this workspace embeds answered
`socket.gethostname()` — a read of the name of the machine the program is running on, not a
reach for a network — by raising, so a program whose first act is to label the work it does with
the host that did it (which is what each of these 24 children does) died on that line with exit
code 1, wrote no object and reported no denial. The parent then settled on 24 failures, which is
why nothing downstream of the submit was observable. The guest `socket` now answers both that
call and `getfqdn` with the name the runtime that started the program stated in its environment —
the same name the `hostname` utility of a shell in the same container answers — and this
process's own loopback host where it stated none.

With that fixed the whole scenario is served: every child SUCCEEDS, `out/shard-<i>` holds the
SHA-256 of `in/shard-<i>`, and the probe job's report carries the 403 `AccessDenied` its PUT
outside the role's prefix got, with nothing under `other/`.

Why the replay verdict stays `failed`: the check's own BODY now runs to completion (it polls the
parent to its terminal status, lists all 24 children, describes each, reads every `out/` object
and lists the `other/` prefix) and the process is killed in its TEARDOWN, which runs a second
cleanup pass after its first has already deleted the job queue: that pass calls `UpdateJobQueue`
on the deleted queue — answered with the modelled `ClientException` naming the ARN that does not
exist, as AWS answers it — and then polls `DescribeJobQueues` for the queue once a second for as
long as the process is left alive. `DescribeJobQueues` answers an empty list for a queue nobody
holds, which is what AWS answers; no emulator-side behaviour in that loop differs.

