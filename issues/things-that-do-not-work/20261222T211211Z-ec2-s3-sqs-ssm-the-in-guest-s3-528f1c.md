Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer
Issue-Key: ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer|_drain#7|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: c793a15818dc8166c6caef90b0d98e9d35102cff

# ec2__s3__sqs__ssm: the in-guest S3-event scenario still reaches no verdict — the check is killed at its 60 s budget before any S3 notification is graded

> _Note: this issue was identified against the code base at commit `c793a15818dc8166c6caef90b0d98e9d35102cff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceInformation

## Description
Cause 1 of 1: the scenario in which a private instance's job writes derived objects through an S3 gateway endpoint and every S3 event lands in SQS produces no observable answer — the replay is killed at its budget (`Check timed out after 60.0s`) with no assertion graded and no SQS message examined. This failure was marked neither ALREADY FILED nor OWNED by the suite, so no open issue carries its replay key. Related but NOT covering: open issue 20261219T061229Z-ec2-s3-sqs-ssm-the-in-guest-s3.md describes the same scenario but does not carry this check's current replay key (the kill frame differs), and 20261216T063654Z-ec2-s3-sqs-ssm-the-single-worker-sqs.md / 20261114T172248Z-ec2-s3-sqs-ssm-aws-runshellscript-invocations-that.md cover sibling checks of the group, not this one.

AWS: the fixture barrier this check never passes is modelled state. ec2:CreateVpcEndpoint for com.amazonaws.<region>.ssm/.ssmmessages/.ec2messages reaches State 'available', a Gateway endpoint for com.amazonaws.<region>.s3 attaches to the private route table, and an instance launched from the AL2023 public parameter with an instance profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore registers so that ssm:DescribeInstanceInformation lists it (Smithy com.amazonaws.ssm#AmazonSSM: DescribeInstanceInformation -> InstanceInformationList; InstanceInformation$PingStatus -> PingStatus enum Online/ConnectionLost/Inactive) with PingStatus 'Online', and ssm:SendCommand(AWS-RunShellScript) + ssm:GetCommandInvocation return Status 'Success' (Smithy: GetCommandInvocation$Status -> CommandInvocationStatus, $StandardOutputContent @length max 24000, $ResponseCode default 0) carrying the job's stdout. On that basis — the behavior actually graded, recorded behavior only for the notification payload shape — a bucket notification configuration with s3:ObjectCreated:*/s3:ObjectRemoved:* filtered to prefix `out/` on one queue and s3:ObjectCreated:* filtered to prefix `in/` on another delivers exactly one record per object written under `out/`, each carrying that object's eTag, size and sequencer; an overwrite and a delete of a key raise its sequencer; and the `in/` queue receives nothing for `out/` keys because the prefix filter is exclusive. Object count, key names and byte sizes are the request's values.

Emulator: nothing of that is answered. The replay reports `[mismatch] ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer -> Check timed out after 60.0s`; the whole budget is spent in the fixture's wait loops (interface endpoints polled to `available`, then DescribeInstanceInformation polled for PingStatus 'Online', then the SendCommand/GetCommandInvocation phase that runs the in-guest job). No event record, eTag, size or sequencer is ever produced, and the emptiness pre-condition on both queues is never even established. Hypothesis: one of those fixture states never settles, so the scenario is dead before its first claim.

Why: a client cannot verify S3 event notification delivery end to end against this emulator. A missing, duplicated or mis-shaped notification is indistinguishable from a correct one, prefix-filter isolation cannot be demonstrated, sequencer ordering across an overwrite and a delete cannot be observed, and a private-subnet estate built on interface endpoints plus an S3 gateway endpoint cannot be shown to work at all — every such test hangs instead of resolving.

Fix: the fixture path the replay stalls in — VPC interface-endpoint provisioning reaching State 'available', the RunInstances boot path and the SSM managed-node registration state DescribeInstanceInformation reads, and the Run Command execution path GetCommandInvocation reports — and then the S3 bucket-notification delivery that must publish one record per matching object into the configured queue with that object's eTag, size and sequencer.

Traces: ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer.

## Evidence
Failing check ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer, verdict [mismatch].
Actual (emulator): "Error: Check timed out after 60.0s" — the process is killed with no assertion graded; neither queue is drained, no ReceiveMessage record is inspected, and no in-guest job output exists.
Expected (AWS): the fixture settles (three interface endpoints State 'available', the S3 Gateway endpoint on the private route table, the node Online in DescribeInstanceInformation, GetCommandInvocation Status 'Success' with ResponseCode 0 and the job manifest on stdout), then the `out/` queue receives one s3:ObjectCreated record per key the job wrote whose eTag, size and sequencer match the stored bytes; an overwrite and a delete of a key produce records with a strictly higher sequencer (the delete as s3:ObjectRemoved), and the `in/` queue receives nothing for the `out/` keys.
Bucket names, queue names, instance ids, the generated name prefix and the nonce are per-run values and are not part of the requirement; the requirement is that the fixture states settle and that each notification record describes the bytes actually stored.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Run check ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer. It creates a VPC (10.72.0.0/16) with DNS support/hostnames, a private /24 subnet and route table, interface endpoints for com.amazonaws.<region>.ssm/.ssmmessages/.ec2messages polled to State 'available', and a com.amazonaws.<region>.s3 Gateway endpoint on that route table.
3. It creates a bucket, two SQS queues whose policies allow s3.amazonaws.com from the account, calls PutBucketNotificationConfiguration with s3:ObjectCreated:*/s3:ObjectRemoved:* filtered to prefix `out/` on one queue and s3:ObjectCreated:* filtered to prefix `in/` on the other, and PUTs a 1 MiB `in/source` object.
4. It launches one private t3.micro from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 with an instance profile carrying AmazonSSMManagedInstanceCore and polls ssm:DescribeInstanceInformation for PingStatus 'Online'. Observe that the emulator does not get past this fixture inside the 60 s budget.
5. Compare with AWS, where the node comes Online, SendCommand/GetCommandInvocation return Status 'Success' with the job manifest, and ReceiveMessage on the `out/` queue yields one record per written key with matching eTag, size and sequencer while the `in/` queue stays empty.
6. Re-replay check ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer to confirm the fix.
