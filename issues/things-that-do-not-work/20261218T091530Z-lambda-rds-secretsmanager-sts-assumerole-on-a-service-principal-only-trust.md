Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__rds__secretsmanager.lambda-role-trust-policy-wrong-principal-denied
Issue-Key: lambda__rds__secretsmanager.lambda-role-trust-policy-wrong-principal-denied|run#21|AssertionError|assert assume_message == (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: dacf09ad68c6b98f9b3d8c8379a05e895e1d5f96

# sts AssumeRole on a service-principal-only trust policy appends the authorization-details console trailer AWS does not send

> _Note: this issue was identified against the code base at commit `dacf09ad68c6b98f9b3d8c8379a05e895e1d5f96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
ONE net-new root cause, grounded in one failing behavioral check of simparity-behavioral-aws-v1 reported under the `### lambda__rds__secretsmanager` heading. The check is blocked by no unimplemented scaffold stub and the replay reports it owned by no open issue.

Cause 1 of 1: the AccessDenied refusal for sts:AssumeRole on a role whose trust policy admits only a service principal carries a second, console-pointer sentence AWS does not send for this denial class.

AWS: STS speaks awsQuery (com.amazonaws.sts#AWSSecurityTokenServiceV20110615, 2011-06-15). Smithy models NO authorization error on AssumeRole — its modelled errors are ExpiredTokenException(400), InvalidContextAssertionException(400), MalformedPolicyDocument(400), PackedPolicyTooLarge(400) and RegionDisabledException(403) — so AccessDenied/HTTP 403 is the authorization layer's service-common error and its text is recorded behavior only. When the named role's trust policy names a service principal (here `ec2.amazonaws.com`) and the caller is an IAM user, the recorded refusal is HTTP 403, Error.Code `AccessDenied`, and Error.Message is exactly ONE sentence and nothing after it. Fixed text: `User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>`. Variable parts, taken from the signed request and emulator state: <caller-arn> is the ARN the signing credentials resolve to (what GetCallerIdentity returns for them) and <role-arn> is the ARN of the role named in RoleArn. There is no trailing deny-reason clause and no console pointer in this class.

Emulator: status and code are right and the refusal sentence is byte-for-byte correct, then a second sentence is appended that AWS did not send: `. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>`, with the same per-run authorization id inside the link and after `authorization id:`. The id and the region in it are per-run values and are NOT the defect; the defect is the presence of the whole sentence, emitted by the shared denial-message builder for every STS denial regardless of class.

Why: a client relying on AWS's behavior matches, logs or asserts on the denial text for the most common AssumeRole failure there is — a trust policy that does not admit the caller. It is handed text AWS never sent, so message-equality assertions and troubleshooting tooling built against real AWS break even though the status and code match, and an operator is pointed at a console link and an authorization id that identify nothing.

Fix: the sts AssumeRole denial path — the shared AccessDenied body serializer the sts handlers call. The trailer must be emitted per denial class rather than unconditionally; the trust-policy evaluation, the HTTP status and the error code are already correct here, so this is the serializer, not the evaluator.

Related open issues that do NOT cover this check (neither carries its replay key): 20261218T080313Z-lambda-sns-sqs-sts-assumerole-trust-policy-denial-appends-the-authorization.md records the same builder defect for a check under a different service heading, and 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md carries the opposite direction for a denial class where AWS DOES send a trailer — so the fix must gate the trailer on the denial class, not switch it off globally.

Traces: lambda__rds__secretsmanager.lambda-role-trust-policy-wrong-principal-denied.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3553/4305 passed (82.5%), 546 mismatched, 206 errored, 0 skipped, bootstrap_signal false.

[mismatch] lambda__rds__secretsmanager.lambda-role-trust-policy-wrong-principal-denied
  check_lambda__rds__secretsmanager_lambda_role_trust_policy_wrong_principal_denied.py:87
    assert assume_message == (f"User: {caller_arn} is not authorized to perform: sts:AssumeRole on resource: {ec2_role_arn}"), assume_message

  Everything before it passes, so those behaviours are not at issue: lambda CreateFunction with the ec2-trusting role is refused with InvalidParameterValueException and exactly 'The role defined for the function cannot be assumed by Lambda.'; GetFunction then answers ResourceNotFoundException 'Function not found: <function-arn>'; and sts AssumeRole's Error.Code is 'AccessDenied'.

  EXPECTED (AWS, recorded behavior only — no message text is modelled):
    'User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>'
  ACTUAL (emulator): that same sentence PLUS
    '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>'

  The run's literal values that filled the template — caller arn 'arn:aws:iam::000000000000:user/emulator', role arn 'arn:aws:iam::000000000000:role/sim2real-lambda-trust-wrongsvc-084cef9020f1', region 'us-west-2' and authorization id '96ycmkgd6wgt77dgab9dgflbj' — are per-run state and are not part of the requirement. The requirement is that the message is the refusal sentence and stops there.

Model grounding — smithy_query query="operation" operation="AssumeRole" on services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json: AssumeRole requires RoleArn (arnType, @length 20-2048) and RoleSessionName (@length 2-64, @pattern ^[\w+=,.@-]*$); modelled errors are ExpiredTokenException(400), InvalidContextAssertionException(400), MalformedPolicyDocumentException(400), PackedPolicyTooLargeException(400), RegionDisabledException(403). No AccessDenied error and no message text appear in the model, so the quoted sentence is recorded behavior only.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or run the single check lambda__rds__secretsmanager.lambda-role-trust-policy-wrong-principal-denied).
2. sts GetCallerIdentity with the harness credentials and keep the returned Arn as <caller-arn>.
3. iam CreateRole(RoleName=<r>, AssumeRolePolicyDocument={"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}). Keep Role.Arn as <role-arn>.
4. lambda CreateFunction(Role=<role-arn>, Runtime="python3.12", Handler="index.handler", ZipFile=<trivial handler>) and confirm it is refused with InvalidParameterValueException / 'The role defined for the function cannot be assumed by Lambda.' and that GetFunction on that name answers ResourceNotFoundException 'Function not found: <function-arn>' (both already correct).
5. sts AssumeRole(RoleArn=<role-arn>, RoleSessionName="probe") with the caller's own credentials.
6. Expect HTTP 403, Error.Code 'AccessDenied', and Error.Message exactly 'User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>' with NOTHING after it. Observed: the '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>' sentence is appended.
7. Confirm the sibling class listed in 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md still KEEPS its trailer, so the trailer is decided per denial class.
8. Re-replay lambda__rds__secretsmanager.lambda-role-trust-policy-wrong-principal-denied and confirm it passes, including its positive control (a role trusting lambda.amazonaws.com creates a function that invokes).
