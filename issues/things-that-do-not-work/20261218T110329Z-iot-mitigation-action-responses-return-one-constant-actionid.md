Issue-Source: trace-sweep-divergence
Issue-Trace: iot-mitigation-action-crud-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-mitigation-action-crud-lifecycle iot-mitigation-action-device-certificate-lifecycle iot-mitigation-action-device-certificate-type iot-mitigation-action-duplicate-create-error iot-mitigation-action-enable-logging-type iot-mitigation-action-lifecycle-and-errors iot-mitigation-action-lifecycle-thing-group iot-mitigation-action-name-length-bound iot-mitigation-action-name-pattern-bound iot-mitigation-action-thing-group-lifecycle iot-mitigation-action-thing-group-quarantine-lifecycle
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|CreateMitigationAction|2xx->2xx|$.actionId
Issue-Key: iot|DescribeMitigationAction|2xx->2xx|$.actionId
Issue-Key: iot|UpdateMitigationAction|2xx->2xx|$.actionId
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: fa813556345fef96e28f038da58db774788e8b9e

# iot: mitigation action responses return one constant actionId instead of a per-action identifier

> _Note: this issue was identified against the code base at commit `fa813556345fef96e28f038da58db774788e8b9e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMitigationAction

## Description
The emulator's IoT mitigation-action surface hands out a single hard-wired actionId value for every mitigation action, so the identifier is neither unique per action nor derived from the action it names. The replay flags this on all three operations that return actionId. 3 causes, numbered below.

Cause 1 of 3: CreateMitigationAction returns a non-per-action actionId.
AWS: Smithy: CreateMitigationAction -> CreateMitigationActionResponse { actionArn: MitigationActionArn, actionId: MitigationActionId }; MitigationActionId is an unconstrained string, so the model states no format and this is recorded behavior only. The recording shows AWS minting a fresh, per-action identifier (UUID form) at create time, so two different mitigation actions never carry the same actionId.
Emulator: for every CreateMitigationAction in the corpus the response carries the identical actionId, the fixed value '75926fec-bb27-40a2-b0f3-43bb72edc349' (status 200 both sides; the divergence is on $.actionId only). The cluster spans 12 create steps across 12 different fixtures, each creating a differently-named action, and all 12 get that one value, which is what shows the id is a constant rather than a generated one.
Why: a client that keys a mitigation action by actionId (storing it, correlating audit-mitigation task results back to the action that ran, or asserting that two actions differ) cannot distinguish two actions at all, and any id it persisted from one action resolves to every other action.
Fix: the CreateMitigationAction handler's identifier generation / the mitigation-action state that records the action, which must mint and store a fresh id per created action instead of returning a literal.
Traces: iot-mitigation-action-crud-lifecycle#task#2 (representative); also iot-mitigation-action-device-certificate-lifecycle#task#2, iot-mitigation-action-device-certificate-lifecycle#task#4, iot-mitigation-action-device-certificate-type#task#1, iot-mitigation-action-duplicate-create-error#setup#1, iot-mitigation-action-enable-logging-type#task#1, iot-mitigation-action-lifecycle-and-errors#setup#3, iot-mitigation-action-lifecycle-thing-group#task#3, iot-mitigation-action-name-length-bound#task#4, iot-mitigation-action-name-pattern-bound#task#4, iot-mitigation-action-thing-group-lifecycle#task#2, iot-mitigation-action-thing-group-quarantine-lifecycle#task#3.

Cause 2 of 3: DescribeMitigationAction echoes the same constant actionId.
AWS: Smithy: DescribeMitigationAction -> DescribeMitigationActionResponse { actionName, actionType, actionArn, actionId, roleArn, actionParams, creationDate, lastModifiedDate }; recorded behavior only for the id's format. AWS returns the actionId that was minted for THAT action by its create call, so a read is consistent with the create it follows and differs between two actions.
Emulator: DescribeMitigationAction answers 200 with the same fixed '75926fec-bb27-40a2-b0f3-43bb72edc349' for every action read, so the value the read returns does not come from the described action's own creation; the replay reports $.actionId as a value_mismatch on 10 read steps.
Why: read-after-create is not self-consistent per action - a client comparing the id it got from CreateMitigationAction against the id a later DescribeMitigationAction reports for a DIFFERENT action sees a false match, and cannot use the field to confirm it is looking at the action it created.
Fix: the DescribeMitigationAction handler / the mitigation-action state it reads, which must return the id stored with that named action.
Traces: iot-mitigation-action-crud-lifecycle#task#3 (cause representative); also iot-mitigation-action-crud-lifecycle#task#5, iot-mitigation-action-device-certificate-lifecycle#task#3, iot-mitigation-action-device-certificate-type#task#2, iot-mitigation-action-duplicate-create-error#task#3, iot-mitigation-action-enable-logging-type#task#2, iot-mitigation-action-lifecycle-and-errors#task#4, iot-mitigation-action-lifecycle-thing-group#task#4, iot-mitigation-action-thing-group-lifecycle#task#3, iot-mitigation-action-thing-group-quarantine-lifecycle#task#4.

Cause 3 of 3: UpdateMitigationAction returns the same constant actionId.
AWS: Smithy: UpdateMitigationAction -> UpdateMitigationActionResponse { actionArn, actionId }; recorded behavior only for the id's format. An update does not re-key the action: AWS returns the action's existing, per-action id.
Emulator: UpdateMitigationAction answers 200 with the same fixed '75926fec-bb27-40a2-b0f3-43bb72edc349', reported as a $.actionId value_mismatch, so the id an update returns is likewise unrelated to the action being updated.
Why: a client that re-reads the id after an update to verify it is still operating on the same action gets a value that would match any action, so the check is vacuous.
Fix: the UpdateMitigationAction handler, which must echo the id held in state for the named action.
Traces: iot-mitigation-action-crud-lifecycle#task#4.

Note on scope: the fixed value quoted above is the emulator's literal, reproduced only as evidence that the id is constant - the requirement is that each mitigation action carry its own id and that reads/updates return that action's id, not that any particular id string be produced. No open issue owns these steps: the replay reports owned_by empty for all three clusters, and the other open iot issues (20261217T153115Z-iot-read-responses-diverge-getcommand-omits-namespace-job.md, 20261210T012159Z-iot-client-error-responses-diverge-from-aws-emulator.md) cover unrelated read fields and error-message text respectively.

## Evidence
Replay of simparity-wire-aws-v1 (252 fixtures, 1558 steps, 1412 passed, score 90.6%), three unowned divergence clusters, all service=iot, all HTTP 200 expected and 200 actual:

1) divergence_key service=iot|CreateMitigationAction|status=200->200|keys=$.actionId - fixture iot-mitigation-action-crud-lifecycle step task#2, detail: "$.actionId: value_mismatch (expected '<shaped-not-asserted>', got '75926fec-bb27-40a2-b0f3-43bb72edc349')", affected_count 12 - the same actual value for 12 create steps in 12 distinct fixtures.

2) divergence_key service=iot|DescribeMitigationAction|status=200->200|keys=$.actionId - fixture iot-mitigation-action-crud-lifecycle step task#3, detail: "$.actionId: value_mismatch (expected '75926fec-bb27-40a2-b0f3-43bb72edc349', got '75926fec-bb27-40a2-b0f3-43bb72edc349')", affected_count 10.

3) divergence_key service=iot|UpdateMitigationAction|status=200->200|keys=$.actionId - fixture iot-mitigation-action-crud-lifecycle step task#4, detail: "$.actionId: value_mismatch (expected '75926fec-bb27-40a2-b0f3-43bb72edc349', got '75926fec-bb27-40a2-b0f3-43bb72edc349')", affected_count 1.

Model evidence: Smithy com.amazonaws.iot#MitigationActionId is an unconstrained string; CreateMitigationAction/UpdateMitigationAction return {actionArn, actionId}, DescribeMitigationAction returns actionId alongside actionName/actionArn/creationDate/lastModifiedDate. Expected AWS behavior (recorded behavior only): one freshly generated id per mitigation action, echoed unchanged by describe and update of that action.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay fixture iot-mitigation-action-crud-lifecycle: step task#2 creates a mitigation action (CreateMitigationAction) and returns $.actionId; steps task#3/task#5 read it back (DescribeMitigationAction) and step task#4 updates it (UpdateMitigationAction).
3. Then replay any second mitigation-action fixture, e.g. iot-mitigation-action-thing-group-lifecycle#task#2 or iot-mitigation-action-enable-logging-type#task#1, which creates a differently-named action.
4. Compare the $.actionId values: every create in every fixture returns the identical id, and describe/update return that same id rather than the id belonging to the action under test. AWS returns a distinct id per action and echoes that action's own id on describe/update.
