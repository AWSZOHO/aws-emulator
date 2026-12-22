Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: directconnect__iam.describe-connections-arn-scoped-grant-unscoped-call-denied
Issue-Key: directconnect__iam.describe-connections-arn-scoped-grant-unscoped-call-denied|_refused#19|AssertionError|raise AssertionError(f"expected a refusal, got {result!r}")
Issue-Finder-Service: com.amazonaws.directconnect#OvertureService
Issue-Trace-Services: com.amazonaws.directconnect#OvertureService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 51071c5486b60f52a18b3e809d6bc841174187d8

# DescribeConnections without connectionId is authorized under a grant scoped to one connection ARN instead of being denied with AccessDeniedException

> _Note: this issue was identified against the code base at commit `51071c5486b60f52a18b3e809d6bc841174187d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnections

## Description
Cause 1 of 1: Direct Connect does not evaluate the resource scope of an identity-based policy for DescribeConnections, so an unscoped call (no connectionId) succeeds under a role whose only grant names a single connection ARN.

AWS: Direct Connect authorizes DescribeConnections against the resource implied by the request. A policy granting `directconnect:DescribeConnections` on `Resource: "*"` authorizes the call both with and without `connectionId`. A policy granting it only on one connection ARN (`arn:<partition>:directconnect:<region>:<account>:dxcon/<connection-id>`) authorizes only the call that names that id; the same role calling DescribeConnections with no `connectionId` is refused, because the request resource is not covered by any statement. The refusal is HTTP 400 with error code `AccessDeniedException` and message `User: <caller-arn> is not authorized to perform: directconnect:DescribeConnections because no identity-based policy allows the directconnect:DescribeConnections action`. In that message the fixed text is `User: `, ` is not authorized to perform: `, ` because no identity-based policy allows the `, ` action`; the variable parts are the caller's ARN (`arn:<partition>:sts::<account>:assumed-role/<role-name>/<session-name>`, taken from the signing credentials) and the action name, both twice-substituted from the request. Smithy: the Direct Connect model declares only DirectConnectClientException (400) and DirectConnectServerException (500) on DescribeConnections, so the authorization refusal itself is recorded behavior only (see https://docs.aws.amazon.com/directconnect/latest/UserGuide/security_iam_id-based-policy-examples.html); the status, code and message above come from the recorded response.

Emulator: the id-scoped calls behave correctly (the `*`-grant role is allowed with and without `connectionId`, and the ARN-scoped role is allowed when it names the id), but the ARN-scoped role's unscoped `DescribeConnections()` returns HTTP 200 with body `{"connections": []}` instead of refusing. No AccessDeniedException is raised at all — the emulator appears to authorize DescribeConnections on action name alone and ignore the statement's Resource element.

Why: a client that relies on AWS's behavior gets the opposite of the truth about its own permissions. Least-privilege policies that scope DescribeConnections to specific connections are silently widened: code that probes its entitlements by making the unscoped call reads success and then assumes it may enumerate every connection in the account, and negative tests that assert the refusal pass vacuously. A 200 with an empty list is also indistinguishable from "authorized, but you have no connections", so callers cannot detect the missing denial.

Fix: the Direct Connect DescribeConnections handler's authorization step (and the shared IAM policy-evaluation path it calls) must match the request's implied resource ARN against each statement's Resource element, not only its Action, and return the AccessDeniedException refusal above when no statement matches. The handler must derive the resource for an unscoped DescribeConnections as the account-wide/no-specific-resource case, which an ARN-scoped statement does not cover.

Traces: directconnect__iam.describe-connections-arn-scoped-grant-unscoped-call-denied (mismatch at the final `_refused(lambda: narrow.describe_connections())` assertion: `expected a refusal, got {'connections': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}`).

## Evidence
Expected (real AWS): calling DescribeConnections with no connectionId, signed with credentials from a role whose only statement is Allow directconnect:DescribeConnections on Resource arn:aws:directconnect:<region>:<account>:dxcon/<id>, fails with HTTP 400, Error.Code = "AccessDeniedException", Error.Message = "User: arn:aws:sts::<account>:assumed-role/<role-name>/sim2real-dx-reader is not authorized to perform: directconnect:DescribeConnections because no identity-based policy allows the directconnect:DescribeConnections action".

Actual (emulator): HTTP 200, content-type application/x-amz-json-1.1, body {"connections": []} — no error is raised. The same role's call WITH connectionId is correctly allowed, and the Resource "*" role is correctly allowed both ways, so only the resource-scoping of the unscoped call diverges.

## Steps to Reproduce
1. Create an IAM role trusting arn:aws:iam::<account>:root and attach an inline policy: Allow directconnect:DescribeConnections on Resource "arn:aws:directconnect:<region>:<account>:dxcon/<some-connection-id>" (the id need not exist).
2. sts:AssumeRole into that role and build a directconnect client from the returned session credentials.
3. Call describe_connections(connectionId=<that id>) — AWS and the emulator both return 200 with connections == [].
4. Call describe_connections() with no arguments from the SAME session.
5. AWS returns AccessDeniedException (HTTP 400) with the message above; the emulator returns HTTP 200 with {"connections": []}.
