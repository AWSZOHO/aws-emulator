Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow__kms.create-flow-unknown-kms-key-rejected appflow__kms.create-flow-kms-alias-arn-rejected appflow__kms.customer-key-flow-grants-appflow-use-of-the-key
Issue-Key: appflow__kms.create-flow-unknown-kms-key-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: appflow__kms.create-flow-kms-alias-arn-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: appflow__kms.customer-key-flow-grants-appflow-use-of-the-key|run#17|AssertionError|assert granted, (
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda com.amazonaws.kms#TrentService
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appflow__kms: 2 causes — CreateFlow accepts a kmsArn KMS has no key for (including an alias ARN), and an accepted flow creates no KMS grant for the AppFlow service principal

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFlow

## Description
Two root causes behind the three failing appflow__kms checks.

Cause 1 of 2: CreateFlow never resolves kmsArn against KMS, so an unknown key ARN and an alias ARN are both accepted.
AWS: CreateFlow.kmsArn is a KMSArn (Smithy: len 20..2048, pattern ^arn:aws:kms:.*:[0-9]+:) and CreateFlow models ResourceNotFoundException (HTTP 404) — 'The resource specified in the request ... is not found'. AppFlow resolves the ARN to a key it may use; a key ARN in the caller's account and Region that KMS has no key for, and an ALIAS ARN (arn:<partition>:kms:<region>:<account>:alias/<name>) even when the alias resolves to an enabled customer key, are both refused with code ResourceNotFoundException and the fixed message 'The request was rejected because a specified KMS ARN, or an ARN in a key policy, is either not valid or not found.' — that sentence carries no value from the request. Nothing is created: DescribeFlow of that name then answers ResourceNotFoundException 'There is no flow with the name <flowName>', and no grant appears on the aliased key.
Emulator: both requests are ACCEPTED — HTTP 200 with flowArn and flowStatus 'Active' — and the flow is stored.
Why: a client that mistypes a key, names a deleted key, or passes an alias ARN (the common mistake AppFlow refuses) gets a flow that AWS would never have created, with no encryption key behind it; the later failure surfaces as data loss rather than as the 404 the caller can handle.
Fix: kmsArn resolution in the CreateFlow handler (services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/create_flow.rs), asked against the KMS emulator's key store before the flow is stored, with the not-found sentence in src/state/refusals.rs.
Traces: appflow__kms.create-flow-unknown-kms-key-rejected, appflow__kms.create-flow-kms-alias-arn-rejected.

Cause 2 of 2: a flow created with a customer-managed kmsArn creates no KMS grant on that key.
AWS: accepting a flow that names a customer key makes AppFlow grantable on it — ListGrants on the key then shows grants whose GranteePrincipal is appflow.amazonaws.com and appflow.<region>.amazonaws.com, covering the key's data operations (Encrypt, Decrypt, GenerateDataKey). Recorded behaviour only (the AppFlow model does not describe the grant); the recording shows exactly those two grantees after the create.
Emulator: ListGrants on the flow's key returns [] — no grant to any principal, for a flow the emulator accepted and whose kmsArn DescribeFlow reports correctly.
Why: a client that audits which principals may use its CMK sees none, and anything that depends on the grant (key-policy-independent access by AppFlow, revoking the grant to cut the flow off) has nothing to act on.
Fix: the CreateFlow handler's key-setup step must create the grants on the named key (src/ops/create_flow.rs plus the cross-service call seam in src/state/service_principal_call.rs); deleting the flow should retire them.
Traces: appflow__kms.customer-key-flow-grants-appflow-use-of-the-key.

## Evidence
Cause 1 — appflow__kms.create-flow-unknown-kms-key-rejected: 'AssertionError: expected a refusal, but the call succeeded: {HTTPStatusCode: 200, flowArn: ..., flowStatus: Active}'; expected ('ResourceNotFoundException', 'The request was rejected because a specified KMS ARN, or an ARN in a key policy, is either not valid or not found.') for a kmsArn of the form arn:<partition>:kms:<region>:<account>:key/<unused uuid> (the check first confirms KMS answers NotFoundException "Key '<arn>' does not exist" for it). appflow__kms.create-flow-kms-alias-arn-rejected: same 200 Active for kmsArn arn:<partition>:kms:<region>:<account>:alias/<alias>, where the check first confirms KMS resolves that alias to an Enabled key; expected the same ResourceNotFoundException sentence.

Cause 2 — appflow__kms.customer-key-flow-grants-appflow-use-of-the-key: 'AssertionError: no grant to appflow.amazonaws.com on the flow's key; grantees listed: []'; expected grantees {appflow.amazonaws.com, appflow.<region>.amazonaws.com}.

## Steps to Reproduce
1. Cause 1a: kms:CreateKey, then CreateFlow for an S3-to-S3 flow with kmsArn = arn:aws:kms:<region>:<account>:key/<a uuid KMS has no key for> — the emulator answers 200 Active; AWS answers 404 ResourceNotFoundException with the KMS-ARN sentence and creates no flow.
2. Cause 1b: kms:CreateKey + kms:CreateAlias, then CreateFlow with kmsArn = arn:aws:kms:<region>:<account>:alias/<alias> — same divergence; AWS additionally leaves no grant on the aliased key.
3. Cause 2: CreateFlow with kmsArn = a real customer key ARN, then kms:ListGrants on that key — the emulator lists none.
