Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.sqsjob-worker-drains-queue-and-every-result-object-holds-the-independently-computed-answer
Issue-Key: ec2__s3__sqs__ssm.sqsjob-worker-drains-queue-and-every-result-object-holds-the-independently-computed-answer|_assert_jobs#7|Timeout|left = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: 6c4e02c2bfb568c582768561b4b2e91189966a15

# ec2__s3__sqs__ssm: the single-worker SQS drain scenario no longer reaches any verdict — the deploy/readiness/SendCommand walk is cut off at the 60 s cap, so the per-job result contract is unobservable

> _Note: this issue was identified against the code base at commit `6c4e02c2bfb568c582768561b4b2e91189966a15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
1 net-new root cause (Cause 1 of 1). The failing check is marked neither ALREADY FILED nor OWNED in the replay report, so no open issue carries its current replay key.

Already filed and NOT attributed to this failure: 20261209T035614Z-ec2-s3-sqs-ssm-the-in-guest-data.md (open) DOES list this check id in its Issue-Trace-Ids, but the replay key it carries for it is `...|_assert_jobs#7|AssertionError|assert got["sha256"] == spec["sha256"], (` — i.e. that issue was grounded in the check REACHING its digest assertion and getting the wrong answer. In this replay the check never reaches that assertion at all: it is killed at the harness cap with no traceback, so the report does not mark it owned and the grounding has moved. 20261211T001422Z-ec2-s3-sqs-ssm-the-two-worker-sqs.md (open) records the same 'cut off at 60 s' shape for the sibling two-worker check and carries only that check id. 20261114T172248Z-ec2-s3-sqs-ssm-aws-runshellscript-invocations-that.md and 20261129T231503Z-ec2-s3-sqs-ssm-the-guest-written-s3.md (open) describe the AWS-RunShellScript guest seam for other checks and carry neither this check id nor this key. Confirm a fix by re-replaying the check id in trace_ids, not by any of those issues' repros.

Cause 1 of 1: the instance-hosted single-worker SQS drain scenario produces no observable step inside the check's budget, so none of its graded claims — the worker's per-job result, the exactly-one-version-per-result-key contract, or the drained-queue counters — can be observed. Failing check: ec2__s3__sqs__ssm.sqsjob-worker-drains-queue-and-every-result-object-holds-the-independently-computed-answer.

AWS: recorded behavior only for the end-to-end wiring; the individual calls are modelled. Smithy (com.amazonaws.ssm#AmazonSSM): DescribeInstanceInformation -> output InstanceInformationList (paginated), errors InternalServerError 500 / InvalidInstanceId 400 / InvalidFilterKey 400; SendCommand -> input DocumentName @required (pattern ^[a-zA-Z0-9_\-.:/]{3,128}$), InstanceIds @length max 50, output Command, errors InvalidInstanceId / InvalidDocument / InvalidParameters / UnsupportedPlatformType (400) and InternalServerError (500); GetCommandInvocation -> output Status (CommandInvocationStatus enum), ResponseCode (default 0), StandardOutputContent @length max 24000, StandardErrorContent @length max 8000, errors InvalidCommandId / InvalidInstanceId / InvocationDoesNotExist. What the recording shows AWS doing: a t3.micro launched from the AMI named by /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 with an AmazonSSMManagedInstanceCore instance profile becomes SSM-managed (DescribeInstanceInformation reports PingStatus 'Online'); a SendCommand of AWS-RunShellScript settles in a terminal CommandInvocationStatus with ResponseCode 0; the in-guest worker receives all six queued messages, fetches each in/<job> object, reduces object_bytes+salt to a SHA-256 digest, writes sha256=<digest> bytes=<len> job=<job> to results/<job>.out exactly once and deletes the message; the versioned bucket then holds exactly one version and no delete marker per result key; GetQueueAttributes reports '0' for all three Approximate* depth counters; and two ReceiveMessage long polls at WaitTimeSeconds 20 return no Messages.

Emulator: the check never reaches any of those assertions — the replay reports only 'Error: Check timed out after 60.0s', with no traceback and no emulator response to compare. Nothing in this check imposes a mandatory wall-clock wait: its waits are all early-exit polls (_poll on PingStatus with timeout_s=600, _poll on the queue counters with timeout_s=300) that return as soon as the predicate holds, so on a faithful target the walk settles well inside the cap — and at commit dd9aa48 it DID settle inside the cap and reached the digest assertion, which is how 20261209T035614Z came to be grounded in that assertion. The walk now cut off is: CreateVpc (+vpc_available waiter), ModifyVpcAttribute x2, CreateSubnet, CreateInternetGateway/AttachInternetGateway/CreateRouteTable/CreateRoute/AssociateRouteTable, CreateSecurityGroup, CreateBucket + PutBucketTagging + PutBucketVersioning, 6x PutObject, CreateQueue(VisibilityTimeout 120, ReceiveMessageWaitTimeSeconds 20) + GetQueueAttributes, 6x SendMessage, CreateRole/AttachRolePolicy/instance profile, GetParameter for the AMI, RunInstances, then the DescribeInstanceInformation readiness poll and the AWS-RunShellScript phase. The report carries no per-call detail, so WHICH stage stalls cannot be attributed from it. Hypothesis, consistent with the sibling causes already filed for this same launch+SSM pattern: the guest never becomes a usable SSM target or its invocation never settles, so the readiness poll (or the first guest phase) consumes the whole budget.

Why: this is the ordinary 'one EC2 worker drains an SQS queue and writes a result object per message' shape. With the scenario producing nothing observable, a client cannot rely on — or even see — any of the guarantees it depends on: that the worker reduces the object the S3 plane actually holds, that each message yields exactly one result write (one version, no delete marker), that the message is deleted, and that the queue reports empty afterwards. A caller cannot tell a working emulator from one that silently never runs the worker, and the previously-detected wrong-digest corruption is now masked by the scenario not completing at all.

Fix: the EC2 instance lifecycle plus the SSM managed-node/RunCommand execution path in the ec2 and ssm service crates — a RunInstances instance carrying an SSM-capable instance profile must appear through DescribeInstanceInformation with PingStatus 'Online' promptly, and its SendCommand invocation must execute and settle in a terminal status with its stdout/stderr, after which the guest's SQS receive/delete handling and its S3 reads and writes follow. Whichever of those stages is consuming the budget must settle well inside a client-sized budget, since an emulated launch has no real boot to wait for.

Traces: ec2__s3__sqs__ssm.sqsjob-worker-drains-queue-and-every-result-object-holds-the-independently-computed-answer.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against the emulator built from this checkout: 3107/3434 passed (90.5%), 267 mismatched, 60 errored, 0 skipped, bootstrap_signal false. Under the report heading `ec2__s3__sqs__ssm` this check is listed as a failure and is marked neither ALREADY FILED nor OWNED; the sibling failures under the same heading ARE marked OWNED and are skipped.

[mismatch] ec2__s3__sqs__ssm.sqsjob-worker-drains-queue-and-every-result-object-holds-the-independently-computed-answer
  Error: Check timed out after 60.0s

No assertion was reached, so there is no diverging HTTP status, error code or error message to quote: the check is killed before its first graded claim. The claims that never get evaluated, in order, are:
- GetCommandInvocation ResponseCode == 0 for the AWS-RunShellScript worker phase (an assertion message quoting rc and the last 600 bytes of StandardErrorContent);
- the worker's JSON report naming exactly the six queued jobs job-00..job-05;
- per job: errors == [], writes == 1, deletes >= 1, message_ids == [the MessageId SendMessage returned], sha256 == sha256(object_bytes + salt_bytes) computed independently by the check, and bytes == len(object)+len(salt);
- the result object results/<job>.out holding exactly b"sha256=<digest> bytes=<n> job=<job>\n";
- ListObjectVersions reporting exactly one version and no delete marker for each result key;
- GetQueueAttributes reporting '0' for ApproximateNumberOfMessages, ApproximateNumberOfMessagesNotVisible and ApproximateNumberOfMessagesDelayed, followed by two ReceiveMessage long polls (MaxNumberOfMessages 10, WaitTimeSeconds 20) returning no Messages;
- ListObjectsV2 showing exactly the six in/<job> inputs and the six results/<job>.out results and nothing else.

Expected (AWS): the scenario completes and every claim above holds.
Actual (emulator): no step of it is observable within the 60 s cap.

This is not a harness-budget artifact: every wait in the check is an early-exit poll (_poll(..., timeout_s=600) on PingStatus, _poll(..., timeout_s=300) on the queue counters) that returns as soon as its predicate holds, so a settling target finishes well inside the cap — and an earlier replay of this same check id DID reach the per-job sha256 assertion (that is the replay key recorded in 20261209T035614Z-ec2-s3-sqs-ssm-the-in-guest-data.md).

Fixed vs variable: the requirement is that the scenario settle and the claims above hold. The generated VPC/subnet/bucket/queue/role/instance names and ids, the six job ids, the per-run salts and digests, and the emulator's host:port are per-run values filling the template and are not part of the requirement.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 and re-run the check id in trace_ids (report heading `ec2__s3__sqs__ssm`). It must reach and pass its graded claims, not merely take longer.
2. By hand, against the emulator:
   a. ec2:CreateVpc 10.74.0.0/16, wait the vpc_available waiter, ModifyVpcAttribute EnableDnsSupport and EnableDnsHostnames, CreateSubnet 10.74.10.0/24 in an AZ that offers t3.micro, CreateInternetGateway + AttachInternetGateway, CreateRouteTable + CreateRoute 0.0.0.0/0 to the gateway + AssociateRouteTable, CreateSecurityGroup.
   b. s3:CreateBucket with versioning Enabled; PutObject six inputs in/job-00 .. in/job-05 of 4096*(i+1) bytes you generate yourself. sqs:CreateQueue with VisibilityTimeout=120 and ReceiveMessageWaitTimeSeconds=20; SendMessage one body per job: {"job":"<job>","input_key":"in/<job>","salt":"<salt>"}.
   c. iam:CreateRole trusted by ec2.amazonaws.com, AttachRolePolicy arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore plus s3:GetObject/PutObject on the bucket and sqs receive/delete on the queue, and an instance profile for it.
   d. ssm:GetParameter(Name='/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64') and ec2:RunInstances one t3.micro with that profile, a public IP and MetadataOptions HttpTokens=required.
   e. Poll ssm:DescribeInstanceInformation for PingStatus == 'Online'.
      -> AWS: the node reports Online promptly.
      -> Emulator: the walk produces no observable step and the check is cut off at 60 s; this is the first stage to check.
   f. ssm:SendCommand DocumentName='AWS-RunShellScript' with the worker script, then ssm:GetCommandInvocation until a terminal Status.
      -> AWS: terminal Status with ResponseCode 0 and the worker's JSON report on StandardOutputContent.
   g. Assert, per job: exactly one result write, the message deleted, the reported sha256 equal to sha256(object_bytes + salt_bytes) you computed yourself, results/<job>.out holding b"sha256=<digest> bytes=<n> job=<job>\n", exactly one S3 version and no delete marker for that key; then all three Approximate* queue counters at '0' and two 20 s long polls returning no Messages; then exactly the six inputs and six results in the bucket and nothing else.
3. Re-replay to confirm the fix: ec2__s3__sqs__ssm.sqsjob-worker-drains-queue-and-every-result-object-holds-the-independently-computed-answer.
