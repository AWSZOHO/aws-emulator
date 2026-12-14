Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.assumed-role-arn-omits-the-role-path-and-honours-a-raised-max-session-duration sts.chained-session-carries-the-second-role-identity-and-its-deletion-refuses-the-first-session sts.e2e-role-lifecycle-assume-use-delete-revokes-future-assumption
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts|GetCallerIdentity|InvalidClientTokenId
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 4dee1ba2b496b42a453a5b6ec65eca238b4d9ad5

# REOPENS sts: GetCallerIdentity signed with STS-minted assumed-role session credentials is refused InvalidClientTokenId instead of answering 200 with the session identity

> _Note: this issue was identified against the code base at commit `4dee1ba2b496b42a453a5b6ec65eca238b4d9ad5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCallerIdentity

## Description
REOPENS 20261119T161930Z-sts-4-net-new-causes-a-federated-session.md: its fix left the call refused. That issue's Cause 2 carried exactly these three check ids (sts.assumed-role-arn-omits-the-role-path-and-honours-a-raised-max-session-duration, sts.chained-session-carries-the-second-role-identity-and-its-deletion-refuses-the-first-session, sts.e2e-role-lifecycle-assume-use-delete-revokes-future-assumption) and was marked fixed; all three still end on an uncaught refusal of the SAME call, only the code changed — SignatureDoesNotMatch became InvalidClientTokenId. This is not described as a new defect: the credential STS itself minted is still not accepted for GetCallerIdentity.

ONE root cause, grounded in 3 failing checks listed under the suite heading `### sts` that the replay report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: GetCallerIdentity signed with credentials STS itself minted is refused as an unknown credential.

AWS: GetCallerIdentity takes no input, requires no permissions and declares NO modeled errors (Smithy: com.amazonaws.sts#GetCallerIdentity -> input GetCallerIdentityRequest {} / output UserId:userIdType, Account:accountType, Arn:arnType @length 20..2048, errors []). Any unexpired credential that authenticates may call it, including a session minted by AssumeRole (Smithy: AssumeRole -> Credentials + AssumedRoleUser; its modeled errors are ExpiredTokenException, MalformedPolicyDocumentException, PackedPolicyTooLargeException, InvalidContextAssertionException, RegionDisabledException — none of which is a credential-unknown verdict). AWS answers HTTP 200 with Arn `arn:<partition>:sts::<account>:assumed-role/<roleName>/<sessionName>` (the role name WITHOUT its IAM Path), UserId `<RoleId>:<sessionName>` and the caller's Account. The ARN and UserId templates are the fixed parts; partition, account, role name, RoleId and session name come from the request and from IAM state. This holds for a plain session, a chained session (a session of role A that assumed role B), a session of a role under a nested Path, and — the leg all three checks share — a session whose role has since been DELETED: deleting a role revokes FUTURE AssumeRole (the next AssumeRole is refused `AccessDenied` / `User: <caller ARN> is not authorized to perform: sts:AssumeRole on resource: <role ARN>`), while an ALREADY ISSUED session keeps authenticating until its Expiration and still resolves to the same assumed-role Arn/UserId. `InvalidClientTokenId` with the fixed sentence `The security token included in the request is invalid.` (HTTP 403) is reserved for a credential AWS never issued or that has been tampered with — recorded behavior only; the code is a service-common STS/IAM refusal the model does not declare.

Emulator: the call raises, verbatim and identically in all three checks: `botocore.exceptions.ClientError: An error occurred (InvalidClientTokenId) when calling the GetCallerIdentity operation: The security token included in the request is invalid.` The signing credentials are built ONLY from the emulator's own AssumeRole response (helper `_client_from(ctx, "sts", creds)` -> AccessKeyId/SecretAccessKey/SessionToken), so the emulator is refusing a token it minted. The raise comes from a BARE `get_caller_identity()`; every check's post-assume probe is wrapped in `_first_identity`, which swallows InvalidClientTokenId and polls for 40 s (a permanently-unknown token there would have ended as an AssertionError timeout, not a ClientError), so the common unguarded instance is the final `after = temp_sts.get_caller_identity()` / `second_sts.get_caller_identity()` taken AFTER iam:DeleteRole. Hypothesis (the recorded fact is only the 403/InvalidClientTokenId response): the session record is dropped from, or made unresolvable in, the shared session store when its role is deleted, so credential resolution reports an unknown token instead of resolving the still-valid session principal.

Why: a client that re-reads GetCallerIdentity to confirm which identity it is running as — every assume-use-verify journey, and every SDK credential provider that validates a freshly vended session — is told its credential is invalid. `InvalidClientTokenId` is terminal: SDKs do not retry it and credential providers discard the credential, so a session that AWS keeps usable for the rest of its lifetime becomes unusable the moment an unrelated administrative delete happens, and the real AWS guarantee (role deletion revokes future assumption, not issued sessions) is inverted.

Fix: the sigv4/credential-resolution stage for temporary session credentials in the STS handler and the lifetime of a session record in the shared session store — a session STS minted must resolve, and GetCallerIdentity must serialize HTTP 200 with the assumed-role Arn/UserId template above, for as long as the credential has not expired, regardless of whether the underlying role still exists; InvalidClientTokenId must stay reserved for tokens the emulator never issued. The GetCallerIdentity handler itself must not require any permission or any live role lookup.

Traces: sts.assumed-role-arn-omits-the-role-path-and-honours-a-raised-max-session-duration, sts.chained-session-carries-the-second-role-identity-and-its-deletion-refuses-the-first-session, sts.e2e-role-lifecycle-assume-use-delete-revokes-future-assumption.

## Evidence
Suite simparity-behavioral-aws-v1 replayed against this checkout: 276/316 overall; `sts` 147/161 (14 failed). The three ids below are listed under `### sts` and are marked neither ALREADY FILED nor OWNED; the other 11 sts failures are all OWNED by existing issues.

[error] sts.assumed-role-arn-omits-the-role-path-and-honours-a-raised-max-session-duration
[error] sts.chained-session-carries-the-second-role-identity-and-its-deletion-refuses-the-first-session
[error] sts.e2e-role-lifecycle-assume-use-delete-revokes-future-assumption
  All three end with the identical uncaught error, verbatim:
  `File "client.py", line 1094, in _make_api_call / raise error_class(parsed_response, operation_name)`
  `botocore.exceptions.ClientError: An error occurred (InvalidClientTokenId) when calling the GetCallerIdentity operation: The security token included in the request is invalid.`

Expected (AWS) vs actual (emulator) on the shared final leg:
  expected: HTTP 200, Arn `arn:<partition>:sts::<account>:assumed-role/<roleName>/<sessionName>`, UserId `<RoleId>:<sessionName>`, Account `<account>` — the assertion is `assert (after["Arn"], after["UserId"], after["Account"]) == (expected_arn, expected_user_id, account), f"the issued session resolves to {after!r} after the role was deleted"`.
  actual: HTTP 403, code `InvalidClientTokenId`, message `The security token included in the request is invalid.`

Preceding legs that DID pass in these checks show the session was accepted earlier and the deletion semantics are otherwise right: AssumeRole returned usable Credentials with the expected AssumedRoleUser Arn/AssumedRoleId, the session signed S3 CreateBucket/PutObject that the base principal read back byte-exact, GetRole on the deleted role answered `NoSuchEntity` / `The role with name <name> cannot be found.`, and the post-deletion AssumeRole was refused `AccessDenied` / `User: <caller ARN> is not authorized to perform: sts:AssumeRole on resource: <role ARN>`. Only the identity read with the already-issued session is refused.

This is a REOPEN of fixed issue 20261119T161930Z-sts-4-net-new-causes-a-federated-session.md, whose Issue-Trace-Ids line lists all three of these check ids and whose Cause 2 required exactly this call to answer 200.

## Steps to Reproduce
Build and boot the emulator from this checkout; point sts, iam and s3 clients at it and sign as a principal permitted to call IAM.

1. iam:CreateRole R trusted by `arn:<partition>:iam::<account>:root` for sts:AssumeRole; attach an inline policy allowing s3:CreateBucket and s3:PutObject on one bucket. Note R's Arn and RoleId.
2. sts:AssumeRole(RoleArn=<R>, RoleSessionName=<session>, DurationSeconds=900). Build an STS client from ONLY the returned AccessKeyId/SecretAccessKey/SessionToken and call GetCallerIdentity: it must answer HTTP 200 with Arn `arn:<partition>:sts::<account>:assumed-role/R/<session>` (role name without its Path), UserId `<RoleId>:<session>` and the caller's Account.
3. iam:DeleteRolePolicy then iam:DeleteRole R. Confirm iam:GetRole answers `NoSuchEntity` / `The role with name R cannot be found.` and that a NEW sts:AssumeRole on R's ARN is refused `AccessDenied` / `User: <caller ARN> is not authorized to perform: sts:AssumeRole on resource: <R ARN>` (both already correct).
4. Re-issue GetCallerIdentity with the session credentials from step 2, which have not expired. AWS answers HTTP 200 with the same Arn/UserId/Account as step 2; the emulator answers HTTP 403 `InvalidClientTokenId` / `The security token included in the request is invalid.`
5. Repeat steps 1-4 with (a) R under a nested Path and MaxSessionDuration=7200 assumed for the full duration, and (b) a CHAINED session (a session of role A assuming role B, then deleting B) — the refusal reproduces in both shapes.
6. Re-replay the three ids in trace_ids and confirm each completes with GetCallerIdentity answering 200 and the assumed-role Arn/UserId above.
