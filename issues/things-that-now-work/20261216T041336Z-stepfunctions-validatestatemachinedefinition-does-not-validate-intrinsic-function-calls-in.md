Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections|_only_diagnostic#25|AssertionError|assert resp["result"] == "FAIL", f"expected FAIL, got {resp!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: f422e3ac0ce2b5159927949f0452b1b044761853

# ValidateStateMachineDefinition does not validate intrinsic-function calls in '.$' payload-template fields: a malformed States.Format(...) returns result OK with no diagnostics

> _Note: this issue was identified against the code base at commit `f422e3ac0ce2b5159927949f0452b1b044761853`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateStateMachineDefinition

## Description
One net-new cause in the Step Functions static definition validator, grounded in the failing behavioral check stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections.

Cause 1 of 1: ValidateStateMachineDefinition does not validate the VALUE of a payload-template field whose name ends in '.$' (Parameters/Arguments-style fields). AWS requires such a value to be either a valid JSONPath or a valid intrinsic-function call; the emulator accepts a syntactically malformed intrinsic call (here an unterminated States.Format(...) with no closing parenthesis and no second argument) as valid.

AWS: ValidateStateMachineDefinition reports an invalid definition in the response body rather than raising. Smithy (com.amazonaws.sfn#AWSStepFunctions): ValidateStateMachineDefinitionOutput.result is the required enum ValidateStateMachineDefinitionResultCode with values OK|FAIL; diagnostics is the required list of ValidateStateMachineDefinitionDiagnostic{severity (required, ERROR|WARNING), code (required), message (required), location (optional, documented format "/States/<StateName>/<FieldName>")}. The documented error codes include SCHEMA_VALIDATION_FAILED = "Schema validation reported errors", and the warning codes include NO_DOLLAR ("No .$ on a field that appears to be a JSONPath or Intrinsic Function") — i.e. the service explicitly inspects the JSONPath/intrinsic nature of these fields. The only modeled error is ValidationException (400); an ASL rule violation is NOT an error, so the HTTP status stays 200 and the verdict is carried by result. Recorded behavior for a Pass state whose Parameters contains a key ending in '.$' bound to a malformed intrinsic call: HTTP 200, result "FAIL", exactly one diagnostic with code SCHEMA_VALIDATION_FAILED, message "The value for the field '<fieldName>' must be a valid JSONPath or a valid intrinsic function call" and location "/States/<StateName>/Parameters". In that message the fixed text is "The value for the field '" ... "' must be a valid JSONPath or a valid intrinsic function call"; the single variable part is the offending field name taken verbatim from the submitted definition (in the recording, 'msg.$'). In the location the fixed skeleton is "/States/<StateName>/Parameters" with the state name taken from the submitted definition (in the recording, 'TaskState'). The literal 'msg.$' and 'TaskState' are only this run's values, not part of the requirement. The counterpart in the same check confirms the rule is about the VALUE and not about '.$' fields at all: the same state with a well-formed "States.Format('Hello {}', $.name)" must validate result=OK with no diagnostics (the emulator already does this, correctly).

Emulator: the malformed-intrinsic definition answers HTTP 200 with {"result": "OK", "diagnostics": [], "truncated": false} — result is OK where FAIL is required, and no diagnostic of any code or severity is emitted, so the broken field is not reported at all. (The other rules exercised by the same check — the 50-variables-per-state cap, 'Assign' on a Retrier, a variable shorthand in ResultPath, and a non-literal Choice TimestampEquals — were asserted earlier in the same check and did pass, so the defect is isolated to the payload-template intrinsic/JSONPath rule.)

Why: a client that uses ValidateStateMachineDefinition as a pre-flight gate (CI linting, console/CDK/SAM template validation) is told a definition containing a malformed intrinsic call is valid. The service documentation directs automation to rely solely on the result field, and that field is wrong, so the definition passes the gate and instead fails later at CreateStateMachine or at execution time with a States.Runtime failure that is far harder to attribute to the offending field.

Fix: the static-validation path of the ValidateStateMachineDefinition handler — add the payload-template field check that, for every object member whose name ends in '.$' (Parameters, and the equivalent payload-template fields), parses the value as a JSONPath or an intrinsic-function call and, on failure, emits one diagnostic (severity ERROR, code SCHEMA_VALIDATION_FAILED, message "The value for the field '<fieldName>' must be a valid JSONPath or a valid intrinsic function call" with the request's field name substituted, location "/States/<StateName>/Parameters" with the request's state name substituted) and flips the response result to FAIL. Related but distinct and NOT covering this: open issue 20261215T015131Z-states-validatestatemachinedefinition-misses-asl-schema-rules-result-ok.md covers the Map/Parallel mutually-exclusive sub-workflow fields, the state-name/transition-target rules and the Wait-state field rules in the same validator; open issue 20261212T075254Z-stepfunctions-validatestatemachinedefinition-accepts-a-non-literal-choice-timestampequals.md covers the Choice Timestamp* comparator operand rule (that rule now passes in this run). Neither touches the '.$' payload-template intrinsic/JSONPath rule reported here.

Traces: behavioral check stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections (assertion at check line 146, _only_diagnostic on the malformed-States.Format definition).

## Evidence
Failing behavioral check: stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections (verdict: mismatch).

Request (ValidateStateMachineDefinition), definition:
  {"StartAt": "TaskState", "States": {"TaskState": {"Type": "Pass", "Parameters": {"msg.$": "States.Format('Hello {}'"}, "End": true}}}

Expected (recorded AWS), HTTP 200:
  result        = "FAIL"
  diagnostics   = exactly one entry:
      severity = "ERROR"
      code     = "SCHEMA_VALIDATION_FAILED"
      message  = "The value for the field 'msg.$' must be a valid JSONPath or a valid intrinsic function call"
      location = "/States/TaskState/Parameters"
  (fixed text: "The value for the field '" ... "' must be a valid JSONPath or a valid intrinsic function call"; variable part: the offending field name from the request. Location skeleton: "/States/<StateName>/Parameters", state name from the request.)

Actual (emulator), HTTP 200, verbatim from the replay:
  AssertionError: expected FAIL, got {'result': 'OK', 'diagnostics': [], 'truncated': False, 'ResponseMetadata': {... 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.0', ...}}}
  raised at check_stepfunctions_sfn_static_variable_validation_field_and_syntax_rejections.py line 22 (_only_diagnostic), called from line 146 (bad_format = _only_diagnostic(_validate(sfn, {...States.Format('Hello {}'...})))

Clean counterpart in the same check (passes, and must keep passing): the same Pass state with Parameters {"msg.$": "States.Format('Hello {}', $.name)"} validates result=OK.

Model grounding (smithy_query on services/service-com-amazonaws-sfn-awsstepfunctions/smithy-model/com-amazonaws-sfn-awsstepfunctions.json):
  ValidateStateMachineDefinitionOutput.result: required enum ValidateStateMachineDefinitionResultCode = [OK, FAIL]
  ValidateStateMachineDefinitionOutput.diagnostics: required list of ValidateStateMachineDefinitionDiagnostic{severity (required, ERROR|WARNING), code (required), message (required), location ("/States/<StateName>/<FieldName>")}
  ValidateStateMachineDefinitionDiagnostic docs: error code SCHEMA_VALIDATION_FAILED = "Schema validation reported errors"; warning code NO_DOLLAR = "No .$ on a field that appears to be a JSONPath or Intrinsic Function"
  Only modeled error: ValidationException (400) — an ASL rule violation is reported at HTTP 200 in the body, not as an error.

## Steps to Reproduce
1. Boot the emulator and replay behavioral check stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections.
2. The check reaches line 146 and calls ValidateStateMachineDefinition with definition {"StartAt": "TaskState", "States": {"TaskState": {"Type": "Pass", "Parameters": {"msg.$": "States.Format('Hello {}'"}, "End": true}}} — a payload-template field whose value is a malformed (unterminated) intrinsic-function call.
3. Observe the emulator answers HTTP 200 with {"result": "OK", "diagnostics": [], "truncated": false}.
4. AWS answers HTTP 200 with {"result": "FAIL"} and exactly one diagnostic {severity "ERROR", code "SCHEMA_VALIDATION_FAILED", message "The value for the field '<fieldName>' must be a valid JSONPath or a valid intrinsic function call", location "/States/<StateName>/Parameters"}, with <fieldName> and <StateName> taken from the submitted definition.
5. Confirm the clean counterpart still validates: the same state with Parameters {"msg.$": "States.Format('Hello {}', $.name)"} must return result=OK with no diagnostics.
6. After fixing, re-replay stepfunctions.sfn-static-variable-validation-field-and-syntax-rejections end to end — it also asserts the 50-variable cap, 'Assign' on a Retrier, a variable shorthand in ResultPath and a non-literal Choice TimestampEquals, all of which must stay passing.
