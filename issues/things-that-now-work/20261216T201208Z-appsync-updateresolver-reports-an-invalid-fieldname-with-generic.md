Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-update-resolver-field-name-grammar
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-update-resolver-field-name-grammar
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|UpdateResolver|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# AppSync UpdateResolver reports an invalid fieldName with generic constraint wording

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResolver

## Description
1 cause.

Cause 1 of 1: UpdateResolver's 400 for an out-of-grammar fieldName carries a generic Smithy constraint-violation message instead of AppSync's wording (fixture appsync-update-resolver-field-name-grammar, step task#6).
AWS: Smithy: UpdateResolver.fieldName is an @httpLabel targeting ResourceName, @length(1, 65536) @pattern "^[_A-Za-z][_0-9A-Za-z]*$"; the operation models BadRequestException (client, httpError 400). A fieldName that violates that pattern (e.g. one starting with a digit) is refused with HTTP 400 and the message "The field name <name> is invalid. Please refer to the documentation for more details." — fixed text around one variable part. In the recording the variable part is the member name 'name' as AppSync substitutes it for this error class, and the fixed remainder is "The field name " … " is invalid. Please refer to the documentation for more details."; the status (400) and the error code are as the emulator already returns them.
Emulator: returns HTTP 400 but with the generic framework text "1 validation error detected: Value '7signal' at 'fieldName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[_A-Za-z][_0-9A-Za-z]*$" — a different message class entirely, echoing the raw value and the regex.
Why: clients and test suites that match on AppSync's documented refusal text do not recognise the refusal, and the emulator leaks the model's regex into a user-facing message where AWS points at the documentation.
Fix: the refusal wording in the validation path for services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/src/ops/update_resolver.rs — emit the AppSync-worded BadRequestException for a pattern violation on fieldName rather than the generic constraint-violation renderer.
Traces: appsync-update-resolver-field-name-grammar#task#6 (cluster also covers task#7).

The open issue "AppSync type and data-source operations validate the wrong things" (20261210T040538Z) covers type/data-source label and enum validation and does not carry this step's replay key; the open stub issue 20261110T215409Z-appsync-updateresolver-stub.md covers UpdateResolver answering 501 while scaffolded, which is not what these steps hit (the handler answers 400).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, UpdateResolver (appsync-update-resolver-field-name-grammar#task#6, cluster of 2 steps): status 400 as expected, but $.message = "1 validation error detected: Value '7signal' at 'fieldName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[_A-Za-z][_0-9A-Za-z]*$" where the recording has 'The field name name is invalid. Please refer to the documentation for more details.'
Model: UpdateResolver.fieldName -> ResourceName @length(1,65536) @pattern ^[_A-Za-z][_0-9A-Za-z]*$; operation models BadRequestException (400).

## Steps to Reproduce
1. Boot the emulator and replay fixture appsync-update-resolver-field-name-grammar.
2. At step task#6 UpdateResolver is called with a fieldName that violates ^[_A-Za-z][_0-9A-Za-z]*$ (a digit-leading name).
3. Observe HTTP 400 whose message is the generic '1 validation error detected: ... failed to satisfy constraint ...' text instead of 'The field name name is invalid. Please refer to the documentation for more details.' (step task#7 shows the same divergence).
