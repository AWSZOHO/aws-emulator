Issue-Source: trace-sweep-divergence
Issue-Trace: states-create-state-machine-alias-numeric-name-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: states-create-state-machine-alias-numeric-name-refusals states-update-state-machine-tracing-configuration-refusals
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|CreateStateMachineAlias|4xx->2xx|$.__type
Issue-Key: states|CreateStateMachineAlias|4xx->2xx|$.message
Issue-Key: states|CreateStateMachineAlias|4xx->2xx|status
Issue-Key: states|ListStateMachineAliases|2xx->2xx|$.stateMachineAliases[*]
Issue-Key: states|ListStateMachineAliases|2xx->2xx|$.stateMachineAliases[*].stateMachineAliasArn
Issue-Key: states|UpdateStateMachine|4xx->4xx|$.Message
Issue-Key: states|UpdateStateMachine|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 4193ba347a4ab902e1c71afa307e4b7875069e1c

# states: alias and state-machine update refusals are missing, so invalid input is accepted

> _Note: this issue was identified against the code base at commit `4193ba347a4ab902e1c71afa307e4b7875069e1c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStateMachineAlias

## Description
The shared fault is the request-refusal layer for the alias and state-machine update operations: input AWS refuses with a 400 is either accepted outright (and then persisted and listed) or refused with the wrong error class. 3 causes.

Cause 1 of 3 — CreateStateMachineAlias accepts a NUMERIC alias name.
AWS: Smithy: CreateStateMachineAlias.name -> CharacterRestrictedName, required, @length 1..80, @pattern ^(?=.*[a-zA-Z_\-\.])[a-zA-Z0-9_\-\.]+$; modelled error InvalidName (com.amazonaws.sfn#InvalidName, client, HTTP 400, "The provided name is not valid"). The pattern alone admits strings like "-1", "1.5" and "1e3", but the recorded responses show AWS applies a further rule: a name that parses as a NUMBER is refused with 400, __type "com.amazonaws.swf.service.v2.model#InvalidName" and message "Failed to create alias because the name <name> is numeric." Fixed text: `Failed to create alias because the name ` + `` + ` is numeric.`; the single variable part is the rejected name taken verbatim from the request ("-1", "1.5", "1e3" in the recording).
Emulator: 200 with a created alias — no __type, no message. Numeric names pass because only the modelled @pattern is checked.
Why: alias names must stay distinguishable from version numbers in a stateMachineAliasArn (`...:stateMachine:<name>:<alias>` vs a numeric version suffix). A client that relies on AWS refusing numeric alias names creates aliases here that cannot exist in AWS, and any code handling InvalidName for this case is never exercised.
Fix: CreateStateMachineAlias's input validation — add the numeric-name refusal (raise InvalidName) after the @pattern check.
Traces: states-create-state-machine-alias-numeric-name-refusals#task#3 (also task#4, task#5 for "1.5" and "1e3").

Cause 2 of 3 — ListStateMachineAliases then reports the aliases that should never have been created.
AWS: Smithy: ListStateMachineAliases.stateMachineAliases -> StateMachineAliasList, required. Because the three numeric creates are refused, the recorded listing contains exactly ONE entry: the single validly named alias, its stateMachineAliasArn being the state machine's ARN plus `:<alias-name>`.
Emulator: 200 with FOUR entries — the three numeric names (`:-1`, `:1.5`, `:1e3`) plus the valid one, and the first element's stateMachineAliasArn is the `:-1` alias rather than the valid alias, so ordering and contents both diverge.
Why: the store holds resources AWS would never hold, so every read path over aliases (listing, describe, routing resolution, pagination counts) reports state a real account cannot reach. This is the state-visible consequence of cause 1 and must be re-checked once the refusal lands.
Fix: follows from cause 1 (nothing to persist); confirm ListStateMachineAliases' projection returns only persisted aliases in AWS's order.
Traces: states-create-state-machine-alias-numeric-name-refusals#task#7.

Cause 3 of 3 — UpdateStateMachine misclassifies a non-boolean tracingConfiguration.enabled.
AWS: Smithy: UpdateStateMachine.tracingConfiguration -> TracingConfiguration, whose `enabled` member is a boolean; a JSON string where a boolean is modelled never reaches operation validation, so AWS fails DESERIALIZATION: 400 with __type "com.amazon.coral.service#SerializationException" and the member key "Message" (capital M) carrying "STRING_VALUE can not be converted to an Boolean". Fixed text: the whole sentence, including the literal placeholder token `STRING_VALUE` and AWS's "an Boolean" wording; nothing in it is taken from the request.
Emulator: 400 but __type "ValidationException" and $.Message "expected boolean, got string" — the wrong error class (a modelled operation error instead of the protocol-level serialization error) and an emulator-authored sentence.
Why: SDKs map SerializationException and ValidationException to different exception types and different retry/reporting behaviour, and a caller probing type coercion gets neither AWS's class nor AWS's text; a wire-level type error is reported as if the service had validated the value.
Fix: the JSON deserializer for UpdateStateMachine's input shape (the shared boolean-coercion path) must raise the protocol SerializationException with AWS's fixed sentence, before operation validation runs.
Traces: states-update-state-machine-tracing-configuration-refusals#task#3 (also task#4).

No open issue covers alias-name validation, alias listing contents or boolean coercion for this service.

## Evidence
Cause 1 — states-create-state-machine-alias-numeric-name-refusals#task#3, CreateStateMachineAlias: expected status 400 with $.__type 'com.amazonaws.swf.service.v2.model#InvalidName' and $.message 'Failed to create alias because the name -1 is numeric.'; got status 200 with neither field (same divergence at task#4 for name "1.5" and task#5 for "1e3").
Cause 2 — states-create-state-machine-alias-numeric-name-refusals#task#7, ListStateMachineAliases: expected one alias whose stateMachineAliasArn ends ':sim2real-probe-alias-<id>'; got four — $.stateMachineAliases[0].stateMachineAliasArn ends ':-1', with [1] ':1.5' and [2] ':1e3' extra and the valid alias demoted to [3].
Cause 3 — states-update-state-machine-tracing-configuration-refusals#task#3, UpdateStateMachine: expected 400 with $.__type 'com.amazon.coral.service#SerializationException' and $.Message 'STRING_VALUE can not be converted to an Boolean'; got 400 with $.__type 'ValidationException' and $.Message 'expected boolean, got string' (also task#4).

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus) against the emulator built from this checkout.
2. Cause 1: CreateStateMachine, then CreateStateMachineAlias with name "-1" (then "1.5", then "1e3") and a valid routingConfiguration — each must answer 400 InvalidName with 'Failed to create alias because the name <name> is numeric.' (fixture states-create-state-machine-alias-numeric-name-refusals, steps task#3/4/5).
3. Cause 2: create one validly named alias on the same state machine and call ListStateMachineAliases — exactly that one alias must be returned (same fixture, step task#7).
4. Cause 3: call UpdateStateMachine with tracingConfiguration.enabled sent as the JSON string "true" — must answer 400 with __type 'com.amazon.coral.service#SerializationException' and Message 'STRING_VALUE can not be converted to an Boolean' (fixture states-update-state-machine-tracing-configuration-refusals, steps task#3/4).
