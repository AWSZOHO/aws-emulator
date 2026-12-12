Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections|_only_diagnostic#19|AssertionError|assert resp["result"] == "FAIL", f"expected FAIL, got {resp!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 33fbc32c6a76ab5fea5164132d9b9bec37665180

# stepfunctions: ValidateStateMachineDefinition accepts a non-literal Choice TimestampEquals value — result OK with no diagnostics instead of FAIL / SCHEMA_VALIDATION_FAILED

> _Note: this issue was identified against the code base at commit `33fbc32c6a76ab5fea5164132d9b9bec37665180`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateStateMachineDefinition

## Description
One net-new cause in the Step Functions static definition validator (ValidateStateMachineDefinition).

Cause 1 of 1: a Choice rule whose timestamp comparator (TimestampEquals, and by the same rule TimestampLessThan / TimestampGreaterThan / TimestampLessThanEquals / TimestampGreaterThanEquals) carries a value that is not a literal RFC3339 timestamp is accepted as valid. Failing check: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections.

AWS: the Amazon States Language requires the operand of a Timestamp* comparator to be a literal RFC3339 timestamp string; a variable/JSONPath shorthand such as "$myvar" is not one, and the comparator must instead be written as the "<Comparator>Path" form to take a path. ValidateStateMachineDefinition reports such a definition as a failure rather than raising: Smithy (com.amazonaws.sfn) ValidateStateMachineDefinitionOutput.result is the required enum ValidateStateMachineDefinitionResultCode with values OK|FAIL, and diagnostics is the required ValidateStateMachineDefinitionDiagnosticList whose element carries required severity (ERROR|WARNING), required code (ValidateStateMachineDefinitionCode — the documented error codes include SCHEMA_VALIDATION_FAILED, "Schema validation reported errors"), required message, and optional location documented as "/States/<StateName>/<FieldName>". HTTP status is 200 in both the OK and FAIL cases — a rejected definition is reported in the body, not as an error. Recorded behavior for this definition: HTTP 200, result "FAIL", exactly one diagnostic with code "SCHEMA_VALIDATION_FAILED", message "String does not match RFC3339 timestamp" and location "/States/TaskState/Choices[0]/TimestampEquals". In that message the whole text "String does not match RFC3339 timestamp" is fixed; nothing in it comes from the request. In the location only the fixed path skeleton "/States/<StateName>/Choices[<index>]/<ComparatorName>" is a requirement — <StateName> is the Choice state's name from the submitted definition, <index> is the 0-based position of the offending rule in that state's Choices array, and <ComparatorName> is the comparator member name; "TaskState", "0" and "TimestampEquals" are only this recording's values.

Emulator: the same request answers HTTP 200 with {"result": "OK", "diagnostics": [], "truncated": false} — the non-literal timestamp operand produces no diagnostic at all. The validator does type-check neighbouring constructs correctly in the same request sequence (the 51-variable Assign overrun, 'Assign' on a Retrier and the variable shorthand in ResultPath all produce the expected single SCHEMA_VALIDATION_FAILED/VARIABLE_COUNT_LIMIT_EXCEEDED diagnostics), so the gap is specific to the Choice timestamp comparator operand check. Because the check asserts at this point, the later assertion in the same check (a malformed/unclosed States.Format(...) intrinsic in Parameters) was never exercised and its behavior is unknown; it is not claimed here.

Why: a client that uses ValidateStateMachineDefinition as a pre-flight gate (CI linting, console/CDK validation, template checks) is told a definition is valid when AWS would report FAIL for it, so the invalid definition is only caught later — at CreateStateMachine time or, worse, at execution time where the Choice rule can never match. Automation is documented to rely on the result field, and that field is wrong here.

Fix: the static-validation path of the ValidateStateMachineDefinition handler — specifically the Choice-rule schema check that validates a Timestamp* comparator's operand as a literal RFC3339 timestamp and emits the SCHEMA_VALIDATION_FAILED diagnostic (with severity ERROR and the /States/<StateName>/Choices[<index>]/<ComparatorName> location) and flips the response result to FAIL. Note this is distinct from the already-open runtime issue 20261108T033044Z-stepfunctions-choice-timestamp-comparators-do-not-compare-instants.md, which concerns comparing instants during execution, not static validation of the operand's form.

Traces: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections (assertion at the bad_timestamp step: "expected FAIL, got {'result': 'OK', 'diagnostics': [], 'truncated': False, ...}").

## Evidence
Check stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections, bad_timestamp step.

Request (ValidateStateMachineDefinition, definition):
{"StartAt": "TaskState", "States": {"TaskState": {"Type": "Choice", "Choices": [{"Variable": "$.ts", "TimestampEquals": "$myvar", "Next": "Done"}], "Default": "Done"}, "Done": {"Type": "Pass", "End": true}}}

Expected (AWS), HTTP 200:
  result    = "FAIL"
  diagnostics = exactly one entry:
      severity = "ERROR"
      code     = "SCHEMA_VALIDATION_FAILED"
      message  = "String does not match RFC3339 timestamp"   (entirely fixed text)
      location = "/States/TaskState/Choices[0]/TimestampEquals"
                 (template: /States/<StateName>/Choices[<index>]/<ComparatorName>, all three parts
                  taken from the submitted definition)

Actual (emulator), HTTP 200:
  {'result': 'OK', 'diagnostics': [], 'truncated': False}

Harness output:
  File "check_stepfunctions_sfn_static_variable_validation_field_and_syntax_rejections.py", line 22, in _only_diagnostic
    assert resp["result"] == "FAIL", f"expected FAIL, got {resp!r}"
  AssertionError: expected FAIL, got {'result': 'OK', 'diagnostics': [], 'truncated': False, ...}

Control (same check, passes): the literal operand {"Variable": "$.ts", "TimestampEquals": "2024-01-01T00:00:00Z", ...} validates OK, so the divergence is the missing rejection of the non-literal operand, not an over-strict timestamp parser.

## Steps to Reproduce
1. Call stepfunctions ValidateStateMachineDefinition with definition:
   {"StartAt":"TaskState","States":{"TaskState":{"Type":"Choice","Choices":[{"Variable":"$.ts","TimestampEquals":"$myvar","Next":"Done"}],"Default":"Done"},"Done":{"Type":"Pass","End":true}}}
2. Observe the response: emulator returns result=OK with an empty diagnostics list; AWS returns result=FAIL with one ERROR diagnostic code SCHEMA_VALIDATION_FAILED, message "String does not match RFC3339 timestamp", location "/States/TaskState/Choices[0]/TimestampEquals".
3. Control: repeat with TimestampEquals set to "2024-01-01T00:00:00Z" — both AWS and the emulator return result=OK.
4. Re-replay check stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections to confirm; note the check continues past this point to a malformed States.Format(...) intrinsic assertion that has not yet been exercised.
