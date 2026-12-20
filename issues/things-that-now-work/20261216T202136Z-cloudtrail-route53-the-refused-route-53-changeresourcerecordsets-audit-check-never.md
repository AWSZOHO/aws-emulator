Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__route53.change-resource-record-sets-refused-batch-audited-with-its-error-code
Issue-Key: cloudtrail__route53.change-resource-record-sets-refused-batch-audited-with-its-error-code|run#22|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# The refused Route 53 ChangeResourceRecordSets audit check never reaches a verdict (times out at 60s)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
Cause 1 of 1: the path that refuses a Route 53 record-set change batch and then reads its audit record does not complete inside the check budget — no verdict is produced.

AWS: a refused ChangeResourceRecordSets batch is recorded in CloudTrail (Route 53 is a global service recorded in us-east-1) with eventSource route53.amazonaws.com, the batch in requestParameters, and the refusal's errorCode on the record; the record is retrievable within minutes. Recorded behavior only.

Emulator: the check is killed at 60s ("Check timed out after 60.0s") — either the refusal or, more likely, the audit record the check polls for never arrives, so nothing can be asserted.

Hypothesis: the stall is the same missing audit path seen across this sweep (no management events for most sources reach event history); the timeout itself is the finding.

Why: a client auditing DNS changes gets no record and a poll that never ends.

Fix: the CloudTrail event-history recorder/state for route53 management events (and whatever leaves the refused call pending).

Traces: cloudtrail__route53.change-resource-record-sets-refused-batch-audited-with-its-error-code.

## Evidence
Expected: the refused ChangeResourceRecordSets batch is found in event history with its errorCode, inside the check's budget.
Actual: "Check timed out after 60.0s" — no verdict.

## Steps to Reproduce
1. Create a hosted zone and submit a ChangeResourceRecordSets batch that Route 53 refuses.
2. Poll cloudtrail for the ChangeResourceRecordSets record and its errorCode.
3. Observe the check never terminates within 60s.
