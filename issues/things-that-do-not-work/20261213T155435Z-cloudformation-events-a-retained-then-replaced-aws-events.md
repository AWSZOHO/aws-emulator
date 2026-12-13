Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__events.cfn-events-connection-and-api-destination-update-in-place-and-replacement
Issue-Key: cloudformation__events.cfn-events-connection-and-api-destination-update-in-place-and-replacement|_error#52|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cedfb467e95e403003e699f4fccf5ae54ea1453d

# cloudformation__events: a retained-then-replaced AWS::Events::Connection is never reaped after DeleteStack — DescribeConnection keeps answering 200 with ConnectionState=DELETING instead of ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `cedfb467e95e403003e699f4fccf5ae54ea1453d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnection

## Description
Cause 1 of 1: the EventBridge connection record is never removed when its deletion is driven to completion — it is only flipped to ConnectionState=DELETING and left in state, so DescribeConnection keeps serving it forever, including after the CloudFormation stack that owned it has reached DELETE_COMPLETE.

AWS: Smithy (service-com-amazonaws-eventbridge-awsevents) models DeleteConnection with input Name @required (ConnectionName @length 1..64, pattern ^[.\-_A-Za-z0-9]+$), output ConnectionArn/ConnectionState/CreationTime/LastModifiedTime/LastAuthorizedTime, errors ConcurrentModificationException, ResourceNotFoundException (errorKind client, httpError 400) and InternalException; DescribeConnection has the same input and errors InternalException + ResourceNotFoundException (errorKind client, httpError 400). DeleteConnection starts an asynchronous delete that CONVERGES: the connection passes briefly through ConnectionState=DELETING and is then absent, and from that point DescribeConnection refuses the name with HTTP 400 ResourceNotFoundException. The same holds when the delete is driven by CloudFormation: once DeleteStack settles at DELETE_COMPLETE, every resource the stack still owned is gone in its own service, so DescribeConnection on the stack-owned connection is refused with HTTP 400 ResourceNotFoundException and the message `Failed to describe the connection(s). Connection '<Name>' does not exist.` — fixed text `Failed to describe the connection(s). Connection '` + `' does not exist.`, with the single variable part being the Name taken from the request (recorded behavior for the message text; the status and error code are the modeled ResourceNotFoundException). The sibling AWS::Events::ApiDestination that the same stack owned IS removed correctly in this very check and its refusal matches AWS (`Failed to describe the api-destination(s). An api-destination '<Name>' does not exist.`), so the divergence is specific to the connection record. Resources carried away by UpdateReplacePolicy: Retain are a separate matter — those must survive the stack delete, and in this check they correctly do.

Emulator: after DeleteStack reaches DELETE_COMPLETE, DescribeConnection on the stack's current (post-replacement) connection answers HTTP 200 with the complete connection body and `ConnectionState: 'DELETING'` — ConnectionArn, Name, Description, AuthorizationType and AuthParameters are all still served, with LastModifiedTime stamped at the delete. The state never advances past DELETING and the record is never reaped, so the modeled ResourceNotFoundException never arrives. The check fails at `events.describe_connection(Name=<conn2>)` in step 5 with `AssertionError: expected the call to be refused, but it succeeded: {... 'ConnectionState': 'DELETING', 'AuthorizationType': 'API_KEY', ...}` (HTTPStatusCode 200). Note this check reaches that point only AFTER the connection was successfully created, updated in place and replaced by a Name change, so creation and replacement work here and only the delete fails to converge.

Why: a client that deletes an EventBridge connection — directly or by deleting the stack that owns it — can never observe the deletion. A poll on DescribeConnection never terminates, because DELETING is not a terminal state; delete-then-recreate under the same Name sees a live record; and leak-detection tooling that reads a 200 as "still present" reports leaked connections after CloudFormation has already declared the stack DELETE_COMPLETE. Because the record stays readable it also keeps serving AuthorizationType/AuthParameters, so a deleted connection is indistinguishable from a live one.

Fix: the events service's DeleteConnection handler and its connection state — the connection must be removed from state when the delete converges, and DescribeConnection must thereafter refuse the Name with ResourceNotFoundException and AWS's message text — plus the CloudFormation provider for AWS::Events::Connection, so the stack's DELETE waits for that convergence instead of settling DELETE_COMPLETE on a record still in DELETING. The ApiDestination path in the same provider already converges and is the reference. Open issue 20261206T195342Z-cloudformation-events-deleting-an-aws-events-connection-never.md describes the same root cause from the plain create/delete lifecycle but does NOT carry this check's replay key, so this check (the update-in-place + Name-replacement path, where the deleted connection is the replacement connection rather than the originally created one) is not covered by it and is filed here; a fixer should re-replay this check too. Open issues 20261117T115655Z-cloudformation-events-a-stack-reaches-create-complete-without.md (CREATE path) and 20261202T175047Z-cloudformation-events-2-causes-a-stack-declaring-aws.md (Archive create / GetAtt) cover different paths.

Traces: cloudformation__events.cfn-events-connection-and-api-destination-update-in-place-and-replacement (step 5, DescribeConnection after DeleteStack).

## Evidence
Expected (AWS): after DeleteStack settles DELETE_COMPLETE, `events describe-connection --name <conn>` -> HTTP 400 ResourceNotFoundException, Message `Failed to describe the connection(s). Connection '<Name from the request>' does not exist.`

Actual (emulator), check cloudformation__events.cfn-events-connection-and-api-destination-update-in-place-and-replacement, line 176 of the check:
```
got = _error(lambda: events.describe_connection(Name=conn2))
AssertionError: expected the call to be refused, but it succeeded:
{'ConnectionArn': 'arn:aws:events:<region>:<account>:connection/<name>/<id>',
 'Name': '<name>', 'Description': 'second connection',
 'ConnectionState': 'DELETING', 'AuthorizationType': 'API_KEY',
 'AuthParameters': {'ApiKeyAuthParameters': {'ApiKeyName': 'sim2real-key-name'}},
 'CreationTime': ..., 'LastModifiedTime': ..., 'LastAuthorizedTime': ...,
 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
```
The immediately preceding assertion in the same step — `events.describe_api_destination(Name=<dest>)` expecting ResourceNotFoundException `Failed to describe the api-destination(s). An api-destination '<name>' does not exist.` — PASSED, so the sibling ApiDestination the same stack owned was reaped correctly and only the connection lingers. ConnectionState is DELETING and never becomes absent. The ARNs, generated names, ids and timestamps shown are per-run values and are not part of the requirement.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::Events::Connection (Name, Description, AuthorizationType BASIC with BasicAuthParameters whose Password is a NoEcho parameter, UpdateReplacePolicy: Retain) and an AWS::Events::ApiDestination whose ConnectionArn is Fn::GetAtt [Connection, Arn] (also UpdateReplacePolicy: Retain). Wait for CREATE_COMPLETE.
2. UpdateStack changing only mutable properties (Description, AuthorizationType -> API_KEY with ApiKeyAuthParameters, HttpMethod, InvocationRateLimitPerSecond); confirm both resources update in place and DescribeConnection reports a terminal ConnectionState (AUTHORIZED).
3. UpdateStack changing only the ApiDestination's Name (replacement, old one retained), then UpdateStack changing only the Connection's Name (replacement, old connection retained).
4. DeleteStack and wait for DELETE_COMPLETE.
5. Call `events describe-connection --name <replacement-connection-name>`: the emulator answers HTTP 200 with ConnectionState=DELETING instead of HTTP 400 ResourceNotFoundException `Failed to describe the connection(s). Connection '<name>' does not exist.` The sibling `events describe-api-destination --name <replacement-destination-name>` is refused correctly.
6. Keep polling DescribeConnection: the state never leaves DELETING and the record is never reaped.
7. Re-replay cloudformation__events.cfn-events-connection-and-api-destination-update-in-place-and-replacement to confirm the fix.
