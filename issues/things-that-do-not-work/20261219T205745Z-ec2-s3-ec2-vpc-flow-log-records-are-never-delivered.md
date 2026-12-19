Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3.log-vpc-flow-logs-custom-format-field-order-follows-config ec2__s3.log-vpc-flow-logs-s3-accept-and-rejected-records
Issue-Key: ec2__s3.log-vpc-flow-logs-custom-format-field-order-follows-config|_poll_s3_records#24|Timeout|time.sleep(20)
Issue-Key: ec2__s3.log-vpc-flow-logs-s3-accept-and-rejected-records|_poll_s3_records#29|Timeout|time.sleep(20)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# ec2: VPC flow-log records are never delivered to S3, so flow-log capture checks run to their 600s cap

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFlowLogs

## Description
Cause 1 of 1: flow logs configured with an S3 destination never produce the log objects a reader polls for, so every check that waits for a delivered record consumes its entire budget.

AWS: a flow log created on an ENI with an S3 destination delivers gzipped record files into the bucket within the configured aggregation interval plus the documented publishing buffer (the checks allow 60s intervals and poll for up to 600s, per https://docs.aws.amazon.com/vpc/latest/userguide/flow-logs.html). The records carry the fields of the configured LogFormat, in the configured ORDER, under either the plain key layout or Hive-compatible per-hour partitions (https://docs.aws.amazon.com/vpc/latest/userguide/flow-logs-s3-path.html), and include both the SG-accepted (ACCEPT) and SG-blocked (REJECT) connections the traffic caused, split across several records by the aggregation interval.

Emulator: neither check ever observes a delivered flow-log object or record — both are killed at the 600.0s cap while still polling, so no field order, no key layout and no ACCEPT/REJECT record can be read back.

Why: a client that configures VPC flow logs to S3 and then reads them (the entire point of the feature) finds the destination empty forever; any consumer pipeline built on flow-log objects never starts.

Fix: the flow-log delivery path for S3 destinations (the component that materialises records for a flow log and writes them under the destination's key layout) and the record formatter that honours the configured LogFormat order. The open issue 20261217T035410Z-ec2-s3-ec2-8-net-new-causes-in-vpc-transit.md covers other flow-log causes in this service; neither of these two checks is listed by it.

Traces: ec2__s3.log-vpc-flow-logs-custom-format-field-order-follows-config, ec2__s3.log-vpc-flow-logs-s3-accept-and-rejected-records.

## Evidence
Expected: within the 600s polling budget, S3 holds flow-log objects whose decoded columns follow each configured LogFormat (two logs on one ENI differing only by swapping srcaddr and dstport, one plain-key and one Hive-partitioned), and records showing both ACCEPT and REJECT for the caused connections.
Actual: both checks end with "Error: Check timed out after 600.0s" — no flow-log object or record was ever observed.

## Steps to Reproduce
1. Create a VPC, subnet, SG and an instance; create two flow logs on the ENI with LogDestinationType=s3, 60s aggregation interval, custom LogFormats differing only by field order, one with plain keys and one with HiveCompatiblePartitions.
2. Drive accepted and SG-blocked traffic to the instance.
3. Poll the destination bucket for flow-log objects for up to 600s — none arrive.
