Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__efs.deploy-cfn-efs-maxio-replacement-under-elastic-throughput-rejected
Issue-Key: cloudformation__efs.deploy-cfn-efs-maxio-replacement-under-elastic-throughput-rejected|run#18|AssertionError|assert rows[-1] != ("Share", "UPDATE_COMPLETE") and ("Share", "UPDATE_FAILED") in rows, (
Issue-Finder-Service: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# cloudformation__efs: a refused AWS::EFS::FileSystem replacement records a trailing UPDATE_COMPLETE event for the failed resource during the rollback

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackEvents

## Description
Cause 1 of 1: when an UpdateStack that would replace an elastic-throughput AWS::EFS::FileSystem with PerformanceMode maxIO is refused, the stack correctly ends UPDATE_ROLLBACK_COMPLETE, but the resource's own event rows end with an UPDATE_COMPLETE for the resource whose update failed. (Not covered by the open issue 20261217T000545Z-cloudformation-efs-2-net-new-causes-a-create.md, whose second cause is the wording of the embedded EFS refusal sentence and whose replay key for this check is the later `assert len(reasons) == 1` line; this failure is a different, earlier assertion on the event sequence itself.)

AWS: recorded behavior only — the Smithy model constrains ResourceStatus values but not which ones a rollback records. The recording shows that a resource whose update is refused is recorded UPDATE_FAILED, the stack then rolls back to UPDATE_ROLLBACK_COMPLETE, and no later non-IN_PROGRESS event for that resource reports UPDATE_COMPLETE, because the resource was never updated: the check asserts the resource's decisive rows contain ('Share','UPDATE_FAILED') and that the LAST decisive row is not ('Share','UPDATE_COMPLETE').

Emulator: the stack status is right (UPDATE_ROLLBACK_COMPLETE) and the UPDATE_FAILED row is recorded, but a further UPDATE_COMPLETE row for the same logical resource is appended during the rollback, so DescribeStackEvents reads, oldest first, [('Share','CREATE_COMPLETE'), ('Share','UPDATE_FAILED'), ('Share','UPDATE_COMPLETE')].

Why: clients and deployment tooling read DescribeStackEvents to find which resource failed and what state it ended in; a trailing UPDATE_COMPLETE makes a refused replacement read as a successful update of that resource, so a client concludes the file system took the new PerformanceMode when it did not, and automation that keys off the resource's last decisive status mis-reports a rolled-back update as applied.

Fix: the resource-event recording of the CloudFormation stack-update rollback path — the UPDATE_ROLLBACK phase must not record an UPDATE_COMPLETE event for the resource whose own update failed (its last decisive event stays UPDATE_FAILED).

Traces: cloudformation__efs.deploy-cfn-efs-maxio-replacement-under-elastic-throughput-rejected.

## Evidence
Expected: after the refused maxIO replacement the Share resource's decisive (non-*_IN_PROGRESS) event rows contain ('Share','UPDATE_FAILED') and do not end with ('Share','UPDATE_COMPLETE').
Actual: AssertionError: the file system's own rows do not show the refused replacement: [('Share', 'CREATE_COMPLETE'), ('Share', 'UPDATE_FAILED'), ('Share', 'UPDATE_COMPLETE')] — the stack status itself is UPDATE_ROLLBACK_COMPLETE, so only the per-resource event sequence diverges. The logical id 'Share' is this template's name for the resource, not a requirement.

## Steps to Reproduce
1. CreateStack with a single AWS::EFS::FileSystem of PerformanceMode 'generalPurpose' and ThroughputMode 'elastic'; wait CREATE_COMPLETE.
2. UpdateStack with the same template but PerformanceMode 'maxIO' (a refused combination); poll DescribeStacks until UPDATE_ROLLBACK_COMPLETE.
3. Read DescribeStackEvents and keep the non-*_IN_PROGRESS rows for that logical resource: an UPDATE_COMPLETE row is recorded after the UPDATE_FAILED row, so the resource's last decisive status is UPDATE_COMPLETE.
