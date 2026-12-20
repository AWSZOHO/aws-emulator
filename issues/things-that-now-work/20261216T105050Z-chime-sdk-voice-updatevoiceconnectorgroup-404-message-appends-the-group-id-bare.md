Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-group-update-membership-then-delete
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-group-update-membership-then-delete
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|UpdateVoiceConnectorGroup|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: 09c32458f1d11878652828860aab052559156a7f

# UpdateVoiceConnectorGroup 404 message appends the group id bare instead of "for Id '<id>'"

> _Note: this issue was identified against the code base at commit `09c32458f1d11878652828860aab052559156a7f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateVoiceConnectorGroup

## Description
One root cause: an UPDATE of a Voice Connector group id that resolves to no stored group answers the right status and error class but the wrong SENTENCE.

=== Cause 1 of 1: UpdateVoiceConnectorGroup's NotFoundException message omits the "Id" label and the quotes ===
AWS: Smithy: UpdateVoiceConnectorGroup is PUT /voice-connector-groups/{VoiceConnectorGroupId} with modelled success code 202 and output UpdateVoiceConnectorGroupResponse { VoiceConnectorGroup }; it models NotFoundException @httpError 404 (errorKind client) among BadRequestException 400, ConflictException 409, ForbiddenException 403, UnauthorizedClientException 401, ThrottledClientException 429, ServiceFailureException 500 and ServiceUnavailableException 503. Input VoiceConnectorGroupId is @required @httpLabel, target NonEmptyString, pattern \S; Name and VoiceConnectorItems are @required, CallDistributionType optional. The model states no message text, so the sentence is recorded behavior only: for a well-formed group id that names no stored group (here one a preceding DeleteVoiceConnectorGroup removed) the wire answers 404 with error shape NotFoundException, Code "NotFound" and Message "Could not find VoiceConnectorGroup for Id '<VoiceConnectorGroupId>'". In that template the FIXED text is "Could not find VoiceConnectorGroup for Id " — the resource spelled as one word, the label "Id" capitalised, NO colon after it — and the id, enclosed in single quotes, is the only VARIABLE part, taken verbatim from the request's URI label. Note this operation's sentence is NOT the read's: GetVoiceConnectorGroup words the same miss "for Id: '<id>'" (colon), so the two must not be merged into one helper. Status 404 and Code "NotFound" are requirements too and they already match.
Emulator: answers 404 with the same error class and Code but Message "Could not find VoiceConnectorGroup for <VoiceConnectorGroupId>" — the id is appended BARE, with no "Id" label and no single quotes. The id substitution itself is correct; the fixed text of the sentence is the sole divergence. The wrong text is written in exactly one place, this operation's own message constructor: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs, update_voice_connector_group_not_found(), lines 324-328, whose doc comment deliberately claims the bare form is what the wire answers this operation with.
Why: a client that branches on, logs, or regexes the not-found wording to confirm "this group id is unknown" — clean-up loops that tolerate a 404 after a delete, retry classifiers, assertion suites recorded against AWS — sees text AWS never emits for the update. Because the id is unquoted and unlabelled, any parser that extracts the offending id from between the single quotes gets nothing, and a sentence whose fixed half ends in "for " cannot be matched against AWS's "for Id ". Status, error shape and Code all line up, so the failure surfaces only in the message, which is the part these clients read.
Fix: the message constructor for this operation's not-found refusal in the service's state module — the one helper the UpdateVoiceConnectorGroup handler calls — so its fixed text reads "Could not find VoiceConnectorGroup for Id " followed by the request's id in single quotes. Keep status 404, the NotFoundException shape and Code "NotFound" unchanged, and leave the read's helper ("for Id: '<id>'"), the delete's helper ("for ID '<id>'") and the termination-credential helpers untouched: each operation of this service words its own sentence.
Traces: chime-sdk-voice-voice-connector-group-update-membership-then-delete#task#11 — the update of the group the same fixture has just deleted.

Related but NOT covering this: the open issue "GetVoiceConnectorGroup 404 message names the id in prose instead of 'for Id: <id>'" (20261212T024959Z-chime-sdk-voice-getvoiceconnectorgroup-404-message-names-the-id-in-prose.md) and its two re-filings (20261212T043109Z..., 20261213T192508Z...) cover the READ's sentence only and explicitly leave the update's alone. The open issue "chime-sdk-voice Voice Connector group writes mint a Region-bearing ARN and mishandle CallDistributionType" (20261209T160008Z-chime-sdk-voice-voice-connector-group-writes-mint.md) covers this operation's vcg ARN, its missing LoadBalancedDistribution/priority refusal and its clobbering of CallDistributionType — all 2xx-path causes — and carries none of this step's replay key.

## Evidence
chime-sdk-voice-voice-connector-group-update-membership-then-delete#task#11 [mismatch, expected 404 / actual 404, affected_count 1]
  operation: UpdateVoiceConnectorGroup (PUT /voice-connector-groups/{VoiceConnectorGroupId}, modelled success 202)
  detail: $.Message: value_mismatch
    expected "Could not find VoiceConnectorGroup for Id '<group-id>'"
    got      "Could not find VoiceConnectorGroup for <group-id>"
  Recorded run values for reference: expected "Could not find VoiceConnectorGroup for Id '1618cab408c3ae9a54afa'", got "Could not find VoiceConnectorGroup for 1618cab408c3ae9a54afa". The group id is this run's value only; the requirement is the fixed text "Could not find VoiceConnectorGroup for Id " followed by the request's own URI-label id in single quotes.
  Status (404), the NotFoundException error class and Code "NotFound" all matched; the fixed text of the message is the sole divergence.
  divergence_key: service=chime-sdk-voice|UpdateVoiceConnectorGroup|status=404->404|keys=$.Message
  Smithy consulted: UpdateVoiceConnectorGroup — http PUT /voice-connector-groups/{VoiceConnectorGroupId} code 202; errors include NotFoundException (client, httpError 404); input VoiceConnectorGroupId: NonEmptyString, @required @httpLabel, pattern \S; Name @required (VoiceConnectorGroupName, length 1-256, pattern ^[a-zA-Z0-9 _.-]+$), VoiceConnectorItems @required, CallDistributionType optional enum. No message text is modelled, hence "recorded behavior only" for the sentence.
  Emulator source of the wrong text: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs lines 324-328 (update_voice_connector_group_not_found), reached through not_found() at lines 252-257 which supplies the matching Code.
  Contrast within the same module: the read's helper at lines 304-309 and the delete's at lines 333-337 word their own sentences; only the update's fixed text is wrong here.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Fixture chime-sdk-voice-voice-connector-group-update-membership-then-delete: create a Voice Connector, CreateVoiceConnectorGroup, update its membership, DeleteVoiceConnectorGroup, then step task#11 — PUT /voice-connector-groups/<the deleted group id> with a valid Name and VoiceConnectorItems body.
3. Observe 404 with error shape NotFoundException, Code "NotFound", and Message "Could not find VoiceConnectorGroup for <group-id>" — the id bare, unlabelled and unquoted.
4. AWS answers the same 404 and Code with Message "Could not find VoiceConnectorGroup for Id '<group-id>'" — the label "Id" with no colon, then the id in single quotes.
5. Re-replay that step after the fix, and confirm the read's sentence ("for Id: '<id>'") and the delete's ("for ID '<id>'") are unchanged.
