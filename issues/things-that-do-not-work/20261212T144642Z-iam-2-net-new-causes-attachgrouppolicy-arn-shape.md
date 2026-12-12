Issue-Source: trace-sweep-divergence
Issue-Trace: iam-attach-group-policy-non-policy-arn-rejected
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-attach-group-policy-non-policy-arn-rejected iam-identity-providers-saml-and-oidc-batch6
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|AttachGroupPolicy|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|GetSAMLProvider|2xx->2xx|$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 99efed99ea79e0a8b0211b656929577ed8c5a770

# iam: 2 net-new causes — AttachGroupPolicy ARN-shape rejection is coded InvalidInput, and GetSAMLProvider mints an off-shape SAMLProviderUUID

> _Note: this issue was identified against the code base at commit `99efed99ea79e0a8b0211b656929577ed8c5a770`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachGroupPolicy

## Description
2 causes, both on the IAM query-protocol response surface: a refusal carried under the wrong error code, and a minted identifier whose shape is not AWS's. Neither replay key is carried by any open issue (the replay report returns owned_by: [] for both clusters).

Cause 1 of 2 — AttachGroupPolicy refuses a non-policy ARN with Error.Code InvalidInput where AWS answers ValidationError.
AWS: Smithy AttachGroupPolicy input PolicyArn -> arnType, required, @length min 20 max 2048; modelled errors are InvalidInputException (client, httpError 400, awsQueryError code `InvalidInput`), NoSuchEntityException (404/`NoSuchEntity`), PolicyNotAttachableException (400/`PolicyNotAttachable`), LimitExceededException (409), ServiceFailureException (500). Recorded behavior: a PolicyArn that parses as an ARN but is not an IAM policy ARN is refused with HTTP 400 and Error.Code `ValidationError` — the query-protocol service-common validation fault, which is NOT one of the operation's modelled error shapes. The status (400) and the Error.Message both match in the recording; only the code class differs. Fixed text of that class of message is AWS's validation wording, and its variable part is the offending ARN taken from the request.
Emulator: answers HTTP 400 with Error.Code `InvalidInput` (the modelled InvalidInputException class) for the same request.
Why: the error code, not just the text, is the contract a client branches on — an SDK maps `ValidationError` and `InvalidInput` to different exception types, so a caller that catches AWS's validation fault (or asserts on it in a negative test) sees an unexpected exception against the emulator, and a caller that retries/handles InvalidInput specially takes the wrong branch.
Fix: the AttachGroupPolicy handler's input validation — the error classification it uses for ARN-shape failures on PolicyArn (ARN-shape failures must raise the service-common validation fault, not InvalidInputException).
Note: the open issue `20261211T194948Z-iam-tag-key-and-arn-shape-rejections-are-skipped.md` describes this same behaviour in prose (its cause 4 of 5) but does NOT carry this cluster's replay key (`iam|AttachGroupPolicy|4xx->4xx|$.ErrorResponse.Error.Code`), so the replay reports it unowned and a fix closed against that issue would never re-run this step.
Traces: iam-attach-group-policy-non-policy-arn-rejected#task#3 (1 step in the cluster).

Cause 2 of 2 — GetSAMLProvider returns a SAMLProviderUUID whose shape is not the shape AWS mints.
AWS: Smithy GetSAMLProvider output member SAMLProviderUUID -> privateKeyIdType, @length min 22 max 64, @pattern ^[A-Z0-9]+$. Recorded behavior only for the concrete shape: the corpus asserts this member by shape rather than by literal value (the recorded value is `<shaped-not-asserted>`), and the emulator's value fails that shape assertion — so AWS's minted uuid for a SAML provider has a different shape (length/structure class) than the token the emulator mints, within the modelled charset.
Emulator: GetSAMLProvider serves a 32-character uppercase A-Z/0-9 token minted per SAML provider (a base32-looking identifier), which the shape check rejects.
Why: a client that persists, indexes or length-validates the provider uuid — or a test that asserts the identifier's shape the way the corpus does — accepts the emulator's value and then fails against AWS, and the identifier cannot be matched against AWS-shaped fixtures. This is an identifier shape, not a per-run value: the concrete token is expected to differ every run, only its shape is a requirement.
Fix: the SAML-provider state's uuid minting (and the GetSAMLProvider serializer that reads it) — mint SAMLProviderUUID in AWS's shape, keeping it inside privateKeyIdType's @length 22-64 / ^[A-Z0-9]+$ constraints.
Traces: iam-identity-providers-saml-and-oidc-batch6#task#3 (1 step in the cluster).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 2637 steps, 58 mismatched, score 97.4%). Both clusters report verdict `mismatch`, stub_path "" and owned_by [].

Cause 1 — fixture iam-attach-group-policy-non-policy-arn-rejected, step task#3, service iam, operation AttachGroupPolicy:
  expected_status 400, actual_status 400
  $.ErrorResponse.Error.Code: value_mismatch (expected 'ValidationError', got 'InvalidInput')
  divergence_key: service=iam|AttachGroupPolicy|status=400->400|keys=$.ErrorResponse.Error.Code
  (Error.Message and HTTP status matched; only the code class diverges.)
  Smithy: AttachGroupPolicy errors = InvalidInputException 400/InvalidInput, NoSuchEntityException 404/NoSuchEntity, PolicyNotAttachableException 400/PolicyNotAttachable, LimitExceededException 409, ServiceFailureException 500 — `ValidationError` is the query-protocol service-common validation fault, not a modelled operation error.

Cause 2 — fixture iam-identity-providers-saml-and-oidc-batch6, step task#3, service iam, operation GetSAMLProvider:
  expected_status 200, actual_status 200
  $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID: value_mismatch (expected '<shaped-not-asserted>', got a 32-character uppercase alphanumeric token)
  divergence_key: service=iam|GetSAMLProvider|status=200->200|keys=$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID
  Smithy: SAMLProviderUUID -> privateKeyIdType, @length 22-64, @pattern ^[A-Z0-9]+$.

## Steps to Reproduce
1. Clone the repo and replay the wire corpus (replay_wire_corpus) against the emulator built from it.
2. Cause 1: fixture iam-attach-group-policy-non-policy-arn-rejected, step task#3 — call AttachGroupPolicy with an existing GroupName and a PolicyArn that parses as an ARN but is not an IAM policy ARN. Observe HTTP 400 with $.ErrorResponse.Error.Code = 'InvalidInput'; AWS answers HTTP 400 with Error.Code 'ValidationError' (same message, same status).
3. Cause 2: fixture iam-identity-providers-saml-and-oidc-batch6, step task#3 — create a SAML provider, then call GetSAMLProvider on it and inspect $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID. Observe the 32-character uppercase A-Z/0-9 token; the corpus's shape assertion for this member rejects it. The value itself is expected to differ per run — compare its shape, not the literal token.
4. Re-replay both fixtures/steps to confirm a fix: iam-attach-group-policy-non-policy-arn-rejected#task#3 and iam-identity-providers-saml-and-oidc-batch6#task#3.
