Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id
Issue-Key: cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id|_poll_until#64|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.firehose#Firehose_20150804 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: 4868b925efb4e0f59f262398da043d2618017df2

# cloudfront__firehose__iam__logs__s3: the standard-logging-v2 S3+Firehose access-log join still reaches no verdict — the scenario consumes its entire per-check budget

> _Note: this issue was identified against the code base at commit `4868b925efb4e0f59f262398da043d2618017df2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution (standard logging v2 / delivery)

## Description
Cause 1 of 1: a distribution with two standard-logging-v2 deliveries (one to S3, one to a Firehose delivery stream) never produces access-log records that can be joined on the edge request id; the check is killed at its per-check cap having reached no assertion.
AWS: recorded behavior only. Standard logging v2 is configured through CloudWatch Logs delivery resources — a delivery source naming the distribution, delivery destinations for the S3 bucket and for the Firehose delivery stream, and a delivery joining each pair (all accepted only in us-east-1, regardless of the distribution's global scope, as the check notes). A viewer request served at the distribution's edge then yields ONE access-log record per delivery, and because both deliveries describe the same request, the two records carry the SAME edge request id (the `x-edge-request-id` / `cs(X-Edge-Request-Id)` field), which is what lets an operator join the S3-delivered log line to the Firehose-delivered one. The S3 records arrive gzipped under the destination prefix; the Firehose records arrive in the stream's S3 backup bucket.
Emulator: the scenario never gets that far — it exhausts the whole 60.0 s per-check budget without reaching an assertion, so neither delivery ever produces an observable record and the join on the edge request id cannot be evaluated.
Why: standard logging v2 is the only supported way to get CloudFront access logs to more than one destination, and the shared edge request id is the sole key that correlates the two. With no records at all, an operator cannot verify that a delivery was wired correctly, cannot correlate a request across destinations, and cannot build anything on CloudFront access logs.
Fix: the CloudFront edge data plane's access-log record emission plus the CloudWatch Logs delivery fan-out to the S3 and Firehose destinations (and the edge request id must be the same value in every record emitted for one viewer request).
Note: several resolved issues describe this same scenario reaching no verdict (20261125T050522Z-cloudfront-firehose-iam-logs-s3-the-standard-logging.md, 20261127T014514Z-..., 20261129T054141Z-..., 20261208T105120Z-cloudfront-firehose-iam-logs-s3-a-deployed-distribution.md). A resolved issue never covers a live failure, and this is not a refusal of a call they claimed to fix — the scenario simply still never converges — so it is filed here as the live finding.
Traces: cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (cloudfront__firehose__iam__logs__s3 1/2, 1 failed). The check carries no ALREADY FILED and no OWNED marker.

  [mismatch] cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id
    Error: Check timed out after 60.0s
    GROUP = "log-delivery"; SERVICES = ["cloudfront", "firehose", "iam", "logs", "s3"]
    (check source: _LOGS_REGION = "us-east-1" — "Standard logging v2's delivery source, its destinations and the Firehose delivery stream it can name are all accepted only in us-east-1, regardless of the distribution's own global scope.")

  Expected: after a viewer GET at the distribution's edge, the S3 destination receives a gzipped access-log object and the Firehose destination receives a record, and the two log lines carry the same edge request id so they join.
  Actual: the check never reaches an assertion inside its whole per-check budget — no access-log record is observable at either destination.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout; replay the behavioral suite (simparity-behavioral-aws-v1).
2. In us-east-1: create a log-destination S3 bucket, a Firehose delivery stream with an S3 backup bucket, and the IAM role the delivery assumes.
3. CreateDistribution over an origin, wait for Status Deployed.
4. Create a CloudWatch Logs delivery source naming the distribution, delivery destinations for the S3 bucket and for the Firehose stream, and a delivery joining the source to each destination.
5. Make a viewer GET through the distribution's published edge address, then poll the S3 destination prefix for a gzipped access-log object and the Firehose backup bucket for a record, and compare the edge request id field of the two log lines.
6. Re-run cloudfront__firehose__iam__logs__s3.standard-logging-v2-joins-s3-and-firehose-deliveries-on-edge-request-id.
