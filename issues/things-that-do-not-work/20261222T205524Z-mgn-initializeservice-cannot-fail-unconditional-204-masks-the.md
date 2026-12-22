Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-account-bootstrap
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-account-bootstrap
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|InitializeService|4xx->2xx|$headers.content-length
Issue-Related: 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: c793a15818dc8166c6caef90b0d98e9d35102cff

# mgn InitializeService cannot fail: unconditional 204 masks the modeled 400 ValidationException

> _Note: this issue was identified against the code base at commit `c793a15818dc8166c6caef90b0d98e9d35102cff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitializeService

## Description
Cause 1 of 1: mgn InitializeService has no failure path in the emulator — it answers the modeled success code unconditionally, so the operation's modeled client-error outcome can never be produced, and the error response's framing headers (x-amzn-errortype, Content-Length) are never emitted. Fixture mgn-account-bootstrap, step task#1.

AWS: Smithy (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json, com.amazonaws.mgn#ApplicationMigrationService) models InitializeService with http {method: POST, uri: /InitializeService, code: 204} and errors AccessDeniedException (httpError 403) and ValidationException (httpError 400). com.amazonaws.mgn#ValidationException is a client error (httpError 400) with members message, code, reason -> ValidationExceptionReason (values unknownOperation|cannotParse|fieldValidationFailed|other) and fieldList. When account initialization cannot complete its service-linked-role / instance-profile setup, AWS answers the awsJson error form, not the 204 success form: HTTP 400, response header x-amzn-errortype: ValidationException, a Content-Length header sized to the serialized error body, and a body carrying __type com.amazon.mgn#ValidationException plus reason and message. The recorded response for this step is HTTP 400, x-amzn-errortype: ValidationException, content-length 123, body {"__type": "com.amazon.mgn#ValidationException", "reason": "OTHER", "message": "Failed to create SLR or instance profiles"}. Message rule: the fixed text of this error class is "Failed to create SLR or instance profiles" — it names the resource classes the initialization step creates (the service-linked role and the instance profiles) and carries no variable part; the reason member is the enum value for the non-specific class (recorded as OTHER), and Content-Length is a computed value derived from the serialized body, never a literal (the recorded 123 is this body's size, not a requirement).

Emulator: the request is answered HTTP 204 with an empty body, with no x-amzn-errortype header and no content-length header. Replay detail verbatim: "status: expected 400, got 204"; "$: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})"; "$headers.content-length: missing (expected '123', got None)"; "$headers.x-amzn-errortype: missing (expected 'ValidationException', got None)". The handler therefore returns the operation's 204 success code on every call and the modeled failure branch is unreachable.

Why: a client bootstrapping an account through InitializeService is told initialization succeeded when the service-linked role and instance profiles were not created. SDKs decide success/failure from the HTTP status and the x-amzn-errortype header, so no exception is raised, ValidationException.reason never reaches the caller, no retry or remediation runs, and every later migration call is issued against an account that was never initialized. Clients that frame responses by Content-Length also get no length for the error body. This is a silent success, not a cosmetic header gap.

Fix: the mgn InitializeService handler and its error serializer. The handler must be able to conclude in failure, driven by the initialization state it actually attempts to establish, instead of returning the modeled 204 success code unconditionally; the error serializer must emit HTTP 400 with x-amzn-errortype: ValidationException, a Content-Length computed from the serialized body, and a body with __type com.amazon.mgn#ValidationException whose reason is a ValidationExceptionReason value and whose message is the fixed text for this error class (message/code/fieldList populated when known).

Related open issue: 20261022T132055Z-mgn-initializeservice-returns-204-success-instead-of-modeled.md describes the same 204-instead-of-400 handler gap but its recorded keys (mgn|InitializeService|4xx->2xx|$, |$headers.x-amzn-errortype, |status) do not cover this cluster's key (service=mgn|InitializeService|status=400->204|keys=$,$headers.content-length,$headers.x-amzn-errortype,status) — the replay reports this cluster as unowned, and the missing Content-Length on the error response is not covered there. It does not close this finding.

Traces: fixture mgn-account-bootstrap, step task#1 (the only member of this cluster).

## Evidence
Fixture mgn-account-bootstrap, step task#1, operation InitializeService, service mgn, verdict mismatch.

Expected (recorded AWS response):
  HTTP 400
  x-amzn-errortype: ValidationException
  content-length: <size of the serialized error body> (recorded 123)
  body: {"__type": "com.amazon.mgn#ValidationException", "reason": "OTHER", "message": "Failed to create SLR or instance profiles"}

Actual (emulator):
  HTTP 204
  no x-amzn-errortype header
  no content-length header
  empty body ({})

Replay detail verbatim:
  status: expected 400, got 204
  $: empty_body (expected {'message': 'Failed to create SLR or instance profiles', 'reason': 'OTHER', '__type': 'com.amazon.mgn#ValidationException'}, got {})
  $headers.content-length: missing (expected '123', got None)
  $headers.x-amzn-errortype: missing (expected 'ValidationException', got None)

Model support (smithy_query on com-amazonaws-mgn-applicationmigrationservice.json):
  InitializeService: http {POST /InitializeService, code 204}; errors [AccessDeniedException httpError 403, ValidationException httpError 400]
  ValidationException: client error, httpError 400, members message/code/reason/fieldList; reason -> ValidationExceptionReason [unknownOperation, cannotParse, fieldValidationFailed, other]

Fixed vs variable parts of the message: "Failed to create SLR or instance profiles" is entirely fixed text for this error class; no part is drawn from the request or from emulator state. The reason value (OTHER) is the enum member, and content-length is computed from the body.

## Steps to Reproduce
1. git_clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), or replay fixture mgn-account-bootstrap alone.
3. Observe step task#1: POST /InitializeService against the mgn endpoint.
4. The emulator answers HTTP 204, empty body, with neither x-amzn-errortype nor content-length. The recorded AWS response for the same step is HTTP 400 with x-amzn-errortype: ValidationException, a Content-Length for the error body, and a com.amazon.mgn#ValidationException body with reason OTHER and message "Failed to create SLR or instance profiles".
5. After the fix, re-replay mgn-account-bootstrap#task#1 and confirm the 400 / ValidationException path (status, errortype header, Content-Length and body shape) is produced.
