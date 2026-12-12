Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.handler-progress-invalid-operation-status-rejected cloudformation.stackset-operation-results-two-filters-rejected
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation.handler-progress-invalid-operation-status-rejected|run#6|AssertionError|assert error.get("Message") == expected_message, f"expected message {expected_message!r}, got {error!r}"
Issue-Key: cloudformation.stackset-operation-results-two-filters-rejected|run#17|AssertionError|assert (code, masked) == (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 12692c06ef0fa50321a50f93f8ac8ab8060a7be7

# cloudformation: 2 net-new causes — RecordHandlerProgress resolves the BearerToken before validating OperationStatus, and the ListStackSetOperationResults filter-count refusal renders the offending value as '2 items'

> _Note: this issue was identified against the code base at commit `12692c06ef0fa50321a50f93f8ac8ab8060a7be7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecordHandlerProgress

## Description
Two independent net-new causes, both in the refusal CloudFormation returns for a malformed request. Neither is a reopen: RecordHandlerProgress is implemented (the resolved 20261025T015306Z-cloudformation-recordhandlerprogress-stub.md replaced its 501 scaffold) and both calls are refused with the error code AWS uses — what diverges is which constraint is checked first, and how the offending value is rendered in the message.

Cause 1 of 2: RecordHandlerProgress validates the BearerToken before the OperationStatus / CurrentOperationStatus enum, so an out-of-enum status is reported as an invalid bearer token.
AWS: Smithy — RecordHandlerProgress input requires BearerToken (ClientToken, length 1–128) and OperationStatus (enum OperationStatus), with optional CurrentOperationStatus (same enum); its modelled errors are InvalidStateTransitionException and OperationStatusCheckFailedException. Enum violations are not modelled errors: they are the query protocol's own input validation, which AWS applies before the request is dispatched to the operation, and therefore before the bearer token is looked up. Recorded behavior: HTTP 400, error type Sender, code `ValidationError`, message `1 validation error detected: Value 'BOGUS_STATUS' at 'operationStatus' failed to satisfy constraint: Member must satisfy enum value set: [CANCEL_IN_PROGRESS, SUCCESS, IN_PROGRESS, PENDING, FAILED, CANCEL_COMPLETE]`, and the same message with `'currentOperationStatus'` when only CurrentOperationStatus is out of enum. The fixed text is `1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<the enum's values>]`; the variable parts are the rejected value and the member name taken from the request (the token in the request never appears). Note the recorded enum value set is wider than this repo's model, which lists only PENDING, IN_PROGRESS, SUCCESS, FAILED — the recorded set, including CANCEL_IN_PROGRESS and CANCEL_COMPLETE, is what the message must carry.
Emulator: the same call is refused with code `ValidationError` but message `BearerToken '<token>' is invalid` (type Sender) — i.e. the handler resolved the (never-issued) bearer token first and never reached the enum check, so the enum refusal is unreachable for any caller that does not already hold a live token.
Why: a resource provider that sends a malformed status is told its token is wrong instead of that its status value is outside the enum, so it retries or re-registers instead of fixing the field; and a client that parses the message to learn which member failed finds a token value, not a member name. The token also leaks into a message AWS never puts it in.
Fix: the RecordHandlerProgress handler's validation order in the cloudformation service — apply the OperationStatus / CurrentOperationStatus enum validation (and emit the `1 validation error detected: …enum value set…` message naming the wire member `operationStatus` / `currentOperationStatus`) before resolving the BearerToken.
Traces: cloudformation.handler-progress-invalid-operation-status-rejected

Cause 2 of 2: the ListStackSetOperationResults filter-count refusal renders the rejected list as the count `'2 items'` instead of the list of filter elements.
AWS: Smithy — ListStackSetOperationResults input member `Filters` targets OperationResultFilters with @length min 0 max 1, so two filters violate the member's length constraint. Recorded behavior: HTTP 400, code `ValidationError`, message `1 validation error detected: Value '[com.amazonaws.maestro.service.v20160713.OperationResultFilter@<hash>, com.amazonaws.maestro.service.v20160713.OperationResultFilter@<hash>]' at 'filters' failed to satisfy constraint: Member must have length less than or equal to 1` — the offending value is rendered as the service's own list of OperationResultFilter elements, one `com.amazonaws.maestro.service.v20160713.OperationResultFilter@<hash>` per submitted filter, comma-and-space separated inside square brackets. The per-element hash is a per-call object identity and is not part of the requirement; the element class name, one element per submitted filter, and the surrounding fixed text are.
Emulator: the code and the constraint clause are right, but the value is rendered as `'2 items'`: `1 validation error detected: Value '2 items' at 'filters' failed to satisfy constraint: Member must have length less than or equal to 1`.
Why: this is the generic rendering the emulator uses for a list-length violation, so any client (or operator reading a log) that expects AWS's message — including anything that counts elements in the rendered list to learn how many filters it sent — sees text AWS does not produce for this operation.
Fix: the query-protocol validation message serializer for list members in the cloudformation service — render a rejected list as its element identities rather than as an `<n> items` summary, for ListStackSetOperationResults.Filters and the other length-constrained list members.
Traces: cloudformation.stackset-operation-results-two-filters-rejected

## Evidence
Cause 1 — cloudformation.handler-progress-invalid-operation-status-rejected:
  assert error.get("Message") == expected_message
  AssertionError: expected message "1 validation error detected: Value 'BOGUS_STATUS' at 'operationStatus' failed to satisfy constraint: Member must satisfy enum value set: [CANCEL_IN_PROGRESS, SUCCESS, IN_PROGRESS, PENDING, FAILED, CANCEL_COMPLETE]", got {'Type': 'Sender', 'Code': 'ValidationError', 'Message': "BearerToken 'ff8850de-727e-4b69-9590-9de81238b566' is invalid"}
The code (ValidationError) and type (Sender) match; the message does not. The UUID shown is this run's freshly generated token and is not part of any requirement — the point is that AWS's message for this request names the member `operationStatus`, the rejected value `BOGUS_STATUS` and the enum value set, and mentions no token at all. The second half of the check (OperationStatus=SUCCESS with CurrentOperationStatus='BOGUS_STATUS', expecting the same message at `currentOperationStatus`) is blocked by the same ordering.

Cause 2 — cloudformation.stackset-operation-results-two-filters-rejected:
  AssertionError: two filters were refused with ('ValidationError', "1 validation error detected: Value '2 items' at 'filters' failed to satisfy constraint: Member must have length less than or equal to 1")
Expected ('ValidationError', "1 validation error detected: Value '[com.amazonaws.maestro.service.v20160713.OperationResultFilter@<id>, com.amazonaws.maestro.service.v20160713.OperationResultFilter@<id>]' at 'filters' failed to satisfy constraint: Member must have length less than or equal to 1") after masking the per-call element hashes. Everything else in the check passes: the stack set is created, DetectStackSetDrift on an instance-less stack set reaches SUCCEEDED, a single OPERATION_RESULT_STATUS filter is accepted and lists no summaries, and the operation history reads [(op id, 'DETECT_DRIFT', 'SUCCEEDED')].

## Steps to Reproduce
Cause 1:
1. Call RecordHandlerProgress(BearerToken=<any fresh UUID that was never issued>, OperationStatus='BOGUS_STATUS').
2. AWS answers HTTP 400 ValidationError with "1 validation error detected: Value 'BOGUS_STATUS' at 'operationStatus' failed to satisfy constraint: Member must satisfy enum value set: [CANCEL_IN_PROGRESS, SUCCESS, IN_PROGRESS, PENDING, FAILED, CANCEL_COMPLETE]"; the emulator answers ValidationError "BearerToken '<token>' is invalid".
3. Repeat with OperationStatus='SUCCESS' and CurrentOperationStatus='BOGUS_STATUS': AWS returns the same message with the member rendered as 'currentOperationStatus'.

Cause 2:
1. CreateStackSet(PermissionModel='SELF_MANAGED') with any minimal template, then DetectStackSetDrift(StackSetName, OperationId=<uuid>) and poll DescribeStackSetOperation until SUCCEEDED.
2. ListStackSetOperationResults(StackSetName, OperationId, Filters=[{'Name': 'OPERATION_RESULT_STATUS', 'Values': 'SUCCEEDED'}]) — accepted, Summaries == [].
3. Call it again with two filters, e.g. that one plus {'Name': 'OPERATION_RESULT_STATUS', 'Values': 'FAILED'}, and read the error message: AWS renders the rejected value as the bracketed list of com.amazonaws.maestro.service.v20160713.OperationResultFilter@<hash> elements; the emulator renders it as '2 items'.
