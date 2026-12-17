Issue-Source: trace-sweep-divergence
Issue-Trace: transfer-create-connector-role-arns-breaking-pattern-rejected
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transfer-create-connector-role-arns-breaking-pattern-rejected update-connector-id-and-access-role-patterns transfer-create-connector-url-and-access-role-above-maximum-rejected
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer|CreateConnector|4xx->4xx|$.__type
Issue-Key: transfer|CreateConnector|4xx->4xx|$.message
Issue-Key: transfer|UpdateConnector|4xx->4xx|$.__type
Issue-Key: transfer|UpdateConnector|4xx->4xx|$.message
Issue-Key: transfer|CreateConnector|4xx->4xx|$.Message
Issue-Key: transfer|CreateConnector|4xx->2xx|$.Message
Issue-Key: transfer|CreateConnector|4xx->2xx|$.__type
Issue-Key: transfer|CreateConnector|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.transfer#TransferService
Issue-Commit: e2340b522d52ec248df99f027c0cb52c793289aa

# Transfer connector AccessRole validation uses the wrong exception and skips the length bound

> _Note: this issue was identified against the code base at commit `e2340b522d52ec248df99f027c0cb52c793289aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnector

## Description
CreateConnector and UpdateConnector share an AccessRole validator. AWS splits AccessRole failures into two error classes — a @pattern failure is a front-end ValidationException carrying the standard 'N validation error detected' message, while a semantic ARN failure is a service-level InvalidRequestException carrying 'Invalid AccessRole ARN' — and the emulator has them exactly swapped, then stops validating altogether past a certain length. 4 causes, one shared component.

Smithy: CreateConnector.AccessRole -> shape Role, @required, @length min 20 max 2048, @pattern ^arn:.*role/\\S+$; UpdateConnector.AccessRole -> the same Role shape (optional). Both bind InvalidRequestException (client, httpError 400); neither models ValidationException, which is the protocol-level front-end error.

Message rule for the pattern class: AWS answers HTTP 400 with __type 'ValidationException' and a `message` (lower-case member) of the form "<N> validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Its fixed text is '<N> validation error detected: Value at ', "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; the variable parts are the count N, the wire member name ('accessRole'), and the pattern AWS enforces for that member, here arn:[a-z-]+:iam::[0-9]{12}:role[:/]\\S+. Message rule for the semantic class: HTTP 400, __type 'InvalidRequestException', Message (upper-case member) 'Invalid AccessRole ARN' — entirely fixed text.

Cause 1 of 4: CreateConnector with an AccessRole that breaks the IAM role ARN pattern.
  AWS: HTTP 400, __type 'ValidationException', message "1 validation error detected: Value at 'accessRole' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[a-z-]+:iam::[0-9]{12}:role[:/]\\S+".
  Emulator: HTTP 400 with __type 'InvalidRequestException' and Message 'Invalid AccessRole ARN' — the other class's code and wording.
  Why: the client dispatches on __type and on the member name inside the message. It is told a service-level request error rather than a parameter-validation error, and the message names no member, so it cannot point at accessRole or report the pattern it must satisfy; retry/validation logic keyed on ValidationException never fires.
  Fix: the shared AccessRole validation for the connector operations — which exception class each failure mode raises, and the message template.
  Traces: transfer-create-connector-role-arns-breaking-pattern-rejected#task#4 (cluster also covers #task#5).

Cause 2 of 4: UpdateConnector with the same kind of AccessRole, same swap.
  AWS: HTTP 400, __type 'ValidationException', message with the same template and the same 'accessRole' member and pattern.
  Emulator: HTTP 400, __type 'InvalidRequestException', Message 'Invalid AccessRole ARN'.
  Why/Fix: as cause 1 — confirms the defect is in the shared validator, not in one handler.
  Traces: update-connector-id-and-access-role-patterns#task#3.

Cause 3 of 4: CreateConnector with an over-length AccessRole raises the wrong class in the other direction.
  AWS: HTTP 400, __type 'InvalidRequestException', Message 'Invalid AccessRole ARN'.
  Emulator: HTTP 400 with __type 'ValidationException' and no Message member at all.
  Why: the mirror image of cause 1 — the client sees an unmodelled error code for this operation and no message, so it has nothing to surface and may classify it as an SDK/protocol fault.
  Fix: same shared validation.
  Traces: transfer-create-connector-url-and-access-role-above-maximum-rejected#task#5.

Cause 4 of 4: CreateConnector accepts an AccessRole past the @length max 2048 bound.
  AWS: HTTP 400, __type 'InvalidRequestException', Message 'Invalid AccessRole ARN'.
  Emulator: HTTP 200 — the connector is created with an AccessRole AWS would never accept.
  Why: a rejection becomes a success and leaves state the real service cannot hold. Every later call that resolves the connector's access role operates on a value that is not a role ARN, so the divergence outlives the request.
  Fix: same shared validation — the length bound must be enforced before the connector is created.
  Traces: transfer-create-connector-url-and-access-role-above-maximum-rejected#task#6.

## Evidence
Cause 1 (representative): status 400 both sides; $.__type expected 'ValidationException', got 'InvalidRequestException'; $.message expected "1 validation error detected: Value at 'accessRole' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[a-z-]+:iam::[0-9]{12}:role[:/]\\S+", got 'Invalid AccessRole ARN'. Cause 2: identical expected/actual on UpdateConnector. Cause 3: $.__type expected 'InvalidRequestException', got 'ValidationException'; $.Message expected 'Invalid AccessRole ARN', got None. Cause 4: status expected 400, got 200; $.__type expected 'InvalidRequestException', got None; $.Message expected 'Invalid AccessRole ARN', got None.

## Steps to Reproduce
Replay fixtures transfer-create-connector-role-arns-breaking-pattern-rejected (task#4), update-connector-id-and-access-role-patterns (task#3) and transfer-create-connector-url-and-access-role-above-maximum-rejected (task#5, task#6). Each sends an AccessRole that breaks ^arn:.*role/\\S+$ or exceeds @length max 2048, and compares status, $.__type and $.message/$.Message against the recorded response.
