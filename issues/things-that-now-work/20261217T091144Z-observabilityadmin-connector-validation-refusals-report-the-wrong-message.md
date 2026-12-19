Issue-Source: trace-sweep-divergence
Issue-Trace: observabilityadmin-connector-create-without-credentials
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: observabilityadmin-connector-create-without-credentials observabilityadmin-connector-listing-page-bounds observabilityadmin-connector-telemetry-setup-refusals observabilityadmin-list-resources-by-connector-refusals
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin|CreateConnector|4xx->4xx|$.message
Issue-Key: observabilityadmin|CreateConnector|4xx->4xx|$.Message
Issue-Key: observabilityadmin|ListConnectors|4xx->4xx|$.message
Issue-Key: observabilityadmin|GetConnectorTelemetrySetup|4xx->4xx|$.message
Issue-Key: observabilityadmin|ListResourcesByConnector|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: 7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d

# ObservabilityAdmin connector validation refusals report the wrong message text, path and error count

> _Note: this issue was identified against the code base at commit `7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnector

## Description
Every recorded ObservabilityAdmin connector request that AWS refuses with an input-validation error is answered with the right status (400) but a body whose message does not match AWS's: the emulator interpolates the rejected VALUE into the framework sentence AWS renders without it, reports a shallower member PATH than AWS for a member nested inside the ConnectorConfiguration union, under-counts the detected errors, and in one case omits the service's own `Message` member altogether. 5 causes, all on observabilityadmin.

Cause 1 of 5 — CreateConnector reports one validation error at the wrong member path where AWS reports two. Fixture observabilityadmin-connector-create-without-credentials, step task#1.
AWS: Smithy: CreateConnector.ConnectorConfiguration is required and targets the union ConnectorConfiguration (doc "The configuration for connecting to a third-party cloud provider. Specify one provider."), whose only member is `Azure` -> AzureConnectorConfiguration, which requires BOTH `TenantIdentifier` and `ClientIdentifier` (each @length 36..36, pattern ^[0-9a-fA-F]{8}-...{12}$); the operation models ValidationException (httpError 400). The model does not state the sentence, so recorded behavior only for the text: HTTP 400 with the lowercase framework member `message` carrying "2 validation errors detected: Value at 'connectorConfiguration.azure.clientIdentifier' failed to satisfy constraint: Member must not be null; Value at 'connectorConfiguration.azure.tenantIdentifier' failed to satisfy constraint: Member must not be null". Fixed text: "<N> validation error(s) detected: ", "Value at '", "' failed to satisfy constraint: Member must not be null", clauses joined by "; " and ordered by member path. Variable parts taken from the request: the COUNT of failing members, and each failing member's FULL wire path from the operation input down through the union member (`connectorConfiguration.azure.<member>`). Crucially the clause for a null member carries NO value token — AWS writes "Value at '<path>'", not "Value null at '<path>'".
Emulator: HTTP 400 with `message` = "1 validation error detected: Value null at 'connectorConfiguration.tenantIdentifier' failed to satisfy constraint: Member must not be null" — one error instead of two (it stops at the first failing member instead of collecting every one), the literal token `null` spliced in after "Value", and a path missing the union-member segment `azure.`.
Why: a caller fixing its request is told only one member is missing and is pointed at a path (`connectorConfiguration.tenantIdentifier`) that does not exist in the request body, so it supplies that member, retries and is refused again for the member the emulator never named; SDK/CLI validation-error parsers that split the "N validation errors detected" preamble and the per-member paths read a different error set here than against AWS.
Fix: the centralized request walk's constraint-validation stage — both its message renderer (drop the value token for a null required member; emit the count of ALL violations, not one) and its path accumulator (push the union's wire member name while descending into a union variant). Nothing belongs in CreateConnector's handler.
Traces: observabilityadmin-connector-create-without-credentials#task#1, and the same cluster's observabilityadmin-connector-create-without-credentials#task#3.

Cause 2 of 5 — CreateConnector with no supported provider configuration answers 400 with no `Message` member at all. Fixture observabilityadmin-connector-create-without-credentials, step task#2.
AWS: Smithy: ConnectorConfiguration is a union with exactly one modelled member, `Azure`, documented "Specify one provider"; CreateConnector models ValidationException (400) whose member is capital-`M` `Message` (no jsonName). Recorded behavior only for the text: HTTP 400 with `Message` = "Exactly one supported provider configuration must be set." — wholly fixed text, nothing taken from the request. This is the service's OWN ValidationException (capital `Message`), distinct from the framework constraint report of cause 1 (lowercase `message`).
Emulator: HTTP 400 carrying no `Message` member (`$.Message: missing (expected 'Exactly one supported provider configuration must be set.', got None)`) — the request is refused somewhere that renders a differently-shaped body, and the service's own sentence is never produced: the handler has no provider check at all, it simply asks `configuration_provider(...)` for whatever variant deserialized.
Why: a caller that sent a configuration naming no supported provider gets a 400 with no readable reason — an SDK deserializing ValidationException finds `Message` absent and surfaces an empty error, so the one thing the caller needs (set exactly one provider) is lost, and any client branching on that sentence cannot branch at all.
Fix: CreateConnector's validation — reject a ConnectorConfiguration that sets no supported provider with the modelled ValidationException carrying that fixed sentence in `Message`, before the handler asks the configuration for its provider.
Traces: observabilityadmin-connector-create-without-credentials#task#2.

Cause 3 of 5 — ListConnectors maxResults above the modelled maximum names the rejected value in the message. Fixture observabilityadmin-connector-listing-page-bounds, step task#2.
AWS: Smithy: ListConnectors.MaxResults targets ListConnectorsMaxResults with @range min 1 max 100; the operation models ValidationException (400). Recorded behavior only for the text: HTTP 400 with lowercase `message` = "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100". Fixed text: the "<N> validation error(s) detected: ", "Value at '", "' failed to satisfy constraint: Member must have value less than or equal to "; variable parts: the failing member's wire name (`maxResults`) and the modelled bound (100). The rejected value itself is NOT in the sentence.
Emulator: HTTP 400 with `message` = "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — same shape with the rejected value spliced in as "Value '<value>' at".
Why: clients and test suites that compare this service's validation sentence verbatim diverge on every out-of-range page size; the extra quoted value also echoes caller input into a message AWS keeps value-free.
Fix: the same centralized constraint-validation message renderer as cause 1 — the range-violation clause must be emitted without the offending value.
Traces: observabilityadmin-connector-listing-page-bounds#task#2, with the same cluster's observabilityadmin-connector-listing-page-bounds#task#3 and #task#4.

Cause 4 of 5 — GetConnectorTelemetrySetup with an unmodelled Format names the rejected value in the enum message. Fixture observabilityadmin-connector-telemetry-setup-refusals, step task#2.
AWS: Smithy: GetConnectorTelemetrySetup.Format targets the enum SetupFormat whose only value is BICEP; the operation models ValidationException (400). Recorded behavior only for the text: HTTP 400 with `message` = "1 validation error detected: Value at 'format' failed to satisfy constraint: Member must satisfy enum value set: [BICEP]". Fixed text: the preamble, "Value at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]"; variable parts: the member's wire name (`format`) and the modelled value set, rendered in the model's order. No rejected value appears.
Emulator: HTTP 400 with `message` = "1 validation error detected: Value 'TERRAFORM' at 'format' failed to satisfy constraint: Member must satisfy enum value set: [BICEP]" — the caller's rejected enum token spliced in.
Why: same as cause 3, on the enum-violation clause: a caller matching the documented sentence sees text AWS never emits for any input.
Fix: same centralized renderer — the enum-violation clause must omit the offending value.
Traces: observabilityadmin-connector-telemetry-setup-refusals#task#2.

Cause 5 of 5 — ListResourcesByConnector maxResults below the modelled minimum names the rejected value in the message. Fixture observabilityadmin-list-resources-by-connector-refusals, step task#2.
AWS: Smithy: ListResourcesByConnector.MaxResults targets ListResourcesByConnectorMaxResults with @range min 1 max 1000; the operation models ValidationException (400). Recorded behavior only for the text: HTTP 400 with `message` = "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" — fixed preamble and clause, with the member's wire name and the modelled lower bound as its variable parts and no rejected value.
Emulator: HTTP 400 with `message` = "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Why: same as cause 3.
Fix: same centralized renderer (lower-bound clause).
Traces: observabilityadmin-list-resources-by-connector-refusals#task#2.

Not covered by the open observabilityadmin issue 20261105T122721Z-observabilityadmin-telemetry-pipeline-writes-admit-unauthorized-requests-instead-of.md, which is about the authentication refusal on pipeline writes and not about validation-report content.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 67.5%, 27 mismatched steps, 14 divergence clusters). Every cause expected 400 and got 400 — only the body's message diverges:

Cause 1 — observabilityadmin-connector-create-without-credentials#task#1, CreateConnector (cluster also covers task#3):
  $.message: value_mismatch (expected "2 validation errors detected: Value at 'connectorConfiguration.azure.clientIdentifier' failed to satisfy constraint: Member must not be null; Value at 'connectorConfiguration.azure.tenantIdentifier' failed to satisfy constraint: Member must not be null", got "1 validation error detected: Value null at 'connectorConfiguration.tenantIdentifier' failed to satisfy constraint: Member must not be null")
  divergence_key: service=observabilityadmin|CreateConnector|status=400->400|keys=$.message

Cause 2 — observabilityadmin-connector-create-without-credentials#task#2, CreateConnector:
  $.Message: missing (expected 'Exactly one supported provider configuration must be set.', got None)
  divergence_key: service=observabilityadmin|CreateConnector|status=400->400|keys=$.Message

Cause 3 — observabilityadmin-connector-listing-page-bounds#task#2, ListConnectors (cluster also covers task#3, task#4):
  $.message: value_mismatch (expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", got "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100")
  divergence_key: service=observabilityadmin|ListConnectors|status=400->400|keys=$.message

Cause 4 — observabilityadmin-connector-telemetry-setup-refusals#task#2, GetConnectorTelemetrySetup:
  $.message: value_mismatch (expected "1 validation error detected: Value at 'format' failed to satisfy constraint: Member must satisfy enum value set: [BICEP]", got "1 validation error detected: Value 'TERRAFORM' at 'format' failed to satisfy constraint: Member must satisfy enum value set: [BICEP]")
  divergence_key: service=observabilityadmin|GetConnectorTelemetrySetup|status=400->400|keys=$.message

Cause 5 — observabilityadmin-list-resources-by-connector-refusals#task#2, ListResourcesByConnector:
  $.message: value_mismatch (expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1", got "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1")
  divergence_key: service=observabilityadmin|ListResourcesByConnector|status=400->400|keys=$.message

Model evidence (smithy_query on services/service-com-amazonaws-observabilityadmin-observabilityadmin/smithy-model/com-amazonaws-observabilityadmin-observabilityadmin.json):
  ConnectorConfiguration: union, single member Azure -> AzureConnectorConfiguration, doc "...Specify one provider."
  AzureConnectorConfiguration: TenantIdentifier required (len 36..36, GUID pattern), ClientIdentifier required (len 36..36, GUID pattern)
  ListConnectors.MaxResults -> ListConnectorsMaxResults range 1..100; ListResourcesByConnector.MaxResults -> ListResourcesByConnectorMaxResults range 1..1000
  SetupFormat: enum, values [BICEP]
  ValidationException: errorKind client, httpError 400, members Message (String), Errors (ValidationErrors)

Code evidence: services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/create_connector.rs:190-212 states the centralized walk has already refused anything outside the modelled constraints and then calls `crate::state::configuration_provider(&input.connector_configuration)` with no check that exactly one supported provider is set, so no handler ever produces the "Exactly one supported provider configuration must be set." sentence.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture observabilityadmin-connector-create-without-credentials step task#1 (CreateConnector whose Azure configuration omits both identifiers): the emulator answers 400 with one validation clause at 'connectorConfiguration.tenantIdentifier' including the token `null`, where the recording has two clauses at 'connectorConfiguration.azure.clientIdentifier' and 'connectorConfiguration.azure.tenantIdentifier' with no value token. Step task#3 of the same fixture shows the same cluster.
3. Replay step task#2 of that fixture (CreateConnector with no supported provider configuration): the emulator answers 400 with no `Message` member, where the recording has `Message` = "Exactly one supported provider configuration must be set.".
4. Replay observabilityadmin-connector-listing-page-bounds#task#2 (ListConnectors MaxResults above the modelled maximum), observabilityadmin-connector-telemetry-setup-refusals#task#2 (GetConnectorTelemetrySetup with an unmodelled Format) and observabilityadmin-list-resources-by-connector-refusals#task#2 (ListResourcesByConnector MaxResults below the modelled minimum): each answers 400 with the rejected value spliced into the sentence as "Value '<value>' at", where the recording has "Value at".
5. Compare the body's lowercase `message` (framework constraint report) and capital `Message` (the service's own ValidationException) against the recorded responses.
