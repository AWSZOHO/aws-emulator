Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once
Issue-Key: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once|_terminate_and_wait#7|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: 1cf5bc797aa7c95807f7f3adf7efaf68e19ab825

# ec2__s3__sqs__ssm: the two-worker/one-queue exactly-once scenario reaches no verdict — the run is cut off at the 60 s harness cap before any partition assertion

> _Note: this issue was identified against the code base at commit `1cf5bc797aa7c95807f7f3adf7efaf68e19ab825`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
Cause 1 of 1: the two-worker SQS partition scenario never produces its effect. The whole bring-up-and-drain walk (VPC/subnet/security group, instance profile with AmazonSSMManagedInstanceCore, two EC2 managed nodes, a queue seeded with 12 jobs, then Run Command-driven polling from both nodes) consumes the entire per-check budget, so not one of the exactly-once or in-flight-invisibility assertions is ever graded.

AWS: recorded behaviour plus the documented visibility-timeout contract (https://docs.aws.amazon.com/AWSSimpleQueueService/latest/SQSDeveloperGuide/sqs-visibility-timeout.html). Two workers polling one standard queue each receive distinct messages: a message received by one worker is invisible to the other for the duration of its visibility timeout and becomes receivable again when the timeout lapses or ChangeMessageVisibility sets it to 0, so across the two workers every one of the 12 jobs is processed and its result object written to S3 exactly once, with no job unprocessed and no duplicate object. The same recordings pin two refusals on the data path: DeleteMessage/ChangeMessageVisibility with a receipt handle that was never issued is refused with the fixed message "The input receipt handle is invalid." (no variable part), and a conditional S3 write that loses the race is refused with a message beginning "At least one of the pre-conditions you specified did not hold".
Emulator: the check is killed with 'Error: Check timed out after 60.0s' having reached no assertion, so nothing about any status, error code or message diverged — what diverges is that the scenario produces no observable progress inside the budget the suite gives it. Hypothesis: one of the awaited conditions on the path to the drain never becomes true (the managed nodes never register with SSM, or the Run Command invocations that poll the queue never settle), so the run never gets as far as receiving a message on either worker.
Why: a client that fans a queue out across several workers — the standard SQS consumer-pool pattern — cannot verify, or rely on, the single property the pattern depends on: that a message held in flight by one consumer is not handed to another, and that each job's result is written once. Against this emulator the whole scenario simply hangs, so the exactly-once guarantee is neither honoured nor refuted and a caller gets no signal at all.
Fix: whichever stage of the path stalls — the EC2/SSM managed-node bring-up and Run Command invocation lifecycle that the workers run through, and the SQS receive/visibility bookkeeping (per-receive visibility timeout, receipt-handle issuance, in-flight exclusion) the drain exercises — must make progress so the queue partition becomes observable. A fixer should instrument the run to find the first awaited condition that never becomes true before changing behaviour.
Traces: ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once.

Related but not covering: open issue 20261216T063654Z-ec2-s3-sqs-ssm-the-single-worker-sqs.md covers the SINGLE-worker drain scenario and 20261219T061229Z-ec2-s3-sqs-ssm-the-in-guest-s3.md the in-guest S3-event scenario; neither carries this check's two-worker partition, and the replay did not mark this check as owned by either.

## Evidence
Failing check ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once, verdict [mismatch], detail 'Error: Check timed out after 60.0s'.

Expected (AWS): after building a VPC/subnet/security group, an instance profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore, two t3.micro Amazon Linux managed nodes, an S3 bucket and a queue seeded with 12 jobs of 4096 input bytes, the two workers driven by ssm:SendCommand drain the queue so that every job's result object exists in S3 exactly once (no missing job, no duplicate); a message held in flight by one worker under a 900 s visibility timeout is not returned to the other until it is released; DeleteMessage with the never-issued handle 'sim2real-not-a-receipt-handle' is refused with "The input receipt handle is invalid."; and a losing conditional write is refused with "At least one of the pre-conditions you specified did not hold".

Actual (emulator): none of this is reached. The check is killed at the 60 s budget with no assertion executed, so the partition, the in-flight invisibility and both refusals are ungraded. Bucket names, queue URLs, instance ids and job payloads are per-run values; the requirement is the exactly-once partition across two consumers and the in-flight exclusion that produces it.

## Steps to Reproduce
1. Create a VPC (10.81.0.0/16), a subnet (10.81.10.0/24) in a usable AZ, and a security group.
2. Create an IAM role/instance profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore.
3. Resolve /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 via ssm:GetParameter and ec2:RunInstances two t3.micro nodes from it into that subnet with the profile attached; wait for both to appear in ssm:DescribeInstanceInformation.
4. Create an S3 bucket and an SQS queue, then sqs:SendMessage 12 jobs of 4096 input bytes each.
5. Drive both nodes with ssm:SendCommand to poll the queue (ReceiveMessage with a 90 s work visibility timeout, a 900 s hold on one message), write each job's result to S3 and DeleteMessage.
6. Assert every job's result object exists exactly once, that the held message is invisible to the other worker until released, that sqs:DeleteMessage with the handle 'sim2real-not-a-receipt-handle' is refused with "The input receipt handle is invalid.", and that the losing conditional S3 write is refused with "At least one of the pre-conditions you specified did not hold". Against the emulator the run never gets this far.
7. Re-replay check ec2__s3__sqs__ssm.sqsrace-two-workers-one-queue-write-every-job-result-exactly-once.
