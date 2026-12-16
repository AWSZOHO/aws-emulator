Issue-Source: trace-sweep-divergence
Issue-Trace: braket-search-and-inspect-devices
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: braket-search-and-inspect-devices
Issue-Shape-Id: com.amazonaws.braket#Braket
Issue-Key: braket|GetDevice|2xx->2xx|$.deviceCapabilities
Issue-Finder-Service: com.amazonaws.braket#Braket
Issue-Trace-Services: com.amazonaws.braket#Braket
Issue-Commit: 38d6e40d85ec1580924cf55ff8bf1515a2a6111a

# GetDevice publishes a composed deviceCapabilities document that differs from the device's published capability document

> _Note: this issue was identified against the code base at commit `38d6e40d85ec1580924cf55ff8bf1515a2a6111a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDevice

## Description
Cause 1 of 1: the `deviceCapabilities` document `GetDevice` serves for a published device is not the published capability document — it is a document the service crate composes from its own seed table, and its text diverges from the recorded one. Fixture braket-search-and-inspect-devices, step task#2 (GetDevice on the Amazon Braket state-vector simulator, arn:aws:braket:::device/quantum-simulator/amazon/sv1).

AWS: Smithy (services/service-com-amazonaws-braket-braket/smithy-model/com-amazonaws-braket-braket.json): GetDevice -> GET /device/{deviceArn}, success 200; output member `deviceCapabilities` targets `JsonValue`, @required, @mediaType("application/json"), documented only as "Details about the capabilities of the device." The model therefore constrains the member's presence and media type but says NOTHING about the document's members — recorded behavior only for the contents. What the recording shows for this device is the device's PUBLISHED Braket device-schema document, served verbatim as the member's string value with HTTP 200: a `service` section (braketSchemaHeader braket.device_schema.device_service_properties v1, executionWindows, shotsRange [0, 100000], deviceCost {price 0.075, unit minute}, deviceDocumentation {imageUrl, summary, externalDocumentationUrl}, updatedAt), an `action` map keyed by action type (for this device braket.ir.openqasm.program with version, actionType, supportedOperations, supportedPragmas, forbiddenPragmas, maximumQubitArrays, maximumClassicalArrays, forbiddenArrayOperations and the rest of the OpenQASM device-action schema's members), a `deviceParameters` section carrying the device's own published device-parameter JSON Schema, the document-level `braketSchemaHeader` naming the device-capability schema of the device's family, and the device's own computing-properties section. The document is published TEXT: a client caches, fingerprints or diffs it, so its member set, member order and the bytes between its tokens are all part of what is served.

Emulator: answers 200 with a `deviceCapabilities` string that is not that document. The replay reports `$.deviceCapabilities: value_mismatch` for the whole member (expected vs actual differ as text), i.e. the emulator serves a document it builds itself for this ARN instead of the published one. The composer is `capabilities_document` in the braket state module: it renders a document out of a seed row (`DEVICE_SEEDS`) through per-section helpers, and at least one of those sections does not reproduce the published document. One section is a stand-in by construction: `device_parameters_schema` publishes a permissive draft-07 schema (`{"$schema": "http://json-schema.org/draft-07/schema#", "title": "<name> device parameters", "type": "object", "properties": {"braketSchemaHeader": ...}, "additionalProperties": true}`) in place of the device's published device-parameter schema, and the per-action member set/order and the computing-properties section are likewise composed rather than published. Status, error code and error message are NOT at issue here: both sides answer 200 with no error; the divergence is confined to the published document's text.

Why: the device-capability document is the contract a Braket client reads BEFORE it submits anything — the Braket SDK and any client that validates locally decide from it which operations, pragmas, result types and device parameters a program may carry, and whether its `deviceParameters` document is acceptable. A document whose members or layout differ from the published one makes a client accept a program the service will refuse, or refuse one it would accept, and a client that caches or fingerprints the document sees a change nobody published. Because the document is compared as text, a difference in a single section, in member order, or in the framing between tokens is a client-visible difference.

Fix: the capability-document composer in the braket service's state module — the document assembled by `capabilities_document` and the section helpers it calls (`action_properties`, `supported_result_types`, `device_parameters_schema`, `device_properties`, `capabilities_schema`), plus the seed row these read. The published document for each seeded device must be reproduced as published, including its member set, member order and framing, rather than re-derived; in particular `deviceParameters` must carry the device's published device-parameter schema instead of a permissive stand-in. Not a handler, serializer or state-mutation defect: `ops/get_device.rs` copies the stored string through unchanged.

Traces: braket-search-and-inspect-devices#task#2 (GetDevice, expected 200 / actual 200, `$.deviceCapabilities: value_mismatch`); divergence key service=braket|GetDevice|status=200->200|keys=$.deviceCapabilities, 1 further affected step in the same cluster. Code: services/service-com-amazonaws-braket-braket/src/ops/get_device.rs:241-250 (serves `device.device_capabilities` verbatim); services/service-com-amazonaws-braket-braket/src/state.rs:1643-1702 (`capabilities_document`), :1779-1795 (`device_parameters_schema`, the permissive stand-in), :1806-1861 (`action_properties`), :1895-1919 (`supported_result_types`), :1971-1985 (`device_properties`), :1248-1274 (the SV1 seed row); services/service-com-amazonaws-braket-braket/src/state/published_capability_framing.rs (the framing the document is written with).

## Evidence
Fixture braket-search-and-inspect-devices, step task#2, operation GetDevice (service braket).

Expected (recorded): HTTP 200; $.deviceCapabilities = the published capability document, beginning '{"service": {"braketSchemaHeader": {"name": "braket.device_schema.device_service_properties", "version": "1"}, "executionWindows": [{"executionDay": "Everyday", "windowStartHour": "00:00:00", "windowEndHour": "23:59:59"}], "shotsRange": [0, 100000], "deviceCost": {"price": 0.075, "unit": "minute"}, "deviceDocumentation": {"imageUrl": "https://d1.awsstatic.com/about-aws/whats-new/lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.d5a91c3e3fa666a2c33b8a912c21d1cb4ef270fb.png", "summary": "Amazon Braket state vector simulator", "externalDocumentationUrl": "https://docs.aws.amazon.com/braket/latest/developerguide/braket-devices.html#choose-a-simulator"}, "updatedAt": "2022-06-22T10:18:00"}, "action": {"braket.ir.openqasm.program": {"version": ["1.0"], "actionType": "braket.ir.openqasm.program", "supportedOperations": [...], "supportedPragmas": [...], "forbiddenPragmas": [...], "maximumQubitArrays": 1, "maximumClassicalArrays": 1, "forbiddenArrayOperations": [...]' and continuing with the remaining published sections (deviceParameters, the document-level braketSchemaHeader and the device's computing-properties section).

Actual (emulator): HTTP 200, but $.deviceCapabilities carries a different document text. Replay verdict: mismatch; detail '$.deviceCapabilities: value_mismatch'. Status and error channel agree (200, no error); only the published document's text differs.

The member is compared as text because it IS published text (a client caches/fingerprints/diffs it), so any differing member, member order or inter-token framing in the emulator's composed document is the divergence. The values quoted above (shot range, price, URLs, updatedAt) are this device's published catalog values, not per-run values; no request id, timestamp or generated name is involved in the comparison.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay fixture braket-search-and-inspect-devices.
2. At step task#2 the fixture issues GET /device/arn%3Aaws%3Abraket%3A%3A%3Adevice%2Fquantum-simulator%2Famazon%2Fsv1 (GetDevice on the published Amazon Braket state-vector simulator).
3. The emulator answers HTTP 200. Compare the response body's `deviceCapabilities` string, as text, against the recorded one.
4. The two documents are not equal: the replay reports `$.deviceCapabilities: value_mismatch`. Parse both and diff them section by section (service / action / deviceParameters / braketSchemaHeader / computing-properties) and compare the raw text for member order and framing; the emulator serves the document `capabilities_document` composes from its seed row (services/service-com-amazonaws-braket-braket/src/state.rs:1643) rather than the device's published document — e.g. `deviceParameters` is the permissive draft-07 stand-in from src/state.rs:1779 instead of the device's published device-parameter schema.
5. Expected after a fix: the body's `deviceCapabilities` text equals the published document for that device, and the step passes.
