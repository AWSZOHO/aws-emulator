Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: directconnect__iam.describe-connections-arn-scoped-grant-unscoped-call-denied
Issue-Key: directconnect__iam.describe-connections-arn-scoped-grant-unscoped-call-denied|run#14|AssertionError|assert status == "ok", f"id-scoped call under a * grant answered {status!r}: {by_id!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.directconnect#OvertureService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# DescribeConnections by connectionId reports an existing connection as nonexistent

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnections

## Description
Cause 1 of 1: an id-scoped DescribeConnections cannot find a connection the same account just created.
AWS: DescribeConnections with a `connectionId` that exists in the caller's account, under a policy whose Resource is `*`, returns that connection's description (HTTP 200). A nonexistent id is what draws `DirectConnectClientException` with a message of the form `Connection ID <id> does not exist` — where <id> is the id from the request — so that error is reserved for ids the account does not own. Smithy (directconnect): DescribeConnections models DirectConnectServerException and DirectConnectClientException only; the "does not exist" wording is recorded behavior only.
Emulator: the id-scoped call for a connection that was created in this same run is refused with `DirectConnectClientException` and `Connection ID <id> does not exist`, while the unscoped call is served.
Why: a client cannot read back a connection by its own id — every per-connection read, poll and wait fails with a not-found error against a resource that demonstrably exists, which also makes the ARN-scoped authorization leg of the check undecidable.
Fix: the lookup in the directconnect DescribeConnections handler (its connectionId filter against the stored connections), not the authorization path.
Traces: directconnect__iam.describe-connections-arn-scoped-grant-unscoped-call-denied.

## Evidence
Expected (AWS): HTTP 200 with the connection whose connectionId was requested.
Actual (emulator): `AssertionError: id-scoped call under a * grant answered 'DirectConnectClientException': 'Connection ID dxcon-1314ca79 does not exist'`. The id `dxcon-1314ca79` is this run's generated value; the defect is that a connection id belonging to the account is reported as nonexistent.

## Steps to Reproduce
1. Create a Direct Connect connection (or let the check create one) and note its connectionId.
2. Under a policy whose Resource is `*`, call DescribeConnections with that connectionId.
3. Observe `DirectConnectClientException: Connection ID <id> does not exist` instead of the connection's description.
