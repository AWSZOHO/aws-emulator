Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-validate-task-map-parallel-bound-diagnostics
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-validate-task-map-parallel-bound-diagnostics stepfunctions-validate-transition-and-state-name-diagnostics stepfunctions-validate-wait-state-field-diagnostics
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*]
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.result
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 7fa70f9f354e2c0398f67faf2e9a75ae85cd7ed7

# states ValidateStateMachineDefinition misses ASL schema rules: result OK with empty diagnostics where AWS returns FAIL / SCHEMA_VALIDATION_FAILED

> _Note: this issue was identified against the code base at commit `7fa70f9f354e2c0398f67faf2e9a75ae85cd7ed7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateStateMachineDefinition

## Description
One net-new cause in the Step Functions static definition validator, exercised by three wire fixtures that all diverge the same way (same divergence key service=states|ValidateStateMachineDefinition|status=200->200|keys=$.diagnostics[0],$.result).

Cause 1 of 1: ValidateStateMachineDefinition does not apply a family of Amazon States Language schema rules, so a definition that AWS reports as invalid is reported as valid. The representative case is a Map state that declares BOTH of the mutually exclusive sub-workflow fields (ItemProcessor and Iterator); the two other fixtures in the same cluster exercise the same validator gap for state-transition / state-name rules (stepfunctions-validate-transition-and-state-name-diagnostics#task#7) and for Wait-state field rules (stepfunctions-validate-wait-state-field-diagnostics#task#4). Fixture: stepfunctions-validate-task-map-parallel-bound-diagnostics, step task#9.

AWS: ValidateStateMachineDefinition reports an invalid definition in the response body rather than raising. Smithy (com.amazonaws.sfn#AWSStepFunctions): ValidateStateMachineDefinitionOutput.result is the required enum ValidateStateMachineDefinitionResultCode with values OK|FAIL; diagnostics is the required ValidateStateMachineDefinitionDiagnosticList whose ValidateStateMachineDefinitionDiagnostic carries required severity (ERROR|WARNING), required code (ValidateStateMachineDefinitionCode — the documented error codes include SCHEMA_VALIDATION_FAILED, "Schema validation reported errors"), required message, and optional location documented as "/States/<StateName>/<FieldName>". The only modeled error is ValidationException (400); a definition that breaks an ASL schema rule is NOT an error — HTTP status stays 200 and the verdict is carried by result. Recorded behavior for the representative definition: HTTP 200, result "FAIL", with the diagnostic {severity "ERROR", code "SCHEMA_VALIDATION_FAILED", message "There should only be one of the following fields: [ItemProcessor, Iterator]", location "/States/M"}. In that message the fixed text is "There should only be one of the following fields: [" ... "]"; the bracketed list is the set of mutually exclusive field names actually present in the submitted state, and the location is the fixed skeleton "/States/<StateName>" with <StateName> taken from the submitted definition — the literal "M" and the specific pair ItemProcessor/Iterator are only this recording's values, not part of the requirement. The same holds for the other two fixtures: the code is SCHEMA_VALIDATION_FAILED at severity ERROR, the message is the rule's fixed wording with the offending field/state names substituted from the request, and result is FAIL.

Emulator: the same requests answer HTTP 200 with result "OK" and an empty diagnostics list — $.result is "OK" where "FAIL" is expected and $.diagnostics[0] is missing entirely. No diagnostic of any code or severity is produced, so the broken rule is not reported at all.

Why: a client that uses ValidateStateMachineDefinition as a pre-flight gate (CI linting, console/CDK/template validation) is told the definition is valid. The documentation directs automation to rely on the result field, and that field is wrong, so the invalid definition passes the gate and only fails later at CreateStateMachine or at execution time, where a Map state with two sub-workflow fields, an unreachable/undefined transition target or a malformed Wait field misbehaves instead of being refused.

Fix: the static-validation path of the ValidateStateMachineDefinition handler — the per-state ASL schema checks that must emit a SCHEMA_VALIDATION_FAILED diagnostic (severity ERROR, location /States/<StateName>[/<FieldName>], the rule's fixed message wording with the request's field/state names) and flip the response result to FAIL: specifically the mutually-exclusive-fields check on Map/Parallel sub-workflow members (ItemProcessor vs Iterator), the state-name/transition-target checks, and the Wait-state field checks. Related but distinct and NOT covering this: open issue 20261212T075254Z-stepfunctions-validatestatemachinedefinition-accepts-a-non-literal-choice-timestampequals.md concerns only the Choice Timestamp* comparator operand rule in the same validator.

Traces: stepfunctions-validate-task-map-parallel-bound-diagnostics#task#9 (representative), stepfunctions-validate-transition-and-state-name-diagnostics#task#7, stepfunctions-validate-wait-state-field-diagnostics#task#4.

## Evidence
Replay of fixture stepfunctions-validate-task-map-parallel-bound-diagnostics, step task#9 (operation ValidateStateMachineDefinition, service states):

Expected (recorded AWS), HTTP 200:
  $.result        = "FAIL"
  $.diagnostics[0] = {"severity": "ERROR", "code": "SCHEMA_VALIDATION_FAILED", "message": "There should only be one of the following fields: [ItemProcessor, Iterator]", "location": "/States/M"}

Actual (emulator), HTTP 200:
  $.result        = "OK"
  $.diagnostics[0] = missing (diagnostics is empty)

Replay detail, verbatim:
  "$.diagnostics[0]: missing (expected {'code': 'SCHEMA_VALIDATION_FAILED', 'location': '/States/M', 'message': 'There should only be one of the following fields: [ItemProcessor, Iterator]', 'severity': 'ERROR'}, got None)"
  "$.result: value_mismatch (expected 'FAIL', got 'OK')"

Two further fixtures diverge identically (same divergence key, result OK + empty diagnostics where FAIL + one SCHEMA_VALIDATION_FAILED diagnostic is recorded):
  stepfunctions-validate-transition-and-state-name-diagnostics#task#7
  stepfunctions-validate-wait-state-field-diagnostics#task#4

Model grounding (smithy_query on services/service-com-amazonaws-sfn-awsstepfunctions/smithy-model/com-amazonaws-sfn-awsstepfunctions.json):
  ValidateStateMachineDefinitionOutput.result: required, enum ValidateStateMachineDefinitionResultCode = [OK, FAIL]
  ValidateStateMachineDefinitionOutput.diagnostics: required list of ValidateStateMachineDefinitionDiagnostic{severity (required), code (required), message (required), location}
  ValidateStateMachineDefinitionDiagnostic docs: error code SCHEMA_VALIDATION_FAILED = "Schema validation reported errors"; location format "/States/<StateName>/<FieldName>"
  Only modeled error: ValidationException (400) — an ASL rule violation is reported at HTTP 200 in the body, not as an error.

Corpus context: 1322/1338 steps passed; this cluster is the only divergence in the run not already owned by an open issue or blocked by a stub.

## Steps to Reproduce
1. Replay fixture stepfunctions-validate-task-map-parallel-bound-diagnostics against the emulator and stop at step task#9 (ValidateStateMachineDefinition).
2. The request submits a definition containing a Map state that declares both ItemProcessor and Iterator.
3. Observe the response: the emulator answers HTTP 200 with {"result": "OK"} and an empty diagnostics list. AWS answers HTTP 200 with {"result": "FAIL"} and one diagnostic {severity "ERROR", code "SCHEMA_VALIDATION_FAILED", message "There should only be one of the following fields: [ItemProcessor, Iterator]", location "/States/M"} — where the state name in the location and the field names in the bracketed list come from the submitted definition.
4. Repeat with fixtures stepfunctions-validate-transition-and-state-name-diagnostics (step task#7) and stepfunctions-validate-wait-state-field-diagnostics (step task#4): both likewise answer result=OK with no diagnostics where a FAIL plus one SCHEMA_VALIDATION_FAILED ERROR diagnostic is recorded.
5. After fixing, re-replay all three fixture steps above to confirm each now returns result=FAIL with the expected diagnostic code, severity, message and location.
