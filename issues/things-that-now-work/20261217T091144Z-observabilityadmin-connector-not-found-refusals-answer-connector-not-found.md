Issue-Source: trace-sweep-divergence
Issue-Trace: observabilityadmin-connector-delete-unknown-identifier
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: observabilityadmin-connector-delete-unknown-identifier observabilityadmin-connector-get-unknown-identifier observabilityadmin-connector-telemetry-manifest-read-unknown-identifier observabilityadmin-connector-telemetry-manifest-write-unknown-identifier observabilityadmin-connector-telemetry-setup-refusals observabilityadmin-list-resources-by-connector-refusals
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin|DeleteConnector|4xx->4xx|$.Message
Issue-Key: observabilityadmin|GetConnector|4xx->4xx|$.Message
Issue-Key: observabilityadmin|GetConnectorTelemetryManifest|4xx->4xx|$.Message
Issue-Key: observabilityadmin|PutConnectorTelemetryManifest|4xx->4xx|$.Message
Issue-Key: observabilityadmin|GetConnectorTelemetrySetup|4xx->4xx|$.Message
Issue-Key: observabilityadmin|ListResourcesByConnector|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: 7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d

# Connector not-found refusals answer 'Connector not found' instead of AWS's 'The specified connector does not exist.'

> _Note: this issue was identified against the code base at commit `7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConnector

## Description
Every ObservabilityAdmin operation that resolves a `ConnectorIdentifier` answers an identifier no connector record answers with the right status (404) and the right error type (ResourceNotFoundException) but the WRONG message text: the emulator emits its own internal sentence `Connector not found` where AWS emits the fixed sentence `The specified connector does not exist.` (note the trailing period). All six recorded connector reads/writes that name an unknown connector diverge on exactly this, on six different operations. 6 causes, all on observabilityadmin.

Cause 1 of 6 — DeleteConnector. Fixture observabilityadmin-connector-delete-unknown-identifier, step task#1.
AWS: Smithy: DeleteConnector models ResourceNotFoundException (httpError 404, member `Message` targeting String, serialized as `Message` — no jsonName override), doc "The specified resource (such as a telemetry rule) could not be found."; the model does not state the message text, so recorded behavior only for the text itself. The recording shows HTTP 404 with `Message` = `The specified connector does not exist.` — this is entirely FIXED text: no part of it is drawn from the request or from state (the identifier the caller passed is reported separately, in the modelled `ResourceId` member, not interpolated into the sentence).
Emulator: HTTP 404 with `Message` = `Connector not found` — a different sentence and no terminating period (`$.Message: value_mismatch (expected 'The specified connector does not exist.', got 'Connector not found')`).
Why: a client that surfaces or matches on the service's own refusal text (log scrapers, user-facing error surfaces, tests asserting the documented refusal) sees text AWS never emits, so an assertion that passes against AWS fails here and a message shown to an operator is not the one AWS would have shown.
Fix: the connector state module's shared not-found message constant, not each handler — every connector operation already routes through one constant, so the correction belongs there and lands on all six causes at once.
Traces: observabilityadmin-connector-delete-unknown-identifier#task#1.

Cause 2 of 6 — GetConnector. Fixture observabilityadmin-connector-get-unknown-identifier, step task#1.
AWS: Smithy: GetConnector errors include ResourceNotFoundException (404); recorded behavior only for the text — HTTP 404, `Message` the same fixed sentence `The specified connector does not exist.`, with no variable part.
Emulator: HTTP 404 with `Message` = `Connector not found` (`$.Message: value_mismatch`).
Why: same as cause 1 — the read path is the one most clients exercise first, so the wrong sentence is what a caller sees on the most common refusal of this service.
Fix: same shared constant in the connector state module; GetConnector's handler already reads it rather than spelling the sentence itself.
Traces: observabilityadmin-connector-get-unknown-identifier#task#1.

Cause 3 of 6 — GetConnectorTelemetryManifest. Fixture observabilityadmin-connector-telemetry-manifest-read-unknown-identifier, step task#1.
AWS: Smithy: GetConnectorTelemetryManifest errors include ResourceNotFoundException (404); recorded behavior only for the text — HTTP 404, `Message` = `The specified connector does not exist.`, fixed text. Note AWS distinguishes this refusal (the CONNECTOR does not exist) from the refusal for a connector that exists but carries no manifest; only the former is at issue here.
Emulator: HTTP 404 with `Message` = `Connector not found`.
Why: the two manifest refusals are meant to be distinguishable by their sentence; emitting a non-AWS sentence for the connector case blurs that distinction for any caller keying on the text.
Fix: same shared constant.
Traces: observabilityadmin-connector-telemetry-manifest-read-unknown-identifier#task#1.

Cause 4 of 6 — PutConnectorTelemetryManifest. Fixture observabilityadmin-connector-telemetry-manifest-write-unknown-identifier, step task#1.
AWS: Smithy: PutConnectorTelemetryManifest errors include ResourceNotFoundException (404); recorded behavior only for the text — HTTP 404, `Message` = `The specified connector does not exist.`, fixed text.
Emulator: HTTP 404 with `Message` = `Connector not found`.
Why: same as cause 1, on a write path where a caller distinguishing "wrong connector" from "version conflict" relies on the refusal text.
Fix: same shared constant.
Traces: observabilityadmin-connector-telemetry-manifest-write-unknown-identifier#task#1.

Cause 5 of 6 — GetConnectorTelemetrySetup. Fixture observabilityadmin-connector-telemetry-setup-refusals, step task#1.
AWS: Smithy: GetConnectorTelemetrySetup errors include ResourceNotFoundException (404); recorded behavior only for the text — HTTP 404, `Message` = `The specified connector does not exist.`, fixed text.
Emulator: HTTP 404 with `Message` = `Connector not found`.
Why: same as cause 1.
Fix: same shared constant.
Traces: observabilityadmin-connector-telemetry-setup-refusals#task#1.

Cause 6 of 6 — ListResourcesByConnector. Fixture observabilityadmin-list-resources-by-connector-refusals, step task#1.
AWS: Smithy: ListResourcesByConnector errors include ResourceNotFoundException (404); recorded behavior only for the text — HTTP 404, `Message` = `The specified connector does not exist.`, fixed text.
Emulator: HTTP 404 with `Message` = `Connector not found`.
Why: same as cause 1.
Fix: same shared constant.
Traces: observabilityadmin-list-resources-by-connector-refusals#task#1.

Not covered by either open observabilityadmin-related issue: 20261105T122721Z-observabilityadmin-telemetry-pipeline-writes-admit-unauthorized-requests-instead-of.md is about the authentication refusal on telemetry-pipeline writes, and 20261209T124555Z-cloudformation-observabilityadmin-... is about a CloudFormation resource type. Neither touches the connector not-found sentence.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 67.5%, 27 mismatched steps, 14 divergence clusters). Each cause reports status 404 expected and 404 actual — only the body's `Message` member diverges:

Cause 1 — observabilityadmin-connector-delete-unknown-identifier#task#1, DeleteConnector:
  $.Message: value_mismatch (expected 'The specified connector does not exist.', got 'Connector not found')
  divergence_key: service=observabilityadmin|DeleteConnector|status=404->404|keys=$.Message

Cause 2 — observabilityadmin-connector-get-unknown-identifier#task#1, GetConnector:
  $.Message: value_mismatch (expected 'The specified connector does not exist.', got 'Connector not found')
  divergence_key: service=observabilityadmin|GetConnector|status=404->404|keys=$.Message

Cause 3 — observabilityadmin-connector-telemetry-manifest-read-unknown-identifier#task#1, GetConnectorTelemetryManifest:
  $.Message: value_mismatch (expected 'The specified connector does not exist.', got 'Connector not found')
  divergence_key: service=observabilityadmin|GetConnectorTelemetryManifest|status=404->404|keys=$.Message

Cause 4 — observabilityadmin-connector-telemetry-manifest-write-unknown-identifier#task#1, PutConnectorTelemetryManifest:
  $.Message: value_mismatch (expected 'The specified connector does not exist.', got 'Connector not found')
  divergence_key: service=observabilityadmin|PutConnectorTelemetryManifest|status=404->404|keys=$.Message

Cause 5 — observabilityadmin-connector-telemetry-setup-refusals#task#1, GetConnectorTelemetrySetup:
  $.Message: value_mismatch (expected 'The specified connector does not exist.', got 'Connector not found')
  divergence_key: service=observabilityadmin|GetConnectorTelemetrySetup|status=404->404|keys=$.Message

Cause 6 — observabilityadmin-list-resources-by-connector-refusals#task#1, ListResourcesByConnector:
  $.Message: value_mismatch (expected 'The specified connector does not exist.', got 'Connector not found')
  divergence_key: service=observabilityadmin|ListResourcesByConnector|status=404->404|keys=$.Message

Model evidence (smithy_query on services/service-com-amazonaws-observabilityadmin-observabilityadmin/smithy-model/com-amazonaws-observabilityadmin-observabilityadmin.json):
  ResourceNotFoundException: structure, errorKind client, httpError 404, members Message (String), ResourceId ("The identifier of the resource which could not be found."), ResourceType
  DeleteConnector / GetConnector / GetConnectorTelemetryManifest / PutConnectorTelemetryManifest / GetConnectorTelemetrySetup / ListResourcesByConnector all declare ResourceNotFoundException 404

Code evidence: services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/state/connectors.rs:57 defines `CONNECTOR_NOT_FOUND_MESSAGE = "Connector not found"`; src/ops/get_connector.rs:167-179 returns ResourceNotFoundException with that constant as `message` (plus `resource_id` = the caller's identifier and `resource_type` = "Connector"), and the other five handlers refuse the same way through the same constant.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture observabilityadmin-connector-delete-unknown-identifier step task#1 (DeleteConnector with a ConnectorIdentifier no record answers): the emulator answers 404 with body member `Message` = "Connector not found" where the recording has "The specified connector does not exist.".
3. Repeat for observabilityadmin-connector-get-unknown-identifier#task#1, observabilityadmin-connector-telemetry-manifest-read-unknown-identifier#task#1, observabilityadmin-connector-telemetry-manifest-write-unknown-identifier#task#1, observabilityadmin-connector-telemetry-setup-refusals#task#1 and observabilityadmin-list-resources-by-connector-refusals#task#1 — each answers the same non-AWS sentence.
4. Compare only the JSON body's `Message` member against the recorded response; status (404) and x-amzn-errortype (ResourceNotFoundException) already match.
