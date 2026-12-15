Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-group-not-found-and-list
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-group-not-found-and-list chime-sdk-voice-voice-connector-group-validation-and-not-found chime-sdk-voice-voice-connector-not-found-and-list
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|UpdateVoiceConnectorGroup|4xx->4xx|$.Message
Issue-Key: chime-sdk-voice|GetVoiceConnectorLoggingConfiguration|2xx->4xx|$.LoggingConfiguration
Issue-Key: chime-sdk-voice|GetVoiceConnectorLoggingConfiguration|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: 292ad9845cdf85b9d3c5d2bc2a0d406f3358a3e5

# chime-sdk-voice not-found refusals diverge: UpdateVoiceConnectorGroup's 404 sentence and a spurious logging-configuration 404

> _Note: this issue was identified against the code base at commit `292ad9845cdf85b9d3c5d2bc2a0d406f3358a3e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateVoiceConnectorGroup

## Description
Two net-new causes, both about this service answering NOT-FOUND where the wire does not, or wording it differently. A fixer must close BOTH before submitting.

=== Cause 1 of 2: UpdateVoiceConnectorGroup's NotFoundException sentence labels and quotes the id ===
Fixture chime-sdk-voice-voice-connector-group-not-found-and-list, step task#3 (cluster also covers chime-sdk-voice-voice-connector-group-validation-and-not-found#task#5).
AWS: Smithy: UpdateVoiceConnectorGroup is PUT /voice-connector-groups/{VoiceConnectorGroupId}, success code 202 with output UpdateVoiceConnectorGroupResponse { VoiceConnectorGroup }; VoiceConnectorGroupId is @required @httpLabel, target NonEmptyString, pattern \S; modeled errors include NotFoundException @httpError 404 (members Code: ErrorCode, Message: String) alongside BadRequestException 400, ForbiddenException 403, UnauthorizedClientException 401, ConflictException 409, ThrottledClientException 429, ServiceFailureException 500, ServiceUnavailableException 503. The model does not state message text, so the sentence is recorded behavior only: for a well-formed group id that resolves to no stored group, the wire answers 404 with error class NotFoundException, Code "NotFound" and Message "Could not find VoiceConnectorGroup for <VoiceConnectorGroupId>". The FIXED text of that template is "Could not find VoiceConnectorGroup for " — resource spelled as one word, NO "Id" label, NO colon — and the id is appended BARE and UNQUOTED; the id itself is the only VARIABLE part, taken verbatim from the request's URI label. Status 404 and Code "NotFound" are equally requirements and they already match.
Emulator: answers 404 with the same class and Code but Message "Could not find VoiceConnectorGroup for Id '<VoiceConnectorGroupId>'" — it inserts the label "Id" and wraps the id in single quotes, which AWS does not do for this operation. The wrong text is written in one place: the update's own message constructor, services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs update_voice_connector_group_not_found() (lines 319-334), whose doc comment deliberately chooses the labelled-and-quoted form over the bare one; the wire corpus requires the bare form, so that choice is the defect.
Why: this service words the not-found sentence PER OPERATION (the read uses "for Id: '<id>'", the delete "for ID '<id>'", the update the bare id). A client that logs, regexes or branches on the update's refusal to tell "this group id is unknown" from the other 404 sentences of the same service sees text AWS never emits for the update; fixture and assertion comparisons on the sentence fail even though the status, class and Code agree, and clean-up/retry logic that matches the update's sentence to confirm a group is gone mis-classifies the refusal.
Fix: the UpdateVoiceConnectorGroup not-found message constructor in the service's state module — the one helper that operation's handler calls. Its fixed text must be "Could not find VoiceConnectorGroup for " followed by the request's own id, with no label, no colon and no quotes. Keep status 404, the NotFoundException class and Code "NotFound" unchanged, and do NOT touch the read's, the delete's or the termination-credential helpers.
Note: the resolved issue 20261211T150807Z-chime-sdk-voice-updatevoiceconnectorgroup-not-found-message-appends-the-group-id.md covered this same sentence in the opposite direction; it is RESOLVED, so it does not cover this replay. No open issue carries this replay key (owned_by empty). The open issue 20261212T024959Z-chime-sdk-voice-getvoiceconnectorgroup-404-message-names-the-id-in-prose.md is about the READ's sentence only and explicitly leaves the update's alone.
Traces: chime-sdk-voice-voice-connector-group-not-found-and-list#task#3 (representative), chime-sdk-voice-voice-connector-group-validation-and-not-found#task#5.

=== Cause 2 of 2: GetVoiceConnectorLoggingConfiguration refuses a resolvable Voice Connector with 404 instead of serving the all-disabled default ===
Fixture chime-sdk-voice-voice-connector-not-found-and-list, step task#10.
AWS: Smithy: GetVoiceConnectorLoggingConfiguration is GET /voice-connectors/{VoiceConnectorId}/logging-configuration, success code 200 with output GetVoiceConnectorLoggingConfigurationResponse { LoggingConfiguration }; LoggingConfiguration is a structure of two booleans, EnableSIPLogs and EnableMediaMetricLogs; errors are BadRequestException 400, ForbiddenException 403, NotFoundException 404, ThrottledClientException 429, ServiceFailureException 500, ServiceUnavailableException 503. The logging configuration is not a separately created sub-resource: every Voice Connector carries one, and until something PUTs it every flag is off. The recording shows the wire answering this read with HTTP 200 and a fully populated LoggingConfiguration whose flags are all false (EnableSIPLogs false, EnableMediaMetricLogs false). NotFoundException 404 is reserved for a VoiceConnectorId that resolves to no Voice Connector; where the id resolves, 404 is not an outcome of this read.
Emulator: answers HTTP 404 and omits the LoggingConfiguration member entirely (replay detail: "status: expected 200, got 404" and "$.LoggingConfiguration: missing (expected {'EnableMediaMetricLogs': False, 'EnableSIPLogs': False}, got None)"). Hypothesis: the read is still keyed off the presence of a stored logging-configuration record, or off a connector lookup that this fixture's addressed id does not satisfy, rather than answering the default pair for every connector the store holds.
Why: a client that reads the logging flags before writing them — the normal order for read-modify-write of EnableSIPLogs, for a console render, or for an IaC refresh — gets NotFoundException for a Voice Connector that every other route still serves. SDK callers surface that as "voice connector does not exist", so provisioning aborts and drift detection reports the resource as deleted. No error message is at issue here: the requirement is that no error is produced at all for this input class, so the 404's text is irrelevant because the correct answer is a 200 body with both booleans present and false.
Fix: the GetVoiceConnectorLoggingConfiguration handler and the Voice Connector state that backs it — resolve the VoiceConnectorId against the Voice Connector store and answer 200 with an all-false LoggingConfiguration when no configuration has been written, reserving 404 for an id that resolves to no connector.
Note: the resolved issue 20261214T052626Z-chime-sdk-voice-getvoiceconnectorloggingconfiguration-404s-on-a-voice-connector-that-has.md described this same step and was closed with a Resolution arguing the step addresses a per-run generated connector id the emulator cannot hold. A resolved issue never covers a live failure, and the replay still reports this as a mismatch with owned_by empty, so it is filed again: if the id binding really is the obstacle, that must be re-examined against how the fixture binds the connector it created, not assumed.
Traces: chime-sdk-voice-voice-connector-not-found-and-list#task#10.

## Evidence
Cause 1 — fixture chime-sdk-voice-voice-connector-group-not-found-and-list, step task#3, operation UpdateVoiceConnectorGroup (PUT /voice-connector-groups/{VoiceConnectorGroupId}), verdict mismatch, expected 404 / actual 404, affected_count 2.
  detail: $.Message: value_mismatch — expected "Could not find VoiceConnectorGroup for <group-id>", got "Could not find VoiceConnectorGroup for Id '<group-id>'".
  Recorded run values for reference only: expected "Could not find VoiceConnectorGroup for 07fd152d2ce9e3118d1def", got "Could not find VoiceConnectorGroup for Id '07fd152d2ce9e3118d1def'". The 22-character id is this run's value; the requirement is the fixed text "Could not find VoiceConnectorGroup for " followed by the request's own URI-label id, bare and unquoted.
  Status 404, class NotFoundException and Code "NotFound" all matched; the fixed text of the message is the sole divergence.
  Other cluster member: chime-sdk-voice-voice-connector-group-validation-and-not-found#task#5.
  divergence_key: service=chime-sdk-voice|UpdateVoiceConnectorGroup|status=404->404|keys=$.Message
  stub_path empty (operation implemented), owned_by empty (no open issue carries this replay key).
  Smithy consulted: UpdateVoiceConnectorGroup — PUT /voice-connector-groups/{VoiceConnectorGroupId}, code 202; errors include NotFoundException (client, httpError 404); NotFoundException members Code (ErrorCode enum) and Message (String). No message text is modeled, hence "recorded behavior only".
  Emulator source of the wrong text: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs lines 319-334 (update_voice_connector_group_not_found).

Cause 2 — fixture chime-sdk-voice-voice-connector-not-found-and-list, step task#10, operation GetVoiceConnectorLoggingConfiguration (GET /voice-connectors/{VoiceConnectorId}/logging-configuration), verdict mismatch, expected 200 / actual 404, affected_count 1.
  detail: status: expected 200, got 404; $.LoggingConfiguration: missing (expected {'EnableMediaMetricLogs': False, 'EnableSIPLogs': False}, got None).
  Expected body shape: {"LoggingConfiguration": {"EnableSIPLogs": false, "EnableMediaMetricLogs": false}} — the member names and the false values are the requirement; the connector id in the fixture is a per-run value and is not.
  divergence_key: service=chime-sdk-voice|GetVoiceConnectorLoggingConfiguration|status=200->404|keys=$.LoggingConfiguration,status
  stub_path empty, owned_by empty.
  Smithy consulted: GetVoiceConnectorLoggingConfiguration — GET /voice-connectors/{VoiceConnectorId}/logging-configuration, code 200, output member LoggingConfiguration; LoggingConfiguration { EnableSIPLogs: Boolean, EnableMediaMetricLogs: Boolean }; errors BadRequestException 400, ForbiddenException 403, NotFoundException 404, ThrottledClientException 429, ServiceFailureException 500, ServiceUnavailableException 503.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it, and replay the simparity-wire-aws-v1 wire corpus (24 fixtures, 228 steps).
2. Cause 1: fixture chime-sdk-voice-voice-connector-group-not-found-and-list, step task#3 — PUT /voice-connector-groups/<a well-formed group id no stored group holds> with a valid Name and VoiceConnectorItems. Observe 404, Code "NotFound", Message "Could not find VoiceConnectorGroup for Id '<id>'"; AWS answers the same 404/Code with Message "Could not find VoiceConnectorGroup for <id>" — no "Id" label, no colon, no quotes. Confirm against the second member of the cluster, fixture chime-sdk-voice-voice-connector-group-validation-and-not-found step task#5, and leave the read's ("for Id: '<id>'") and the delete's ("for ID '<id>'") sentences untouched.
3. Cause 2: fixture chime-sdk-voice-voice-connector-not-found-and-list, step task#10 — create a Voice Connector, do NOT call PutVoiceConnectorLoggingConfiguration, then GET /voice-connectors/<that connector id>/logging-configuration. Observe HTTP 404 with no LoggingConfiguration member, where AWS answers HTTP 200 with {"LoggingConfiguration": {"EnableSIPLogs": false, "EnableMediaMetricLogs": false}}.
4. After fixing, re-replay BOTH bound steps: chime-sdk-voice-voice-connector-group-not-found-and-list#task#3 and chime-sdk-voice-voice-connector-not-found-and-list#task#10 (plus the second cluster member in step 2).
