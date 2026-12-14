Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-application-role-update-lifecycle
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-application-role-update-lifecycle
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|UpdateApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 4e5729de3e06e0c3d9b20b322c7b31a93696c61d

# UpdateApplication 400 refusal carries the wrong x-amzn-errortype error class

> _Note: this issue was identified against the code base at commit `4e5729de3e06e0c3d9b20b322c7b31a93696c61d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApplication

## Description
Cause 1 of 1: the 400 refusal UpdateApplication answers at this step is classified as ValidationException, which is not the error class the recorded AWS response carries on its x-amzn-errortype header.

AWS: recorded behavior only. UpdateApplication declares no errors of its own (Smithy: UpdateApplication errors = [], input applicationId @required, roleArn, defaultKmsKeyId — none of the three targets carries a @pattern or @length constraint: Smithy shapes ApplicationId/RoleArn/DefaultKmsKeyId are bare strings), so the error class a refusal carries is knowable only from the recording. The recorded response for this request is HTTP 400, and the fixture asserts its x-amzn-errortype by SHAPE rather than by a literal value ('<shaped-not-asserted>'); the emulator's literal 'ValidationException' does not satisfy that shape, so the recorded 400 is NOT a ValidationException. The requirement is the error class (and therefore the x-amzn-errortype header value and the body's error code) that AWS attaches to this refusal, with the HTTP status 400 it already matches. Hypothesis: of the service's modeled client errors (Smithy: ValidationException httpError 400, ResourceNotFoundException 404, ConflictException 409, AccessDeniedException 403, ServiceQuotaExceededException 402, ThrottlingException 429, InternalServerException 500) ValidationException is the only 400, so a recorded 400 that is not a ValidationException is a refusal raised outside that modeled set — i.e. by the request-handling/serialization layer in front of the operation rather than by the operation's own input validation.

Emulator: answers HTTP 400 with x-amzn-errortype: ValidationException. The handler reaches that classification unconditionally for any applicationId outside a grammar the emulator itself invents: services/service-com-amazonaws-securityagent-securityagent/src/ops/update_application.rs runs crate::state::application_id_violation(&input.application_id) ahead of the store lookup and maps the violation to ValidationException with the message template 'Application ID must follow pattern 'app-<UUID>' or 'papp-<UUID>', got: <value>' (fixed text plus the caller's own value from the request) and fieldList omitted. Every other refusal path of the operation is 404 ResourceNotFoundException ('Application not found: <applicationId>') or 500 InternalServerException, so ValidationException is the only 400 it can produce and it is produced for this request.

Why: an SDK dispatches an error to a modeled exception class off x-amzn-errortype. A client that catches the error class AWS raises for this request never sees it — it receives ValidationException instead, so retry/branch logic keyed on the real error class (and any code inspecting the error code in the body) takes the wrong path even though the HTTP status happens to agree. A client that keys only on the status sees no difference, which is why this surfaces as a silently wrong exception type rather than an outright failure.

Fix: UpdateApplication's error classification — the refusal path in the operation's handler (services/service-com-amazonaws-securityagent-securityagent/src/ops/update_application.rs) together with the error channel it serializes through (crate::scaffolded / the shared error serializer that writes x-amzn-errortype). The invented syntactic applicationId pre-check in crate::state::application_id_violation is what forces this request into ValidationException; the request must be refused with the error class the recording carries, and the header and body error code must name that class.

Traces: securityagent-application-role-update-lifecycle#task#8 (UpdateApplication, expected 400 / actual 400, $headers.x-amzn-errortype shape_mismatch). No other open securityagent issue carries this step: the open issues for this service cover VerifyTargetDomain staying PENDING, CreateAgentSpace awsResources companion lists, paraphrased ListSecurityRequirements descriptions, the CloudFormation resource types, and four unimplemented-operation stubs.

## Evidence
Replay of fixture securityagent-application-role-update-lifecycle, step task#8 (operation UpdateApplication, service securityagent), verdict mismatch:

  expected_status: 400
  actual_status:   400
  detail: $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')

Expected: the 400 response carries the x-amzn-errortype (and body error code) of the error class AWS raises for this request, which the fixture asserts by shape and which 'ValidationException' does not satisfy.
Actual: HTTP 400 with x-amzn-errortype: ValidationException, produced by the applicationId grammar pre-check in update_application.rs (message template: fixed text "Application ID must follow pattern 'app-<UUID>' or 'papp-<UUID>', got: " followed by the applicationId value taken from the request; no fieldList).
Model cross-check (smithy_query, services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json): UpdateApplication errors = []; ValidationException is the service's only 400 client error; ApplicationId/RoleArn/DefaultKmsKeyId carry no constraint traits, so no modeled constraint produces this refusal.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay wire fixture securityagent-application-role-update-lifecycle.
2. Let the fixture reach step task#8, the UpdateApplication call that the recording answers with HTTP 400.
3. Inspect the response's x-amzn-errortype header (and the error code in the JSON body).
4. Observed: 400 with x-amzn-errortype: ValidationException. Expected: 400 carrying the error class the recorded response carries, which is not ValidationException.
