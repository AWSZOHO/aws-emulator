Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediapackagev2.cancel-harvest-job-whitespace-etag-rejected mediapackagev2.delete-attached-multiview-source-channel-rejected mediapackagev2.multiview-channel-with-hls-source-rejected
Issue-Shape-Id: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Key: mediapackagev2.cancel-harvest-job-whitespace-etag-rejected|run#34|AssertionError|assert (code, message) == ("ValidationException", _ETAG_PATTERN_MESSAGE), (
Issue-Key: mediapackagev2.delete-attached-multiview-source-channel-rejected|run#15|AssertionError|assert refused == ("ConflictException", STILL_ATTACHED), (
Issue-Key: mediapackagev2.multiview-channel-with-hls-source-rejected|run#13|AssertionError|assert refused == ("ValidationException", not_cmaf), (
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Trace-Services: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: 1256e67c9b9c329ed1f572d2ec21d546b67507b2

# mediapackagev2: 3 net-new causes — whitespace-ETag, multiview-source-in-use and non-CMAF-multiview-source refusals all carry the wrong message text

> _Note: this issue was identified against the code base at commit `1256e67c9b9c329ed1f572d2ec21d546b67507b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelHarvestJob

## Description
Three independent root causes in mediapackagev2. Each refusal carries the correct HTTP status and error code but a message that is not the text AWS words for that error class. Number of causes: 3.

=== Cause 1 of 3: CancelHarvestJob with a whitespace-bearing ETag reports the raw regex instead of AWS's whitespace wording. Failing check: mediapackagev2.cancel-harvest-job-whitespace-etag-rejected ===
AWS: Smithy: EntityTag is a string with @length min 1 max 256 and @pattern "^[\\S]+$"; ValidationException is a client error, httpError 400 (defaulted), and ValidationExceptionType carries MEMBER_DOES_NOT_MATCH_PATTERN. For an ETag containing whitespace the service answers 400 ValidationException with the message "Validation error encountered at request.eTag: Member must not contain any whitespace. Check the value you specified in your request and then try again" (recorded behavior). Fixed text: "Validation error encountered at request.", ": Member must not contain any whitespace. Check the value you specified in your request and then try again". Variable part: the member path (`eTag`) taken from the request member that failed.
Emulator: answers ValidationException with "Validation error encountered at request.eTag: Member must satisfy regular expression pattern: ^[\\S]+$. Check the value you specified in your request and then try again" — it renders the generic pattern-mismatch template and leaks the model's raw regex instead of the whitespace-specific wording this member uses.
Why: a client matching or surfacing the refusal text sees an internal regex rather than the actionable sentence AWS returns; log assertions and user-facing error surfaces diverge for every non-whitespace-clean ETag.
Fix: the ETag/EntityTag validation used by CancelHarvestJob (and every operation taking an eTag) must emit the whitespace-specific message for this pattern rather than falling through to the generic "Member must satisfy regular expression pattern" renderer.
Traces: mediapackagev2.cancel-harvest-job-whitespace-etag-rejected. The rest of that check (status stays QUEUED/IN_PROGRESS, ETag unchanged, cancel with the correct ETag reaches CANCELLED) is untested past the assertion.

=== Cause 2 of 3: DeleteChannel on a channel still referenced as a multiview source answers the wrong ConflictException text. Failing check: mediapackagev2.delete-attached-multiview-source-channel-rejected ===
AWS: Smithy: ConflictException is a client error with httpError 409 and a ConflictExceptionType whose values include RESOURCE_IN_USE; MultiviewConfiguration.AvailableSources is documented as "The channels that players can use as tiles in this multiview channel's output. Each source channel must be in the same channel group as the multiview channel". Deleting a channel another MULTIVIEW channel in the same group still lists as an available source is refused 409 ConflictException with "This channel can't be deleted because it is referenced as a source by a Multiview channel in the same channel group. Remove it from the Multiview channel's AvailableSources." (recorded behavior). That message is entirely fixed text — no request- or state-derived values.
Emulator: answers ConflictException with "The channel you tried to delete is listed as an available source by a multiview channel in the same channel group. If you want to delete this channel, you must first update the multiview channels that list it as an available source" — a paraphrase with different wording and no trailing period.
Why: code is right, prose is not; clients that assert on, translate or display the refusal get text AWS never emits for RESOURCE_IN_USE on this path.
Fix: the DeleteChannel handler's multiview-reference guard — the message it attaches to the ConflictException.
Traces: mediapackagev2.delete-attached-multiview-source-channel-rejected.

=== Cause 3 of 3: CreateChannel MULTIVIEW with a non-CMAF source answers a generic validation message that omits the offending channel name. Failing check: mediapackagev2.multiview-channel-with-hls-source-rejected ===
AWS: Smithy: InputType enum is HLS | CMAF | MULTIVIEW; MultiviewConfiguration.AvailableSources is required and documented "...must have an InputType of CMAF"; ValidationExceptionType includes the dedicated discriminator MULTIVIEW_SOURCE_INVALID_INPUT_TYPE. Creating a MULTIVIEW channel whose AvailableSources names an HLS channel is refused 400 ValidationException with "Validation error encountered at request.multiviewConfiguration.availableSources: The source channel '<sourceChannelName>' must use CMAF as its input type. Every channel in AvailableSources must be a CMAF channel." (recorded behavior). Fixed text: "Validation error encountered at request.multiviewConfiguration.availableSources: The source channel '", "' must use CMAF as its input type. Every channel in AvailableSources must be a CMAF channel."; variable part: the offending source channel's name, taken from the request's AvailableSources entry.
Emulator: answers ValidationException with "Validation error encountered at request.multiviewConfiguration.availableSources: Each source channel of a multiview channel must have an InputType of CMAF. Check the value you specified in your request and then try again" — it names no source channel and appends the generic member-validation trailer instead of the multiview-source sentence.
Why: with several AvailableSources entries the caller cannot tell WHICH channel is not CMAF, so the refusal is not actionable, and text assertions diverge.
Fix: the CreateChannel handler's MULTIVIEW source validation — emit the MULTIVIEW_SOURCE_INVALID_INPUT_TYPE wording and interpolate the offending source channel name from the request. Related but distinct from open issue 20261212T093601Z-mediapackagev2-createchannel-error-response--r2.md (MULTIVIEW channel carrying InputSwitchConfiguration/OutputHeaderConfiguration refused with the CMAF-only discriminator), which does not cover the availableSources input-type message.
Traces: mediapackagev2.multiview-channel-with-hls-source-rejected. The later assertions (GetChannel on the refused name answers ResourceNotFoundException, the HLS channel lists no AttachedMultiviewChannels) are unreached.

## Evidence
Cause 1 — CancelHarvestJob, ETag = "<etag> <etag>":
  expected ('ValidationException', 'Validation error encountered at request.eTag: Member must not contain any whitespace. Check the value you specified in your request and then try again')
  actual   ('ValidationException', 'Validation error encountered at request.eTag: Member must satisfy regular expression pattern: ^[\\S]+$. Check the value you specified in your request and then try again')

Cause 2 — DeleteChannel of a channel listed in another channel's MultiviewConfiguration.AvailableSources:
  expected ('ConflictException', "This channel can't be deleted because it is referenced as a source by a Multiview channel in the same channel group. Remove it from the Multiview channel's AvailableSources.")
  actual   ('ConflictException', 'The channel you tried to delete is listed as an available source by a multiview channel in the same channel group. If you want to delete this channel, you must first update the multiview channels that list it as an available source')

Cause 3 — CreateChannel InputType=MULTIVIEW, AvailableSources=[<an HLS channel>]:
  expected ('ValidationException', "Validation error encountered at request.multiviewConfiguration.availableSources: The source channel '<hlsChannelName>' must use CMAF as its input type. Every channel in AvailableSources must be a CMAF channel.")
  actual   ('ValidationException', 'Validation error encountered at request.multiviewConfiguration.availableSources: Each source channel of a multiview channel must have an InputType of CMAF. Check the value you specified in your request and then try again')

In all three the HTTP status and error code match AWS; only the message text diverges. <hlsChannelName> is the request's source channel name, not a literal.

## Steps to Reproduce
Cause 1: CreateChannelGroup -> CreateChannel -> CreateOriginEndpoint(ContainerType=CMAF, HlsManifests=[{ManifestName:"main"}], StartoverWindowSeconds=3600) -> CreateHarvestJob with a schedule window ending in the future so the job stays QUEUED/IN_PROGRESS -> GetHarvestJob to read its ETag -> CancelHarvestJob with ETag="<etag> <etag>" (any value containing whitespace). Compare code+message.

Cause 2: CreateChannelGroup -> CreateChannel(<src>, InputType=CMAF) -> CreateChannel(<multi>, InputType=MULTIVIEW, MultiviewConfiguration={AvailableSources:[<src>], AvailableLayouts:["LAYOUT_2EH"]}) -> DeleteChannel(<src>). Compare code+message.

Cause 3: CreateChannelGroup -> CreateChannel(<hls>, InputType=HLS) -> CreateChannel(<multi>, InputType=MULTIVIEW, MultiviewConfiguration={AvailableSources:[<hls>], AvailableLayouts:["LAYOUT_2EH"]}). Compare code+message.
