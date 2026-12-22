Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-image-identifier-length-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-image-identifier-length-edge lambda-microvms-image-version-list-bound-edges lambda-microvms-image-version-read-length-edges lambda-microvms-image-version-update-length-edges lambda-microvms-list-images-page-size-and-filter-length-edges lambda-microvms-list-tags-resource-length-edge lambda-microvms-managed-image-version-list-bounds lambda-microvms-update-image-base-length-edges lambdamicrovms-delete-image-identifier-length-edge lambdamicrovms-image-version-delete-length-edge
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|GetMicrovmImage|4xx->4xx|$.message
Issue-Key: lambda-microvms|ListMicrovmImageVersions|4xx->4xx|$.message
Issue-Key: lambda-microvms|GetMicrovmImageVersion|4xx->4xx|$.message
Issue-Key: lambda-microvms|UpdateMicrovmImageVersion|4xx->4xx|$.message
Issue-Key: lambda-microvms|ListMicrovmImages|4xx->4xx|$.message
Issue-Key: lambda-microvms|ListTags|4xx->4xx|$.message
Issue-Key: lambda-microvms|ListManagedMicrovmImageVersions|4xx->4xx|$.message
Issue-Key: lambda-microvms|UpdateMicrovmImage|4xx->4xx|$.message
Issue-Key: lambda-microvms|DeleteMicrovmImage|4xx->4xx|$.message
Issue-Key: lambda-microvms|DeleteMicrovmImageVersion|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0

# ValidationException messages for image and version identifiers truncate the rejected value

> _Note: this issue was identified against the code base at commit `4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovmImage

## Description
The emulator's ValidationException message builder ABBREVIATES the rejected input value before embedding it in the message. Instead of echoing the value the client sent, it emits the first 252-ish characters followed by the literal marker `... [257 bytes]`.

The message template AWS uses for an @length violation on a string member is:

  `<N> validation error(s) detected: Value '<the value exactly as sent>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>`

Fixed text: `validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must have length less than or equal to `. Variable parts taken from the request/model: the error count, the FULL rejected value, the member name, and the modelled max. The emulator reproduces every fixed part and the member name and the limit correctly; the single thing it gets wrong is that it substitutes a shortened value plus a byte-count marker for the variable `Value '...'` part. No AWS validation message contains a `... [N bytes]` marker.

This issue bundles the TEN operations in the image / version / tagging surface that exhibit it. A separate issue covers the microVM-instance and image-build operations.

Cause 1 of 10: GetMicrovmImage — over-long `imageIdentifier`.
  AWS: Smithy GetMicrovmImage.imageIdentifier -> MicrovmImageIdentifier, @httpLabel @required, @length min 1 max 256; error ValidationException @httpError 400. Recorded response: 400 with `1 validation error detected: Value '<full 257-char value>' at 'imageIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256`.
  Emulator: 400 (status correct) but `$.message` reads `...Value 'abcdefgh...abcdefgh... [257 bytes]' at 'imageIdentifier'...`.
  Why: a client that parses the message to recover which value it sent (or that asserts on the service's documented message) sees a mangled, service-invented value.
  Fix: the shared ValidationException message formatter used by the lambda-microvms request validator — it must interpolate the rejected value verbatim, with no length cap and no byte-count suffix.
  Traces: lambda-microvms-image-identifier-length-edge#task#1.

Cause 2 of 10: ListMicrovmImageVersions — over-long `imageIdentifier`.
  AWS: same MicrovmImageIdentifier @length max 256; ValidationException 400. Recorded 400 message echoes the full `sim2real-probe-absent-aaa...b` value at `imageIdentifier`.
  Emulator: 400 with the value replaced by `<prefix>... [257 bytes]`.
  Why/Fix: as Cause 1.
  Traces: lambda-microvms-image-version-list-bound-edges#task#3.

Cause 3 of 10: GetMicrovmImageVersion — over-long `imageIdentifier`.
  AWS: GetMicrovmImageVersion.imageIdentifier -> MicrovmImageIdentifier @length max 256; ValidationException 400. Recorded 400 echoes the full value at `imageIdentifier`.
  Emulator: 400 with `... [257 bytes]` substituted.
  Why/Fix: as Cause 1.
  Traces: lambda-microvms-image-version-read-length-edges#task#1 (cluster also covers lambda-microvms-image-version-read-length-edges#task#3).

Cause 4 of 10: UpdateMicrovmImageVersion — over-long `imageIdentifier`.
  AWS: @length max 256 on the path label; ValidationException 400. Recorded 400 echoes the full value.
  Emulator: 400 with `... [257 bytes]` substituted.
  Why/Fix: as Cause 1.
  Traces: lambda-microvms-image-version-update-length-edges#task#1 (cluster also covers #task#3).

Cause 5 of 10: ListMicrovmImages — over-long filter identifier.
  AWS: ValidationException 400, message echoes the full rejected value at its member with `Member must have length less than or equal to 256`.
  Emulator: 400 with a shortened value.
  Why/Fix: as Cause 1.
  Traces: lambda-microvms-list-images-page-size-and-filter-length-edges#task#3.

Cause 6 of 10: ListTags — over-long `Resource`.
  AWS: Smithy ListTags.Resource -> TaggableResource, @httpLabel @required, @length min 1 max 10000 with an ARN @pattern; errors include ValidationException 400 / InvalidParameterValueException 400. The recorded response is 400 and its message is a MULTI-error form (`2 validation errors detected: Value '<full value>' ...`), i.e. the value violates more than one constraint and both are reported in one message.
  Emulator: 400, but `$.message` diverges — the echoed `Value '...'` is not the value as sent.
  Why: clients that surface the service message verbatim show an input the caller never sent.
  Fix: as Cause 1; additionally ensure the multi-error message keeps every constraint report for the same member.
  Traces: lambda-microvms-list-tags-resource-length-edge#task#1 (cluster also covers #task#2).

Cause 7 of 10: ListManagedMicrovmImageVersions — over-long `imageIdentifier` (an ARN form).
  AWS: @length max 256; ValidationException 400. Recorded 400 echoes the full `arn:aws:lambda::aws:microvm-image:sim2real-probe-mgd-...` value.
  Emulator: 400 with `... [257 bytes]` substituted.
  Why/Fix: as Cause 1.
  Traces: lambda-microvms-managed-image-version-list-bounds#task#3.

Cause 8 of 10: UpdateMicrovmImage — over-long identifier/base value.
  AWS: UpdateMicrovmImage.imageIdentifier -> MicrovmImageIdentifier @httpLabel @required @length max 256; ValidationException 400. Recorded 400 echoes the full value.
  Emulator: 400 with a shortened value.
  Why/Fix: as Cause 1.
  Traces: lambda-microvms-update-image-base-length-edges#task#1 (cluster also covers #task#3).

Cause 9 of 10: DeleteMicrovmImage — over-long `imageIdentifier`.
  AWS: @length max 256; ValidationException 400. Recorded 400 echoes the full ARN value at `imageIdentifier`.
  Emulator: 400 with `... [257 bytes]` substituted.
  Why/Fix: as Cause 1.
  Traces: lambdamicrovms-delete-image-identifier-length-edge#task#1.

Cause 10 of 10: DeleteMicrovmImageVersion — over-long `imageIdentifier`.
  AWS: @length max 256; ValidationException 400. Recorded 400 echoes the full `vvvv...` value at `imageIdentifier`.
  Emulator: 400 with a shortened value.
  Why/Fix: as Cause 1.
  Traces: lambdamicrovms-image-version-delete-length-edge#task#1 (cluster also covers #task#3).

## Evidence
Representative (Cause 1, GetMicrovmImage, lambda-microvms-image-identifier-length-edge#task#1): status 400 expected AND returned, so only $.message diverges.

Expected ($.message):
  1 validation error detected: Value 'abcdefghabcdefgh...abcdefghq' at 'imageIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256
(the quoted value is the full 257-character identifier the request sent)

Actual ($.message):
  1 validation error detected: Value 'abcdefghabcdefgh...abcdefgh... [257 bytes]' at 'imageIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256

The divergence is confined to the quoted value: the emulator truncates it and appends the marker `... [257 bytes]`. All ten clustered operations show the identical substitution; the surrounding fixed text, the member name and the limit `256` are already correct in every one. Thirteen of the clustered replay details literally contain the string `[257 bytes]`.

Smithy grounding: MicrovmImageIdentifier @length {min:1, max:256}; ValidationException @error client @httpError 400 on GetMicrovmImage, GetMicrovmImageVersion, UpdateMicrovmImageVersion, UpdateMicrovmImage, DeleteMicrovmImage, DeleteMicrovmImageVersion, ListMicrovmImages, ListMicrovmImageVersions, ListManagedMicrovmImageVersions. ListTags.Resource -> TaggableResource @length {min:1, max:10000} + ARN @pattern.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: GET /2025-09-09/microvm-images/{imageIdentifier} with a 257-character imageIdentifier — fixture lambda-microvms-image-identifier-length-edge, step task#1.
3. Observe the response is 400 as expected, but $.message quotes a shortened value ending `... [257 bytes]` instead of the identifier exactly as sent.
4. Repeat for each bundled cause using the fixture#step pairs in trace_ids: lambda-microvms-image-version-list-bound-edges#task#3, lambda-microvms-image-version-read-length-edges#task#1, lambda-microvms-image-version-update-length-edges#task#1, lambda-microvms-list-images-page-size-and-filter-length-edges#task#3, lambda-microvms-list-tags-resource-length-edge#task#1, lambda-microvms-managed-image-version-list-bounds#task#3, lambda-microvms-update-image-base-length-edges#task#1, lambdamicrovms-delete-image-identifier-length-edge#task#1, lambdamicrovms-image-version-delete-length-edge#task#1.
5. All ten must echo the rejected value verbatim with no `... [N bytes]` marker before this is closed.

## Resolution

The rule this issue states — a constraint clause quotes the value the request carried, whole,
wherever it arrived and in every clause of a multi-constraint refusal — is implemented for every
one of this service's 24 modelled operations (`src/service/submitted_values.rs`, the shared
quoted-refusals wrapper) and pinned by `tests/all/refused_identifier_echo.rs` (the positions a
value arrives at and the maxima this model declares), `tests/all/refused_value_is_quoted_whole.rs`
(a member with two broken requirements, and a value whose characters outnumber its bytes) and the
surface guard in `src/service.rs` (every operation the model declares is served behind that
wrapper). Per key:

* `GetMicrovmImage`, `ListMicrovmImageVersions`, `ListMicrovmImages`,
  `ListManagedMicrovmImageVersions`, `UpdateMicrovmImage`, `DeleteMicrovmImage`,
  `DeleteMicrovmImageVersion` — FIXED, those seven replay keys report `fixed`.
* `GetMicrovmImageVersion`, `UpdateMicrovmImageVersion` — the steps this issue names
  (`…-image-version-read-length-edges#task#1`/`#task#3`,
  `…-image-version-update-length-edges#task#1`/`#task#3`, the over-long `imageIdentifier` label)
  are FIXED. Both fixtures still fail at `task#5`, on the over-long `imageVersion` LABEL
  answered 404 instead of 400 `Invalid microVMImageVersion '<value>'` — a different cause, filed
  as
  `things-that-do-not-work/20261217T061416Z-lambda-microvms-over-long-imageversion-path-label-answered-404-instead.md`,
  so those two keys stay open there and not here.
* `ListTags` — the rule is implemented and tested for this service's own ListTags, but the
  recorded step (`lambda-microvms-list-tags-resource-length-edge#task#1`) carries a label that
  is no ARN and is therefore served by the Lambda control-plane crate, whose clause already
  quotes the whole value; the residual `$.message` difference there is a different cause, filed
  as
  `things-that-do-not-work/20261222T090000Z-lambda-listtags-two-clause-resource-refusal-is-worded-differently.md`,
  so that key stays open there.
