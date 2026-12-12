Issue-Source: trace-sweep-divergence
Issue-Trace: publish-state-machine-version-arn-length-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: publish-state-machine-version-arn-length-edge stop-execution-execution-arn-length-edge tag-resource-arn-length-bounds states-describe-state-machine-alias-arn-length-bounds states-update-state-machine-alias-arn-refusals
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|PublishStateMachineVersion|4xx->4xx|$.message
Issue-Key: states|StopExecution|4xx->4xx|$.message
Issue-Key: states|TagResource|4xx->4xx|$.message
Issue-Key: states|DescribeStateMachineAlias|4xx->4xx|$.message
Issue-Key: states|UpdateStateMachineAlias|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 4193ba347a4ab902e1c71afa307e4b7875069e1c

# states: invalid-ARN refusals carry the wrong message text across the ARN validator

> _Note: this issue was identified against the code base at commit `4193ba347a4ab902e1c71afa307e4b7875069e1c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishStateMachineVersion

## Description
The shared fault is the ARN validator the Step Functions handlers call: it returns 400 InvalidArn with the right error code but composes its own sentence for each malformed-ARN class, so every operation that validates an ARN reports a message AWS never emits. 5 causes, all of them a message-text divergence on an otherwise correct 400 InvalidArn.

Cause 1 of 5 — PublishStateMachineVersion, an ARN whose region field is EMPTY.
AWS: Smithy: PublishStateMachineVersion.stateMachineArn -> Arn @length 1..256, modelled error InvalidArn (com.amazonaws.sfn#InvalidArn, client, HTTP 400, "The provided Amazon Resource Name (ARN) is not valid"). The recorded response is 400 with message "Invalid Arn: 'Region can not be empty: <arn>'". Fixed text: the wrapper `Invalid Arn: '` ... `'` and the clause `Region can not be empty: `; the only variable part is the caller's ARN string, echoed verbatim from stateMachineArn.
Emulator: 400, but message "Invalid Arn: 'Expected the ARN <arn> to be within region (us-west-2).'" — it treats an empty region as a region MISMATCH against the configured region instead of as an empty-region parse failure.
Why: a client that matches on the refusal sentence (assertions, log-based triage, error classifiers that distinguish "malformed ARN" from "wrong region") sees a region-mismatch diagnosis for a structurally invalid ARN, and the emulator's sentence also leaks the deployment's region into a message AWS keeps caller-only.
Fix: the shared ARN parser/validator used by the Step Functions handlers — the empty-region branch must precede the region-match branch and emit the empty-region clause.
Traces: publish-state-machine-version-arn-length-edge#task#1.

Cause 2 of 5 — StopExecution, same empty-region ARN class.
AWS: Smithy: StopExecution.executionArn -> Arn @length 1..256, modelled error InvalidArn (400). Recorded: 400, message "Invalid Arn: 'Region can not be empty: <executionArn>'" — same fixed text as cause 1, variable part the request's executionArn.
Emulator: 400 with "Invalid Arn: 'Expected the ARN <executionArn> to be within region (us-west-2).'".
Why: as cause 1; an execution-stop failure is misdiagnosed as a cross-region call.
Fix: same validator; StopExecution's executionArn validation path.
Traces: stop-execution-execution-arn-length-edge#task#1.

Cause 3 of 5 — TagResource, same empty-region ARN class (region AND account both empty).
AWS: Smithy: TagResource.resourceArn -> Arn @length 1..256, modelled error InvalidArn (400). Recorded: 400, message "Invalid Arn: 'Region can not be empty: <resourceArn>'".
Emulator: 400 with "Invalid Arn: 'Expected the ARN <resourceArn> to be within region (us-west-2).'".
Why: as cause 1, on the tagging path.
Fix: same validator; TagResource's resourceArn validation path.
Traces: tag-resource-arn-length-bounds#task#4.

Cause 4 of 5 — DescribeStateMachineAlias, an ARN with too FEW colon-delimited fields.
AWS: Smithy: DescribeStateMachineAlias.stateMachineAliasArn -> Arn @length 1..256, modelled error InvalidArn (400). Recorded: 400, message "Invalid Arn: 'Invalid ARN format: <arn>'". Fixed text: the wrapper plus the clause `Invalid ARN format: `; variable part the caller's ARN.
Emulator: 400 with "Invalid Arn: 'Invalid ARN: expected 6 colon-delimited fields in <arn>'" — an emulator-authored diagnostic that states the parser's internal field count.
Why: AWS reports one generic format clause for a structurally unparseable ARN; a client asserting on that clause never matches, and the emulator exposes parser internals as if they were API contract.
Fix: same validator — the unparseable/short-ARN branch must emit the generic `Invalid ARN format: ` clause.
Traces: states-describe-state-machine-alias-arn-length-bounds#task#6.

Cause 5 of 5 — UpdateStateMachineAlias, a well-formed state-machine ARN supplied where an ALIAS ARN is required.
AWS: Smithy: UpdateStateMachineAlias.stateMachineAliasArn -> Arn @length 1..256, modelled error InvalidArn (400). Recorded: 400, message "Invalid state machine alias ARN was specified for the resource: <arn>". Fixed text: the whole sentence `Invalid state machine alias ARN was specified for the resource: `; the variable part is the ARN from the request. Note there is NO `Invalid Arn: '...'` wrapper for this class — the resource-kind mismatch is reported as a plain sentence.
Emulator: 400 with "Invalid Arn: 'Invalid ARN stateMachine alias: <arn>'" — wrong sentence and a wrapper AWS does not use here.
Why: the one refusal that tells a caller it passed a state-machine ARN instead of an alias ARN is unrecognisable, so client code that branches on this sentence (to re-resolve the alias ARN) cannot.
Fix: UpdateStateMachineAlias's input validation — the alias-kind check must emit the unwrapped resource sentence rather than routing through the generic ARN-format formatter.
Traces: states-update-state-machine-alias-arn-refusals#task#3.

No open issue covers ARN refusal wording for this service; the nearest open Step Functions issues (e.g. 20261204T160517Z-states-asl-definition-validator-produces-wrong-diagnostics-valid.md) concern definition diagnostics, not the ARN validator.

## Evidence
Cause 1 — publish-state-machine-version-arn-length-edge#task#1, PublishStateMachineVersion: expected 400 $.message "Invalid Arn: 'Region can not be empty: arn:aws:states::000000000000:stateMachine:<long-name>'"; got 400 $.message "Invalid Arn: 'Expected the ARN arn:aws:states::000000000000:stateMachine:<long-name> to be within region (us-west-2).'".
Cause 2 — stop-execution-execution-arn-length-edge#task#1, StopExecution: expected "Invalid Arn: 'Region can not be empty: arn:aws:states::000000000000:execution:halt-edge:<long-name>'"; got "Invalid Arn: 'Expected the ARN ... to be within region (us-west-2).'".
Cause 3 — tag-resource-arn-length-bounds#task#4, TagResource: expected "Invalid Arn: 'Region can not be empty: arn:aws:states:::stateMachine:<long-name>'"; got "Invalid Arn: 'Expected the ARN ... to be within region (us-west-2).'".
Cause 4 — states-describe-state-machine-alias-arn-length-bounds#task#6, DescribeStateMachineAlias: expected "Invalid Arn: 'Invalid ARN format: arn:aws:states:<256-char-region>'"; got "Invalid Arn: 'Invalid ARN: expected 6 colon-delimited fields in arn:aws:states:<256-char-region>'".
Cause 5 — states-update-state-machine-alias-arn-refusals#task#3, UpdateStateMachineAlias: expected "Invalid state machine alias ARN was specified for the resource: arn:aws:states:us-west-2:000000000000:stateMachine:<name>"; got "Invalid Arn: 'Invalid ARN stateMachine alias: arn:aws:states:us-west-2:000000000000:stateMachine:<name>'". HTTP status (400) and error code (InvalidArn) match in all five; only the message text diverges.

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus) against the emulator built from this checkout.
2. Cause 1: call PublishStateMachineVersion with stateMachineArn = "arn:aws:states::000000000000:stateMachine:<name>" (empty region field) and compare $.message (fixture publish-state-machine-version-arn-length-edge, step task#1).
3. Cause 2: call StopExecution with an executionArn whose region field is empty (fixture stop-execution-execution-arn-length-edge, step task#1).
4. Cause 3: call TagResource with resourceArn = "arn:aws:states:::stateMachine:<name>" (fixture tag-resource-arn-length-bounds, step task#4).
5. Cause 4: call DescribeStateMachineAlias with a 4-field ARN such as "arn:aws:states:<long-region>" (fixture states-describe-state-machine-alias-arn-length-bounds, step task#6).
6. Cause 5: call UpdateStateMachineAlias passing a state-machine ARN as stateMachineAliasArn (fixture states-update-state-machine-alias-arn-refusals, step task#3).
Each step must answer 400 with the AWS sentence quoted in the evidence.
