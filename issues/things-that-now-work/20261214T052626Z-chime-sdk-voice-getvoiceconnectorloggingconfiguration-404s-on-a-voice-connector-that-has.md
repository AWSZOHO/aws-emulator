Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-not-found-and-list
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-not-found-and-list
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|GetVoiceConnectorLoggingConfiguration|2xx->4xx|$.LoggingConfiguration
Issue-Key: chime-sdk-voice|GetVoiceConnectorLoggingConfiguration|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: a7c027b099843adbff3873b1cd1968f9323e9a13

# GetVoiceConnectorLoggingConfiguration 404s on a Voice Connector that has no logging configuration yet instead of returning the all-disabled default

> _Note: this issue was identified against the code base at commit `a7c027b099843adbff3873b1cd1968f9323e9a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVoiceConnectorLoggingConfiguration

## Description
Cause 1 of 1: a read of the logging configuration of an EXISTING Voice Connector that has never been written with PutVoiceConnectorLoggingConfiguration is refused as not-found instead of being answered with the implicit all-disabled configuration. Fixture chime-sdk-voice-voice-connector-not-found-and-list, step task#10.

AWS: GetVoiceConnectorLoggingConfiguration is GET /voice-connectors/{VoiceConnectorId}/logging-configuration with success code 200 and output member LoggingConfiguration (Smithy: GetVoiceConnectorLoggingConfiguration -> GetVoiceConnectorLoggingConfigurationResponse.LoggingConfiguration; errors BadRequestException 400, ForbiddenException 403, NotFoundException 404, ThrottledClientException 429, ServiceFailureException 500, ServiceUnavailableException 503). The logging configuration is not a separately-created sub-resource: every Voice Connector has one, and until a client PUTs it every logging flag is off. The recording shows AWS answering this read for a live, never-configured Voice Connector with HTTP 200 and a fully-populated LoggingConfiguration whose boolean flags are all false (EnableSIPLogs false, EnableMediaMetricLogs false). NotFoundException is reserved for the case where the VoiceConnectorId itself does not resolve to a Voice Connector. Where the id does resolve, 404 is not a modeled outcome of this read.

Emulator: the same step returns HTTP 404 and omits the LoggingConfiguration member entirely (replay detail: 'status: expected 200, got 404' and '$.LoggingConfiguration: missing (expected {"EnableMediaMetricLogs": False, "EnableSIPLogs": False}, got None)'). The emulator is evidently keying the response off the presence of a stored logging-configuration record rather than off the existence of the Voice Connector, so the absence of a record is reported as the absence of the connector.

Why: a client that reads the logging configuration before writing one — the normal order for any code that wants to read-modify-write the flags, or that renders the current logging state in a console/IaC refresh — gets NotFoundException for a Voice Connector it just created and can still Get. SDK callers surface that as 'voice connector does not exist', so provisioning aborts, drift detection reports the resource as deleted, and read-modify-write of EnableSIPLogs is impossible until something happens to have PUT the configuration first. The failure is silent-looking in that the connector is plainly present on every other route.

Fix: the GetVoiceConnectorLoggingConfiguration handler and the Voice Connector state that backs it. The handler must resolve the VoiceConnectorId against the Voice Connector store, not against the logging-configuration store: on a resolvable id with no stored logging configuration it must answer 200 with a LoggingConfiguration whose every boolean member is false (the default a newly created connector carries), and reserve NotFoundException 404 for an id that resolves to no Voice Connector. Equivalently, state may materialize the default all-false logging configuration at Voice Connector creation time so the read always has a record to serve. Note that none of the open chime-sdk-voice issues (the not-found-wording, request-validation, termination-credential and Voice-Connector-group bundles) touch the logging-configuration route; this is net-new.

Message note: no error message is at issue here — the requirement is that no error is produced at all for this input class. The 404's fixed text is irrelevant because the correct response is a 200 body.

Traces: chime-sdk-voice-voice-connector-not-found-and-list#task#10.

## Evidence
Fixture chime-sdk-voice-voice-connector-not-found-and-list, step task#10, operation GetVoiceConnectorLoggingConfiguration (GET /voice-connectors/{VoiceConnectorId}/logging-configuration).

Expected (recorded AWS response): HTTP 200 with body member LoggingConfiguration present and all flags disabled — {"LoggingConfiguration": {"EnableSIPLogs": false, "EnableMediaMetricLogs": false}}. The member names and the false values are the requirement; the Voice Connector id in the fixture is a per-run generated value and is not.

Actual (emulator): HTTP 404, with $.LoggingConfiguration missing (None).

Replay verdict: mismatch; divergence_key service=chime-sdk-voice|GetVoiceConnectorLoggingConfiguration|status=200->404|keys=$.LoggingConfiguration,status. affected_count 1, stub_path empty (operation is implemented), owned_by empty (no open issue carries this replay key).

## Steps to Reproduce
1. Create a Voice Connector (CreateVoiceConnector) and note its VoiceConnectorId; do NOT call PutVoiceConnectorLoggingConfiguration for it.
2. Call GetVoiceConnectorLoggingConfiguration with that VoiceConnectorId (GET /voice-connectors/<id>/logging-configuration).
3. Observe HTTP 404 NotFoundException with no LoggingConfiguration member, where AWS answers HTTP 200 with {"LoggingConfiguration": {"EnableSIPLogs": false, "EnableMediaMetricLogs": false}}.
4. Equivalently, replay fixture chime-sdk-voice-voice-connector-not-found-and-list and inspect step task#10.

## Resolution

The behaviour this issue describes is served by the current code base: a Voice Connector carries
its logging configuration from creation (`VoiceConnectorRecord::new` stores the all-switches-off
record) and `GetVoiceConnectorLoggingConfiguration` resolves the connector and reports that pair,
so the read of a resolvable, never-written connector answers HTTP 200 with
`{"EnableSIPLogs": false, "EnableMediaMetricLogs": false}`, and NotFoundException 404 is reserved
for an id that resolves to no Voice Connector — the rule this issue's Fix section states. The
service crate's `tests/all/voice_connector_logging_configuration.rs` now pins it over the create
forms a connector can be minted through, in the read-before-write order, together with the
read-modify-write round trip and a read after an update of the connector.

The fixture step remains unmatched on replay, and this is recorded rather than worked around: the
request it replays carries a per-run generated 22-character connector id (it differs between
replays — two runs addressed `9185ddf7cbc6af9ea7ee22` and `3b6b8109a26339cbe2eba2`), while
`CreateVoiceConnector` models no input id member and this emulator mints its own ids, so no
sequence of calls can make the emulator hold a Voice Connector under the id that step addresses.
Serving that step's 200 would mean reporting a configuration for a connector no component holds,
which is not a faithful answer; the two replay keys
(`...|GetVoiceConnectorLoggingConfiguration|2xx->4xx|$.LoggingConfiguration` and `...|status`)
therefore stay unmatched for that generated-id request.
