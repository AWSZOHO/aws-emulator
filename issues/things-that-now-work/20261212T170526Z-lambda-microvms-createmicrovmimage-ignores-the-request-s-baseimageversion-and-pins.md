Issue-Source: trace-sweep-divergence
Issue-Trace: lambdamicrovms-customer-image-lifecycle
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambdamicrovms-customer-image-lifecycle
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|CreateMicrovmImage|2xx->2xx|$.baseImageVersion
Issue-Key: lambda-microvms|GetMicrovmImageVersion|2xx->2xx|$.baseImageVersion
Issue-Key: lambda-microvms|ListMicrovmImageVersions|2xx->2xx|$.items[*].baseImageVersion
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 7a54634ff61a41f8f4979187be8ef52764d73382

# CreateMicrovmImage ignores the request's baseImageVersion and pins every projection to 1.0

> _Note: this issue was identified against the code base at commit `7a54634ff61a41f8f4979187be8ef52764d73382`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMicrovmImage

## Description
The emulator drops the caller-supplied `baseImageVersion` on CreateMicrovmImage: it stores (and then echoes from every read path) a hard-coded default base-image version instead of the value the request carried. Three causes below, all in service `lambda-microvms`, all rooted in the same discarded input field; the second and third are the read-side projections of the same stored value and are listed separately because each is a distinct response path a fixer must re-replay.

Cause 1 of 3: CreateMicrovmImage response echoes the wrong baseImageVersion.
  AWS: Smithy: CreateMicrovmImage (POST /2025-09-09/microvm-images, success 201). Input member `CreateMicrovmImageRequest$baseImageVersion` targets `Version` (@length min 1 max 2048, @pattern ^[^\s]+$), documented as "The specific version of the base MicroVM image to use." The output shape `CreateMicrovmImageResponse` carries the same `baseImageVersion` member, so the created image's base-image version is whatever the request specified; an unspecified/invalid one is the only case the service may substitute or reject (ValidationException, HTTP 400). AWS therefore round-trips the submitted base-image version verbatim in the 201 body.
  Emulator: status matches (201) but `$.baseImageVersion` comes back as the literal `1.0` where the request specified a different base-image version (the recording asked for `2.0`). The field is not echoed from the request at all — it is a constant.
  Why: a client that creates a MicroVM image pinned to a specific base image version is told it got a different one. Any caller that asserts on the create response, or that derives follow-up calls (patch/rebuild/compliance checks) from the returned base-image version, concludes its pin was silently rewritten to an older base image; it cannot distinguish "my pin was honoured" from "the service substituted a default", which on real AWS would never happen without a 400.
  Fix: the CreateMicrovmImage handler / its state write — carry `baseImageVersion` from the parsed input into the stored MicroVM-image record (defaulting only when the member is absent) instead of writing a constant, and serialize the stored value into the response.
  Traces: lambdamicrovms-customer-image-lifecycle#setup#2 (CreateMicrovmImage, 201 -> 201, $.baseImageVersion value_mismatch: expected '2.0', got '1.0').

Cause 2 of 3: GetMicrovmImageVersion reports the wrong baseImageVersion for the minted version.
  AWS: Smithy: GetMicrovmImageVersion (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, success 200), output member `baseImageVersion` targets `Version`. A version read back reflects the base image version the image was created with.
  Emulator: status matches (200) but `$.baseImageVersion` is `1.0` instead of the base-image version the image was created with (`2.0` in the recording) — the read faithfully returns the wrong value Cause 1 persisted.
  Why: a client reading a version to confirm which base image it was built from gets a value that contradicts its own create request, so provenance/patch-level checks on the image version are wrong.
  Fix: the GetMicrovmImageVersion projection / its state read — project the image's stored base-image version rather than a default constant.
  Traces: lambdamicrovms-customer-image-lifecycle#task#6 (GetMicrovmImageVersion, 200 -> 200, $.baseImageVersion value_mismatch: expected '2.0', got '1.0').

Cause 3 of 3: ListMicrovmImageVersions rows report the wrong baseImageVersion.
  AWS: Smithy: ListMicrovmImageVersions (GET /2025-09-09/microvm-images/{imageIdentifier}/versions, success 200), output `items` is a required `MicrovmImageVersionSummaryList`; each summary carries the same `baseImageVersion`, agreeing with the single-version read.
  Emulator: status matches (200) but `$.items[0].baseImageVersion` is `1.0` instead of the created base-image version (`2.0` in the recording), so the list view disagrees with the create request in the same way the single read does.
  Why: a client enumerating versions to find which ones sit on a given base image mis-buckets every row, and listing and create disagree about the same resource.
  Fix: the ListMicrovmImageVersions summary serializer / its state read — build each row's `baseImageVersion` from the stored image record.
  Traces: lambdamicrovms-customer-image-lifecycle#task#7 (ListMicrovmImageVersions, 200 -> 200, $.items[0].baseImageVersion value_mismatch: expected '2.0', got '1.0').

Note on already-open issues: 20261212T061855Z-lambda-microvms-listing-rows-misreport-a-microvm-image-version-s.md (status/tags in listing rows) and 20261212T084219Z-lambda-microvms-getmicrovmimageversion-omits-the-create-time-tags-the-minted.md (create-time tags) touch the same operations but concern `status`/`tags`; neither covers the discarded `baseImageVersion` input, and the three steps above are reported by the replay as unowned.

## Evidence
Replay of trace set simparity-wire-aws-v1 (15 fixtures, 150 steps, 8 diverged). Three unowned mismatch clusters, all service `lambda-microvms`, fixture `lambdamicrovms-customer-image-lifecycle`:

1. setup#2 CreateMicrovmImage — expected status 201, actual 201; detail: `$.baseImageVersion: value_mismatch (expected '2.0', got '1.0')`.
2. task#6 GetMicrovmImageVersion — expected status 200, actual 200; detail: `$.baseImageVersion: value_mismatch (expected '2.0', got '1.0')`.
3. task#7 ListMicrovmImageVersions — expected status 200, actual 200; detail: `$.items[0].baseImageVersion: value_mismatch (expected '2.0', got '1.0')`.

Expected (AWS): the base-image version supplied on CreateMicrovmImage is stored and echoed by the create response and by both read paths; the concrete string is whatever the request carried (`2.0` is just this recording's value, not a requirement).
Actual (emulator): every one of the three responses reports the constant `1.0`, regardless of the request's `baseImageVersion`.
No status, error code or error message divergence is involved — these are 2xx bodies with a wrong member value.
Model cited: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms Smithy — CreateMicrovmImageRequest$baseImageVersion (target `Version`, @length 1..2048, @pattern ^[^\s]+$, doc "The specific version of the base MicroVM image to use."), CreateMicrovmImageResponse$baseImageVersion, GetMicrovmImageVersionOutput$baseImageVersion, MicrovmImageVersionSummary via ListMicrovmImageVersionsOutput$items.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture `lambdamicrovms-customer-image-lifecycle` from trace set simparity-wire-aws-v1.
3. Step `setup#2` POSTs /2025-09-09/microvm-images with a `baseImageVersion` other than the emulator's default (the recording uses `2.0`). Observe the 201 body returns `baseImageVersion: "1.0"`.
4. Step `task#6` GETs /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} for the version minted by that create. Observe `baseImageVersion: "1.0"`.
5. Step `task#7` GETs /2025-09-09/microvm-images/{imageIdentifier}/versions. Observe `items[0].baseImageVersion: "1.0"`.
6. All three should report the base-image version submitted in step 3.

## Fix status

The rule all three causes rest on — `baseImageVersion` is the value the REQUEST carried, recorded on
the version record verbatim and projected unchanged by the create, the single-version read and every
listing row, with the service resolving a release of its own only for a request that OMITS the
member — is SERVED on this checkout and is now pinned over the member's whole modelled constraint by
`tests/all/supplied_base_image_version.rs` (the shortest and the longest value `Version` admits, a
release the named base image publishes for an older generation, the unpinned contrast row, and a
value one character past the `@length` ceiling or carrying whitespace — leading, inner or trailing —
refused with the 400 `ValidationException` that states the constraint, creating nothing). What a
supplied value of each FORM is recorded as is pinned by `tests/all/pinned_base_image_line.rs` and
`tests/all/image_version_pedigree.rs`. The create handler already carries the supplied value
(`src/ops/create_microvm_image.rs`, `input.base_image_version.unwrap_or_else(…)`), the two update
paths resolve through the one shared `resolve_base_image_version`, and both read paths clone the
stored value.

The premise of this report — that the recorded create SUPPLIED `2.0` and the emulator dropped it — is
refuted on this checkout: changing ONLY the release label the catalogue resolves for the named base
image, with the handler's echo path untouched, makes all 13 steps of
`lambdamicrovms-customer-image-lifecycle` pass, which can only happen if the recorded request pins no
`baseImageVersion` at all and the step exercises the RESOLUTION. That also matches the earlier reports
of the same step, which state the request carries no such member.

All three causes are therefore DECLINED on what is left of them, which is only the release label AWS's
catalogue happened to publish at recording time:

- the same unpinned `CreateMicrovmImage` against the same managed base image ARN
  (`arn:aws:lambda:us-west-2:aws:microvm-image:al2023-1`), in the same region, is recorded TWICE in
  this corpus a fortnight apart, and AWS answered a different release each time — `1.0` in
  `lambdamicrovms-image-version-status-and-update` (version record recorded at 1791829806.635, five
  steps) and `2.0` here (build rows recorded at 1793052797.597). Nothing either request carries
  distinguishes them, so no rule over the request can serve both, and the emulator reads one clock for
  both replays;
- serving this fixture's literal re-breaks those five steps, which is the recorded history of this
  member (`20261117T040517Z`, then `20261125T223148Z` / `20261205T033518Z`, then `20261209T005606Z`,
  now this issue);
- the value this checkout serves has the modelled type (`Version`, `@length 1..2048`, pattern
  `^[^\s]+$`), the dotted release-label form the catalogue publishes, is resolved from the base image
  the request names, is stable across every read of the version and moves only when a new version
  record is written — a value of the moment at recording time, not a function of the request.
