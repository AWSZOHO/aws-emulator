Issue-Source: trace-sweep-divergence
Issue-Trace: observabilityadmin-telemetry-pipeline-refresh-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: observabilityadmin-telemetry-pipeline-refresh-refusals
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin|StartTelemetryPipelineRefresh|4xx->4xx|$.message
Issue-Key: observabilityadmin|StartTelemetryPipelineRefresh|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: observabilityadmin|StartTelemetryPipelineRefresh|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: 7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d

# StartTelemetryPipelineRefresh admits an unauthorized request and answers 404 instead of 401 Unauthorized

> _Note: this issue was identified against the code base at commit `7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTelemetryPipelineRefresh

## Description
1 cause, on observabilityadmin. StartTelemetryPipelineRefresh is reached by a request whose credentials AWS does not accept: instead of the front-door authentication refusal, the emulator dispatches the handler, resolves the pipeline identifier against its own store and answers the resource verdict.
AWS: recorded behavior only — the Smithy model binds ObservabilityAdmin to authSchemes [sigv4] (protocol restJson1) and StartTelemetryPipelineRefresh models only AccessDeniedException (400), ConflictException (409), InternalServerException (500), ResourceNotFoundException (404), TooManyRequestsException (429) and ValidationException (400); there is NO modelled 401, so the recorded answer is the service front door's own rejection, taken ahead of any operation dispatch. The recording shows HTTP 401 with a JSON body whose lowercase `message` member carries the fixed text `Unauthorized` — no variable part at all: no name, id, limit or member name is interpolated — plus an `x-amzn-errortype` header the fixture asserts as present without asserting its value. Because authentication is decided before the identifier is resolved, whether the named pipeline exists is irrelevant to this answer.
Emulator: HTTP 404 with `x-amzn-errortype: ResourceNotFoundException` and body `message` = `Pipeline not found` — it ran the handler, looked the identifier up in its store, found nothing and reported the resource verdict (`status: expected 401, got 404`; `$.message: value_mismatch (expected 'Unauthorized', got 'Pipeline not found')`; `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`).
Why: a client cannot tell "my credentials were not accepted" from "that pipeline is gone". SDK credential-refresh and retry paths keyed on 401 never fire, and a caller refreshing a pipeline with bad credentials is told the pipeline does not exist — so a credential misconfiguration is read as a missing resource and the caller goes looking for a provisioning bug instead of fixing its signature.
Fix: the shared request-authentication stage of the centralized request walk (the server runtime's sigv4 verification), not StartTelemetryPipelineRefresh's handler — the handler's behavior is correct for an authenticated caller and must simply not be reached.
Traces: observabilityadmin-telemetry-pipeline-refresh-refusals#task#1.

The open issue 20261105T122721Z-observabilityadmin-telemetry-pipeline-writes-admit-unauthorized-requests-instead-of.md records the same root cause for DeleteTelemetryPipeline and UpdateTelemetryPipeline and owns those two replay keys, but it does not carry this fixture/step, so this refresh step is filed separately and will be replayed on its own; a fix to the shared authentication stage is expected to close both.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 67.5%, 27 mismatched steps, 14 divergence clusters).

observabilityadmin-telemetry-pipeline-refresh-refusals#task#1, StartTelemetryPipelineRefresh:
  status: expected 401, got 404
  $.message: value_mismatch (expected 'Unauthorized', got 'Pipeline not found')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  divergence_key: service=observabilityadmin|StartTelemetryPipelineRefresh|status=401->404|keys=$.message,$headers.x-amzn-errortype,status
  owned_by: (none)

Model evidence (smithy_query on services/service-com-amazonaws-observabilityadmin-observabilityadmin/smithy-model/com-amazonaws-observabilityadmin-observabilityadmin.json):
  StartTelemetryPipelineRefresh: input PipelineIdentifier (required, len 1..512); errors AccessDeniedException 400, ConflictException 409, InternalServerException 500, ResourceNotFoundException 404, TooManyRequestsException 429, ValidationException 400 — no 401; http POST /StartTelemetryPipelineRefresh, success 200

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture observabilityadmin-telemetry-pipeline-refresh-refusals and stop at step task#1 — a StartTelemetryPipelineRefresh carrying credentials AWS does not accept.
3. The emulator answers HTTP 404 with x-amzn-errortype: ResourceNotFoundException and body {"message": "Pipeline not found"}; the recording has HTTP 401 with {"message": "Unauthorized"} and an x-amzn-errortype header whose value the fixture does not assert.
4. Compare status, the body's lowercase `message` member and the x-amzn-errortype header against the recorded response.
