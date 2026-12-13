Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-voice.list-voice-connector-groups-reflects-members-rename-and-delete
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice.list-voice-connector-groups-reflects-members-rename-and-delete|run#33|AssertionError|assert message.startswith(head) and message.endswith(tail), (
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: fb98ee877f3c4f900f467255e441a667e5f0a6cc

# GetVoiceConnectorGroup's deleted-group 404 still words the id in prose, failing the ListVoiceConnectorGroups lifecycle check

> _Note: this issue was identified against the code base at commit `fb98ee877f3c4f900f467255e441a667e5f0a6cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVoiceConnectorGroup

## Description
REOPENS 20261209T003951Z-chime-sdk-voice-getvoiceconnectorgroup-notfoundexception-message-uses-wrong-id-phrase.md: its fix left the call refused. The refusal's status (404), class (NotFoundException) and Code ("NotFound") are right; only the SENTENCE is still the pre-fix prose wording, so this is not a new defect. The same sentence was also claimed fixed by 20261206T081731Z-chime-sdk-voice-getvoiceconnectorgroup-404-message-for-a-deleted-group-reads.md and 20261203T123048Z-chime-sdk-voice-voiceconnectorgroup-404-answers-one-generic-sentence-instead-of.md, and the open issues 20261212T024959Z-chime-sdk-voice-getvoiceconnectorgroup-404-message-names-the-id-in-prose.md (wire) and 20261212T043109Z-chime-sdk-voice-getvoiceconnectorgroup-s-404-still-words-the-id-in.md (behavioral) describe the identical divergence. None of them carries the replay key of the check below, which the suite did NOT mark OWNED or ALREADY FILED, so it is filed here.

One root cause only.

=== Cause 1 of 1: GetVoiceConnectorGroup's NotFoundException message labels the group id with the input member's prose words instead of "Id:" ===
AWS: Smithy (com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService): GetVoiceConnectorGroup is GET /voice-connector-groups/{VoiceConnectorGroupId}, success 200 with output GetVoiceConnectorGroupResponse { VoiceConnectorGroup }, and models NotFoundException @httpError 404 among its errors (plus BadRequestException 400, UnauthorizedClientException 401, ForbiddenException 403, ThrottledClientException 429, ServiceFailureException 500, ServiceUnavailableException 503). Input VoiceConnectorGroupId targets NonEmptyString, @required @httpLabel, pattern \S. The model states no message text, so the sentence is recorded behavior only: a well-formed group id that resolves to no stored group — including one a preceding DeleteVoiceConnectorGroup removed — is answered HTTP 404, shape NotFoundException, Code "NotFound", Message "Could not find VoiceConnectorGroup for Id: '<VoiceConnectorGroupId>'". In that template the FIXED text is "Could not find VoiceConnectorGroup for Id: " — the resource spelled as one word, the label "Id" capitalised, followed by a COLON and a space — and the only VARIABLE part is the group id taken verbatim from the request's URI label, wrapped in single quotes. Any id quoted below is that run's minted value and is not part of the requirement.
Emulator: answers the same 404 / NotFoundException / Code "NotFound", but Message "Could not find VoiceConnectorGroup for voice connector group id '<VoiceConnectorGroupId>'" — the label is the input member's documentation prose lower-cased and the colon is dropped. Substitution and quoting of the id are correct; only the fixed text diverges.
Why: a client that branches on, logs or regexes this read's not-found sentence — to confirm a group it just deleted is really gone, or to tell this miss apart from the sibling sentences this service words per operation (the update appends the id bare, the delete labels it "ID '<id>'") — sees text AWS never emits. Teardown and polling loops that wait for the documented sentence mis-classify an otherwise correct refusal, even though status, error class and Code all line up.
Fix: the message constructor for this operation's not-found refusal in the service's state module — the single helper the GetVoiceConnectorGroup handler calls — so its fixed text reads "Could not find VoiceConnectorGroup for Id: " before the single-quoted id from the request's URI label. Keep status 404, the NotFoundException shape and Code "NotFound" unchanged, and leave the update's and delete's own helpers alone; each operation of this service words its own sentence.
Traces: chime-sdk-voice.list-voice-connector-groups-reflects-members-rename-and-delete — after listing, renaming/emptying and deleting the group, its final GetVoiceConnectorGroup read fails on this sentence. Source of the wrong text: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs, get_voice_connector_group_not_found() at lines 309-314, whose doc comment (lines 296-308) deliberately states the prose wording and sets the behavioral requirement aside; that choice is the defect, since both corpora require the "Id: " form.

## Evidence
Cause 1 — chime-sdk-voice.list-voice-connector-groups-reflects-members-rename-and-delete [mismatch]
  Sequence: CreateVoiceConnector -> CreateVoiceConnectorGroup with that connector as a member at Priority 3 -> ListVoiceConnectorGroups (paged, MaxResults=2) until the group is listed with its member -> UpdateVoiceConnectorGroup renaming it and emptying its members -> list until the rename and empty member list show -> DeleteVoiceConnectorGroup -> list until the group is gone -> GetVoiceConnectorGroup(<group-id>).
  Expected (AWS): HTTP 404, Code "NotFoundException", Message "Could not find VoiceConnectorGroup for Id: '<group-id>'" (fixed text "Could not find VoiceConnectorGroup for Id: " + the request's own id in single quotes).
  Actual (emulator): HTTP 404, NotFoundException, Code "NotFound", Message "Could not find VoiceConnectorGroup for voice connector group id '<group-id>'".
  Harness: AssertionError: reading the deleted group answered "Could not find VoiceConnectorGroup for voice connector group id '<id>'", expected "Could not find VoiceConnectorGroup for Id: '"<id>"'" (check line 161).
  The status, the NotFoundException class and the Code all matched; the fixed text of the message is the sole divergence. Earlier assertions in this check — the Region-less arn:aws:chime::<account>:vcg/<id> ARN on create and list, the listed member and priority, the preserved CreatedTimestamp across the rename, and the group leaving the listing after delete — all passed.

Smithy consulted: GetVoiceConnectorGroup — GET /voice-connector-groups/{VoiceConnectorGroupId}, success 200, errors include NotFoundException (client, @httpError 404); input VoiceConnectorGroupId: NonEmptyString, @required @httpLabel, pattern \S. No message text is modelled, hence "recorded behavior only" for the sentence.
Emulator source of the wrong text: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs lines 309-314 (get_voice_connector_group_not_found), documented at lines 296-308.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 check chime-sdk-voice.list-voice-connector-groups-reflects-members-rename-and-delete.
2. Manually: CreateVoiceConnector(Name=<n>, AwsRegion=<region>, RequireEncryption=true) -> note VoiceConnectorId.
3. CreateVoiceConnectorGroup(Name=<g>, VoiceConnectorItems=[{VoiceConnectorId:<id>, Priority:3}]) -> note VoiceConnectorGroupId; poll ListVoiceConnectorGroups(MaxResults=2, NextToken=...) until the group appears.
4. UpdateVoiceConnectorGroup(VoiceConnectorGroupId=<gid>, Name=<g>.empty, VoiceConnectorItems=[]), then DeleteVoiceConnectorGroup(VoiceConnectorGroupId=<gid>); poll the listing until the group is gone.
5. GetVoiceConnectorGroup(VoiceConnectorGroupId=<gid>).
   Emulator: 404 NotFoundException, Code "NotFound", Message "Could not find VoiceConnectorGroup for voice connector group id '<gid>'".
   AWS: the same 404 / class / Code with Message "Could not find VoiceConnectorGroup for Id: '<gid>'".
6. Re-replay the check id after the fix. Leave the UpdateVoiceConnectorGroup and DeleteVoiceConnectorGroup not-found sentences as they are.
