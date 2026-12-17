Issue-Source: trace-sweep-divergence
Issue-Trace: mediapackage-origin-endpoint-enum-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediapackage-origin-endpoint-enum-validation mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints
Issue-Shape-Id: com.amazonaws.mediapackage#MediaPackage
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.dashPackage.adsOnDeliveryRestrictions
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.message
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.dashPackage.utcTiming
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.hlsPackage.playlistType
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.dashPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Video
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.cmafPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Audio
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.dashPackage.encryption.spekeKeyProvider.roleArn
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.cmafPackage.hlsManifests
Issue-Finder-Service: com.amazonaws.mediapackage#MediaPackage
Issue-Trace-Services: com.amazonaws.mediapackage#MediaPackage
Issue-Commit: 1256e67c9b9c329ed1f572d2ec21d546b67507b2

# CreateOriginEndpoint 422 validation bodies report errors as a bare string and word two requirements differently from the service

> _Note: this issue was identified against the code base at commit `1256e67c9b9c329ed1f572d2ec21d546b67507b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateOriginEndpoint

## Description
Three independent root causes in how the MediaPackage (v1) emulator writes the BODY of an UnprocessableEntityException it raises from request validation on CreateOriginEndpoint. The HTTP status (422) and the wire error code (UnprocessableEntityException) are correct in every case; what diverges is the structure of the `errors` entry and the requirement text two rules state. All three must be closed before this issue is submitted: the enum steps fail on causes 1 AND 2 together, so fixing only one still leaves those steps diverging.

Cause 1 of 3: the `errors` entry for a refused request MEMBER is a bare JSON string instead of the JSON array of reason strings the service answers.
  AWS: the Smithy model (services/service-com-amazonaws-mediapackage-mediapackage/smithy-model/com-amazonaws-mediapackage-mediapackage.json) declares UnprocessableEntityException with the single member Message (jsonName `message`, httpError 422) and says nothing about an `errors` member at all, so this is recorded behavior only: a MediaPackage 422 body carries `message` AND an `errors` object keyed by the wire path of the member at fault, and that key's value is a LIST of reason strings — the recorded body for the key-rotation rule in this same corpus is `"errors": {"dashPackage.encryption.keyRotationIntervalSeconds": ["must be 0 to support speke v2 encryption contracts"]}`. The key is the member path as the wire names it (lowerCamel, dotted, list entries indexed) and the reason strings are the requirement the request failed; the array is the fixed structure, the key and the reasons are taken from the request.
  Emulator: the entry's value is the bare requirement string, not an array — a request-validator refusal is built as `Reasons::Requirement(String)` and serialized as a scalar, so a client reading `errors[<member>]` gets a string where AWS gives it `["<reason>"]`. Every keyed member refusal replayed in this corpus reports `$.errors.<member>: type_mismatch`, including the one step whose `message` already matches exactly (mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#5, dashPackage.encryption.spekeKeyProvider.roleArn), which isolates this cause from the two wording causes below.
  Why: the `errors` map is the machine-readable half of a MediaPackage refusal — it is what a client iterates to attribute a failure to a form field or a config member. A client that indexes the key and reads it as an array (the shape AWS always answers, and the shape this same emulator answers for state-derived refusals such as `{"channel": ["with id=... not found"]}`) either raises a type error or treats the string as a sequence of characters. Worse, the emulator's own two refusal families now disagree in structure, so a client cannot parse the member it is about with one code path.
  Fix: the error-envelope serializer in the mediapackage crate's `scaffolded` module — the `Reasons` enum and the `errors` member it writes: a request-validator refusal must render its single requirement as a one-element array, the same way a state-derived refusal already renders its reasons, leaving `message` (`"<key> <reason>"`) unchanged.
  Traces: mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#5 (type only), and the same key reported on mediapackage-origin-endpoint-enum-validation#task#3, #task#4, #task#5, #task#6, #task#7 and mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#6.

Cause 2 of 3: a violated ENUM constraint states its requirement as `must be one of <values joined by comma-space>` instead of the service's `must be in: ['<v1>', '<v2>', ...]`.
  AWS: the model declares the enums themselves (AdsOnDeliveryRestrictions = NONE|RESTRICTED|UNRESTRICTED|BOTH; UtcTiming = NONE|HTTP-HEAD|HTTP-ISO|HTTP-XSDATE; PlaylistType = NONE|EVENT|VOD; PresetSpeke20Video = PRESET-VIDEO-1..8|SHARED|UNENCRYPTED; PresetSpeke20Audio = PRESET-AUDIO-1..3|SHARED|UNENCRYPTED) but states no refusal wording, so the text is recorded behavior only: the message is `<member path> must be in: ['<v1>', '<v2>', ...]` — the fixed text is `must be in: ` followed by a bracketed list of the enum's values, each in single quotes, joined by `, `, in the order the model declares them; the member path and the value list are the variable parts, taken from the request's member and that member's enum.
  Emulator: the shared constraint-requirement renderer words an enum violation as `must be one of <values>` with the values joined by `, ` and NOT quoted or bracketed, so the whole message reads e.g. `dashPackage.utcTiming must be one of NONE, HTTP-HEAD, HTTP-ISO, HTTP-XSDATE` where the service answers `dashPackage.utcTiming must be in: ['NONE', 'HTTP-HEAD', 'HTTP-ISO', 'HTTP-XSDATE']`. The same single renderer produces the divergence for every enum member on every nesting depth, including the deep SPEKE contract presets.
  Why: the message is the only thing a human operator or a log-scraping client has to go on for a rejected value, and it is a documented requirement of the error class. A client that matches on the service's wording (or a test that asserts it) sees no match, and a client that parses the quoted list out of the message to re-prompt with the legal values gets nothing to parse.
  Fix: the enum branch of the constraint-requirement renderer in the mediapackage crate's state module (the one function that turns a framework constraint violation into this service's requirement text, shared by every modeled constraint) — it must emit the service's bracketed, single-quoted list form for an enum violation.
  Traces: mediapackage-origin-endpoint-enum-validation#task#3 (dashPackage.adsOnDeliveryRestrictions), #task#4 (dashPackage.utcTiming), #task#5 (hlsPackage.playlistType), #task#6 (dashPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Video), #task#7 (cmafPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Audio).

Cause 3 of 3: a CMAF package whose `hlsManifests` list is present but EMPTY is refused with a count-bearing requirement of the emulator's own instead of the service's `must be specified`.
  AWS: CmafPackageCreateOrUpdateParameters.HlsManifests targets __listOfHlsManifestCreateOrUpdateParameters and carries no @length, so the rule and its wording are recorded behavior only: MediaPackage treats an empty manifest list as the member not having been supplied and answers `cmafPackage.hlsManifests must be specified` — entirely fixed text apart from the member path, with no count in it.
  Emulator: the CMAF manifest-list rule states the minimum and the supplied count, so the message reads `cmafPackage.hlsManifests must carry at least 1 manifest, got 0`.
  Why: a client distinguishing "you left this out" from "you sent too few/too many" branches on the service's wording; the emulator invents a bound-violation sentence for a case the service reports as a missing member, so the two cases become indistinguishable and the text does not match what the service answers.
  Fix: the CMAF HLS-manifest-list requirement in the mediapackage crate's state module (the requirement builder behind the create/update shared check), which must state the service's `must be specified` for an empty list rather than a requirement naming the minimum and the observed count; the non-empty bounds (maximum entries, unique ids) are not at issue.
  Traces: mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#6.

No open issue covers any of these. The open mediapackage (v1) issue 20261216T205031Z-mediapackage-2-net-new-causes-channel-arns-embed concerns channel ARN minting and UpdateOriginEndpoint accepting an unmodeled channelId; the remaining open mediapackage-family issues are MediaPackage VOD and MediaPackage v2, which are different services.

## Evidence
Replay of trace set simparity-wire-aws-v1 (9 fixtures, 93 steps, 84 passed) — all seven steps below answered HTTP 422 with code UnprocessableEntityException, as expected; the divergence is in the body.

Cause 1 — `$.errors.<member>` type:
  mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#5: `$.errors.dashPackage.encryption.spekeKeyProvider.roleArn: type_mismatch` and NO message divergence — expected an array of reason strings, got a bare string.
  The same `$.errors.<member>: type_mismatch` is reported on mediapackage-origin-endpoint-enum-validation#task#3/#4/#5/#6/#7 and mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#6.
  The expected array shape is visible verbatim in the same corpus: expected `{'dashPackage.encryption.keyRotationIntervalSeconds': ['must be 0 to support speke v2 encryption contracts']}`.

Cause 2 — `$.message` value_mismatch, one per enum member:
  task#3 expected "dashPackage.adsOnDeliveryRestrictions must be in: ['NONE', 'RESTRICTED', 'UNRESTRICTED', 'BOTH']", got 'dashPackage.adsOnDeliveryRestrictions must be one of NONE, RESTRICTED, UNRESTRICTED, BOTH'
  task#4 expected "dashPackage.utcTiming must be in: ['NONE', 'HTTP-HEAD', 'HTTP-ISO', 'HTTP-XSDATE']", got 'dashPackage.utcTiming must be one of NONE, HTTP-HEAD, HTTP-ISO, HTTP-XSDATE'
  task#5 expected "hlsPackage.playlistType must be in: ['NONE', 'EVENT', 'VOD']", got 'hlsPackage.playlistType must be one of NONE, EVENT, VOD'
  task#6 expected "...presetSpeke20Video must be in: ['PRESET-VIDEO-1', ..., 'PRESET-VIDEO-8', 'SHARED', 'UNENCRYPTED']", got '...presetSpeke20Video must be one of PRESET-VIDEO-1, ..., PRESET-VIDEO-8, SHARED, UNENCRYPTED'
  task#7 expected "...presetSpeke20Audio must be in: ['PRESET-AUDIO-1', 'PRESET-AUDIO-2', 'PRESET-AUDIO-3', 'SHARED', 'UNENCRYPTED']", got '...presetSpeke20Audio must be one of PRESET-AUDIO-1, PRESET-AUDIO-2, PRESET-AUDIO-3, SHARED, UNENCRYPTED'
The fixed text differs (`must be in: ` + bracketed quoted list vs `must be one of ` + bare list) on every member, which is the signature of one shared renderer, not five rules.

Cause 3 — mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#6: `$.message` expected 'cmafPackage.hlsManifests must be specified', got 'cmafPackage.hlsManifests must carry at least 1 manifest, got 0'.

## Steps to Reproduce
Cause 1 and 2 (one request shows both):
1. CreateChannel Id=<channel>.
2. CreateOriginEndpoint Id=<endpoint> ChannelId=<channel> DashPackage={"adsOnDeliveryRestrictions": "<not one of NONE|RESTRICTED|UNRESTRICTED|BOTH>"} (send the illegal enum token on the wire; a typed SDK refuses it client-side, so inject it with a before-call hook or raw HTTP POST /origin_endpoints).
3. Observe HTTP 422 / UnprocessableEntityException with body `{"message": "dashPackage.adsOnDeliveryRestrictions must be one of NONE, RESTRICTED, UNRESTRICTED, BOTH", "errors": {"dashPackage.adsOnDeliveryRestrictions": "must be one of ..."}}`. AWS answers message "dashPackage.adsOnDeliveryRestrictions must be in: ['NONE', 'RESTRICTED', 'UNRESTRICTED', 'BOTH']" and `errors` whose entry is the ARRAY ["must be in: ['NONE', ...]"]. Repeat with dashPackage.utcTiming, hlsPackage.playlistType and the two spekeKeyProvider.encryptionContractConfiguration presets for the other four members.

Cause 1 in isolation:
1. CreateOriginEndpoint with DashPackage.Encryption.SpekeKeyProvider.RoleArn set to a value that is not an IAM role ARN.
2. Observe HTTP 422 with the correct message but `errors["dashPackage.encryption.spekeKeyProvider.roleArn"]` serialized as a string rather than a one-element array.

Cause 3:
1. CreateOriginEndpoint Id=<endpoint> ChannelId=<channel> CmafPackage={"hlsManifests": []}.
2. Observe HTTP 422 with message 'cmafPackage.hlsManifests must carry at least 1 manifest, got 0'; AWS answers 'cmafPackage.hlsManifests must be specified'.
