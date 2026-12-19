Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-export-reasoning-policy-arn-length-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-export-reasoning-policy-arn-length-bound bedrock-export-reasoning-policy-arn-version-pattern bedrock-trusted-access-account-application-unknown-program bedrock-trusted-access-account-enrollment-validation model-invocation-job-stop-identifier-refusals bedrock-get-model-invocation-job-identifier-pattern-edge
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ExportAutomatedReasoningPolicyVersion|4xx->4xx|$.message
Issue-Key: bedrock|StartTrustedAccessProgramAccountApplication|4xx->4xx|$.message
Issue-Key: bedrock|PutTrustedAccessProgramAccountEnrollment|4xx->4xx|$.message
Issue-Key: bedrock|StopModelInvocationJob|4xx->4xx|$.message
Issue-Key: bedrock|GetModelInvocationJob|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6

# bedrock identifier refusal text diverges for export, trusted-access and model-invocation-job reads

> _Note: this issue was identified against the code base at commit `dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportAutomatedReasoningPolicyVersion

## Description
The remaining five operations whose identifier-refusal sentence diverges. Four replace AWS's fixed operation sentence with the generic constraint template; the fifth does the opposite, replacing AWS's constraint template with an emulator-authored sentence. In every case the whole sentence is fixed text — no part of it is taken from the request — so the emulator's body cannot be matched by a client. 5 net-new causes.

Cause 1 of 5: ExportAutomatedReasoningPolicyVersion / policyArn
AWS: 400 ValidationException with message exactly "The provided ARN is invalid for the service region" (recorded response; note: no trailing period).
Emulator: "1 validation error detected: Value '<the over-long/foreign-region ARN>' at 'policyArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?".
Why: AWS distinguishes a region-mismatched ARN from a member constraint failure; a client branching on that sentence never sees it.
Fix: ExportAutomatedReasoningPolicyVersion's ARN admission check, ahead of the generic constraint pass.
Traces: bedrock-export-reasoning-policy-arn-length-bound#task#2 (cluster of 8 steps, also bedrock-export-reasoning-policy-arn-version-pattern).

Cause 2 of 5: StartTrustedAccessProgramAccountApplication / programIdentifier
AWS: 400 ValidationException "Invalid trusted access program identifier." (recorded).
Emulator: "1 validation error detected: Value at 'programIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ([a-z0-9]+-[a-z0-9-]+|arn:aws(-[^:]+)?:bedrock::aws:trusted-access-program/[a-z0-9]+-[a-z0-9-]+)".
Why: as above.
Fix: StartTrustedAccessProgramAccountApplication's program-identifier resolution.
Traces: bedrock-trusted-access-account-application-unknown-program#task#3.

Cause 3 of 5: PutTrustedAccessProgramAccountEnrollment / programIdentifier
AWS: 400 ValidationException "Invalid trusted access program identifier.".
Emulator: the same generic pattern template as cause 2.
Why / Fix: as cause 2, in PutTrustedAccessProgramAccountEnrollment.
Traces: bedrock-trusted-access-account-enrollment-validation#task#1.

Cause 4 of 5: StopModelInvocationJob / jobIdentifier
AWS: 400 ValidationException "The provided ARN is invalid.".
Emulator: "2 validation errors detected: Value '<the over-long identifier>' at 'jobIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1011; Value '<same>' at 'jobIdentifier' ..." — the generic template, twice, with the value echoed.
Why / Fix: as cause 1, in StopModelInvocationJob's identifier parsing.
Traces: model-invocation-job-stop-identifier-refusals#task#1.

Cause 5 of 5: GetModelInvocationJob / jobIdentifier — the reverse substitution
AWS: 400 ValidationException "1 validation error detected: Value at 'jobIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:model-invocation-job/)?[a-z0-9]{12})" (recorded) — here AWS DOES use the constraint template.
Emulator: the emulator-authored sentence "Invalid model invocation job ARN format".
Why: the same client sees a hand-written sentence where AWS reports a member constraint, so neither the member path nor the pattern is available to it.
Fix: GetModelInvocationJob's identifier validation — report the modeled constraint failure instead of a bespoke string.
Traces: bedrock-get-model-invocation-job-identifier-pattern-edge#task#1 (cluster of 2 steps).

## Evidence
Replay of simparity-wire-aws-v1, 5 mismatch clusters, all 400 -> 400 on $.message. bedrock-export-reasoning-policy-arn-length-bound#task#2 — expected 'The provided ARN is invalid for the service region', got the "1 validation error detected: Value '<arn>' at 'policyArn' ... regular expression pattern: ..." template (8 affected steps). bedrock-trusted-access-account-application-unknown-program#task#3 and bedrock-trusted-access-account-enrollment-validation#task#1 — expected 'Invalid trusted access program identifier.', got the 'programIdentifier' pattern template. model-invocation-job-stop-identifier-refusals#task#1 — expected 'The provided ARN is invalid.', got "2 validation errors detected: Value 'rrrr…' at 'jobIdentifier' ...". bedrock-get-model-invocation-job-identifier-pattern-edge#task#1 — expected the 'jobIdentifier' pattern template, got 'Invalid model invocation job ARN format'.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay bedrock-export-reasoning-policy-arn-length-bound (task#2), bedrock-trusted-access-account-application-unknown-program (task#3), bedrock-trusted-access-account-enrollment-validation (task#1), model-invocation-job-stop-identifier-refusals (task#1) and bedrock-get-model-invocation-job-identifier-pattern-edge (task#1). 3. Diff $.message against the recorded 400 bodies.
