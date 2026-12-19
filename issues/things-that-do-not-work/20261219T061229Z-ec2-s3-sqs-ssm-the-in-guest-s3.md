Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer
Issue-Key: ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer|_drain#7|Timeout|return out
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: f7a365e78d5192f8aaaaa0e3f8e7b048c0416c15

# ec2__s3__sqs__ssm: the in-guest S3-event scenario never completes — the check is killed at the 60 s budget before any S3 notification is graded

> _Note: this issue was identified against the code base at commit `f7a365e78d5192f8aaaaa0e3f8e7b048c0416c15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Cause 1 of 1: the scenario in which a private instance's job writes objects through an S3 gateway endpoint and every S3 event lands in SQS reaches no verdict — the check is killed at the suite's 60 s budget with no assertion graded. No open issue carries this check (the suite marked it neither ALREADY FILED nor OWNED); the sibling checks of the same group are owned by 20261209T035614Z-ec2-s3-sqs-ssm-the-in-guest-data.md, 20261216T063654Z-ec2-s3-sqs-ssm-the-single-worker-sqs.md and 20261211T001422Z-ec2-s3-sqs-ssm-the-two-worker-sqs.md, none of which lists this one.

AWS: recorded behavior only for the settle; the behavior graded afterwards is S3's and SQS's. A bucket notification configuration with three queue configurations (s3:ObjectCreated:* and s3:ObjectRemoved:* filtered to prefix `out/` on one queue, s3:ObjectCreated:* filtered to prefix `in/` on another) delivers, for exactly the 20 keys the in-guest job writes under `out/`, one event record per object carrying that object's eTag, size and a sequencer; an overwrite and a delete of the same key raise the sequencer; and the `in/` queue receives nothing for keys written under `out/` (the prefix filter is exclusive). The object count, byte sizes and key names are the request's values; the eTag/size/sequencer must match the bytes actually stored.

Emulator: "Error: Check timed out after 60.0s" — the process is killed with nothing recorded. Hypothesis: the fixture barrier does not complete in budget. Its waits, in order, are the vpc_available waiter, three interface endpoints (ssm, ssmmessages, ec2messages) polled to state `available` (interval 10 s, cap 420 s), the S3 gateway endpoint on the private route table, bucket/queue/notification setup, RunInstances of one private t3.micro from the AL2023 AMI resolved through ssm:GetParameter, and then the guest becoming an Online managed node and running its job through SendCommand. Any one of those that never settles consumes the whole budget.

Why: a client cannot verify S3 event notifications end to end against this emulator — neither that exactly the matching prefix produces events, nor that each record's eTag, size and sequencer describe the bytes written, nor that an overwrite and a delete order by sequencer. A missing or mis-shaped notification is indistinguishable from a working one, and a private-subnet estate (interface endpoints plus an S3 gateway endpoint) cannot be shown to work at all.

Fix: the fixture path the check stalls in — VPC interface-endpoint provisioning reaching `available`, the instance boot path and its SSM managed-node registration (the state ssm:DescribeInstanceInformation reads) and the in-guest execution SendCommand drives — and then the S3 bucket-notification delivery that must publish one record per matching object into the configured queue with that object's eTag, size and sequencer.

Traces: ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer.

## Evidence
ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer [mismatch]
Actual: "Error: Check timed out after 60.0s" — killed with no assertion graded and no SQS message examined.
Expected: after the fixture settles (three interface endpoints `available`, the S3 gateway endpoint on the private route table, the guest Online as a managed node), the guest's job writes 20 derived objects under `out/` from a 1 MiB `in/source` object, and the `out/` queue receives one s3:ObjectCreated record per written key whose eTag, size and sequencer match the stored bytes; a 4 KiB overwrite and a delete of a key raise its sequencer and produce an s3:ObjectRemoved record; the `in/` queue receives nothing for the `out/` keys. (Bucket, queue and instance names/ids are per-run values.)

## Steps to Reproduce
Replay the behavioral suite and re-run ec2__s3__sqs__ssm.instance-job-writes-objects-and-every-s3-event-lands-in-sqs-with-matching-etag-size-sequencer. Individually:
1. Create a VPC (10.72.0.0/16) with DNS support and hostnames, one private /24 subnet and its route table; create interface endpoints for com.amazonaws.<region>.ssm, .ssmmessages and .ec2messages with PrivateDnsEnabled and poll each to state `available`; create the com.amazonaws.<region>.s3 Gateway endpoint on that route table.
2. Create a bucket, two SQS queues with policies allowing s3.amazonaws.com from this account, and PutBucketNotificationConfiguration with s3:ObjectCreated:*/s3:ObjectRemoved:* filtered to prefix `out/` on one queue and s3:ObjectCreated:* filtered to prefix `in/` on the other; PutObject a 1 MiB `in/source`.
3. RunInstances one private t3.micro from the AL2023 AMI with an instance profile carrying AmazonSSMManagedInstanceCore, wait for it to come Online in ssm:DescribeInstanceInformation — the emulator does not get past this fixture inside the 60 s budget — and run the job that writes the 20 `out/` objects.
4. ReceiveMessage from both queues and compare each record's key, eTag, size and sequencer with the objects stored; overwrite and delete one key and confirm the sequencer rises and the `in/` queue stays empty.
