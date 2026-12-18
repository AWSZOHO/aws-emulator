Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__sts.iam-propagation-is-a-retry-contract-not-a-sleep
Issue-Key: iam__lambda__sts.iam-propagation-is-a-retry-contract-not-a-sleep|run#40|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: dacf09ad68c6b98f9b3d8c8379a05e895e1d5f96

# sts AssumeRole on a role that does not exist appends the authorization-details console trailer AWS does not send for this denial

> _Note: this issue was identified against the code base at commit `dacf09ad68c6b98f9b3d8c8379a05e895e1d5f96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
ONE net-new root cause, grounded in one failing behavioral check of simparity-behavioral-aws-v1 reported under the `### iam__lambda__sts` heading. The check is blocked by no unimplemented scaffold stub and the replay reports it owned by no open issue.

Cause 1 of 1: the AccessDenied refusal for sts:AssumeRole on a NON-EXISTENT role ARN carries a second, console-pointer sentence AWS does not send for this denial class.

AWS: STS speaks awsQuery (com.amazonaws.sts#AWSSecurityTokenServiceV20110615, 2011-06-15). Smithy models NO authorization error on AssumeRole — its modelled errors are ExpiredTokenException(400), InvalidContextAssertionException(400), MalformedPolicyDocument(400), PackedPolicyTooLarge(400) and RegionDisabledException(403) — so AccessDenied/HTTP 403 comes from the authorization layer and its text is recorded behavior only. When the RoleArn names a role that was never created, STS must not disclose that it does not exist: it answers the same refusal as "you may not assume it" — HTTP 403, Error.Code `AccessDenied`, and Error.Message is exactly ONE sentence with nothing after it. Fixed text: `User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>`. Variable parts, taken from the signed request and emulator state: <caller-arn> is the ARN the signing credentials resolve to (what GetCallerIdentity returns for them) and <role-arn> is the ARN passed as RoleArn. No deny-reason clause and no console pointer appear in this class.

Emulator: HTTP status and Error.Code are right (the check's `code == "AccessDenied"` assertion passes, so STS correctly refuses to leak the role's non-existence), and the first sentence is byte-for-byte correct — then a second sentence is appended that AWS did not send: `. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>`, carrying the same per-run authorization id inside the link and after `authorization id:`. The id and the region inside it are per-run values and are NOT the defect; the defect is the presence of the whole sentence, emitted by the shared denial-message builder for every STS denial regardless of class.

Why: a client relying on AWS's behavior matches, logs or asserts on the denial text when a role ARN is wrong or not yet created — the most common AssumeRole failure in deployment scripts and IAM-propagation retry loops. It is handed text AWS never sent, so message-equality assertions and policy-troubleshooting tooling written against real AWS break even though status and code match, and an operator is pointed at a console link and an authorization id that identify nothing.

Fix: the sts AssumeRole denial path — the shared AccessDenied body serializer the sts handlers call. The trailer must be emitted per denial class rather than unconditionally; the allow/deny decision, the HTTP status and the error code are already correct, so this is the serializer, not the authorization evaluator.

Related open issues that do NOT cover this check (neither carries its replay key): 20261218T080313Z-lambda-sns-sqs-sts-assumerole-trust-policy-denial-appends-the-authorization.md is the same builder defect observed for the TRUST-POLICY denial class under the lambda__sns__sqs heading, and 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md carries the opposite direction for a denial class where AWS DOES send a trailer — so closing this must keep that class's trailer present, i.e. the trailer has to be decided per denial class, not with a blanket on/off.

Traces: iam__lambda__sts.iam-propagation-is-a-retry-contract-not-a-sleep.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3553/4305 passed (82.5%), 546 mismatched, 206 errored, 0 skipped, bootstrap_signal false.

[mismatch] iam__lambda__sts.iam-propagation-is-a-retry-contract-not-a-sleep
  check_iam__lambda__sts_iam_propagation_is_a_retry_contract_not_a_sleep.py:249
    assert message == expected, f"expected message {expected!r}, got {message!r}"
  The preceding assertion that the code is 'AccessDenied' (and explicitly not NoSuchEntity or a 404) PASSED, so only the message diverges.

  EXPECTED (AWS, recorded behavior only — no message text is modelled):
    'User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>'
  ACTUAL (emulator): that same sentence PLUS
    '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>'

  The run's literal values that filled the template — caller arn 'arn:aws:iam::000000000000:user/emulator', role arn 'arn:aws:iam::000000000000:role/sim2real-behav-iamprop-absent-c1e267ad4740', region 'us-west-2' and authorization id 'bimv9h2p3ao2tbgww8sc6horz' — are per-run state and are not part of the requirement. The requirement is that the message is the refusal sentence and stops there.

All earlier legs of this check pass: the role-propagation window produces only the documented codes (AccessDenied from sts:AssumeRole, InvalidParameterValueException "The role defined for the function cannot be assumed by Lambda." from lambda:CreateFunction), converges, and leaves exactly one function behind — so the finding is isolated to the refusal text of AssumeRole against an absent role.

Model grounding — smithy_query query="operation" operation="AssumeRole" on services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json: AssumeRole requires RoleArn (arnType, @length 20-2048) and RoleSessionName (@length 2-64, @pattern ^[\w+=,.@-]*$); modelled errors are ExpiredTokenException(400), InvalidContextAssertionException(400), MalformedPolicyDocumentException(400), PackedPolicyTooLargeException(400), RegionDisabledException(403). No AccessDenied error and no message text appear in the model, so the quoted sentence is recorded behavior only.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or run the single check iam__lambda__sts.iam-propagation-is-a-retry-contract-not-a-sleep).
2. sts GetCallerIdentity with the harness credentials and keep the returned Arn as <caller-arn>.
3. Build an ARN for a role that was never created: <role-arn> = arn:aws:iam::<account>:role/<name-never-used>.
4. sts AssumeRole(RoleArn=<role-arn>, RoleSessionName="probe") with the caller's own credentials.
5. Expect HTTP 403, Error.Code 'AccessDenied' (never NoSuchEntity and never 404), and Error.Message exactly 'User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>' with NOTHING after it. Observed: the '. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>' sentence is appended.
6. Confirm the sibling classes: the trust-policy denial of 20261218T080313Z-lambda-sns-sqs-sts-assumerole-trust-policy-denial-appends-the-authorization.md must also lose the trailer, while the refusals listed in 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md must KEEP it — so gate the trailer on the denial class.
7. Re-replay iam__lambda__sts.iam-propagation-is-a-retry-contract-not-a-sleep and confirm it passes end to end, including its propagation-window and no-partial-create legs.
