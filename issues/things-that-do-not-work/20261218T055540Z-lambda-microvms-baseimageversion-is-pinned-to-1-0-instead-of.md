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
Issue-Commit: 5cb8800e9c4b72885be934f70f6a1ffbea5c50a6

# baseImageVersion is pinned to 1.0 instead of the image's actual base version

> _Note: this issue was identified against the code base at commit `5cb8800e9c4b72885be934f70f6a1ffbea5c50a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMicrovmImage

## Description
Three net-new divergences in the lambda-microvms wire corpus, all one root cause: the emulator does not carry the base-image version that a customer microVM image was built from. It stores (and then reports everywhere) the literal first version of the managed base image, `1.0`, instead of the base version the create request selected. Every read path that projects the stored image-version record repeats the same wrong value, so the three causes below are the same defect observed at creation, at single-version read, and in the version listing. None of them is covered by an open issue: the nearest neighbours, 'Listing rows misreport a MicroVM image version's availability status and tags' (20261212T061855Z-lambda-microvms-listing-rows-misreport-a-microvm-image-version-s.md) and 'lambda-microvms version projections report the owning image's tags' (20261216T140804Z-lambda-microvms-version-projections-report-the-owning-image.md), are about `status`/`tags` on version projections and say nothing about `baseImageVersion`.

Cause 1 of 3 — CreateMicrovmImage echoes the wrong baseImageVersion.
AWS: Smithy (com-amazonaws-lambdamicrovms-lambdamicrovms): CreateMicrovmImage POST /2025-09-09/microvm-images, HTTP 201; input member `baseImageVersion` targets `Version` (@length min 1 max 2048, @pattern ^[^\s]+$, optional) and the response shape CreateMicrovmImageResponse carries a `baseImageVersion` member of the same shape. The created image version is built from the base image identified by `baseImageArn` at the base version the request selects, and the response reports that version. The recorded response for a create against the seeded managed base image reports `baseImageVersion` `"2.0"`. Hypothesis: when the request omits `baseImageVersion`, AWS resolves it to the base image's latest active version rather than its first.
Emulator: returns 201 with the correct body otherwise, but `$.baseImageVersion` is `"1.0"` — the managed base image's oldest version — regardless of the version the request selected or the base image's current latest.
Why: a client that reads `baseImageVersion` to learn which guest base its image was built from is told the wrong base. Clients that pin, compare or re-build against the reported base version (for example to decide whether a rebuild onto a newer base is needed) see a stale base and either skip a required rebuild or rebuild in a loop, and any audit of which base version is in production is wrong.
Fix: the CreateMicrovmImage handler and the image-version record it writes into state — resolve `baseImageVersion` from the request (or from the base image's latest active version when the request omits it) and persist it on the version, instead of defaulting the field to the base image's first version.
Traces: lambdamicrovms-customer-image-lifecycle#setup#2.

Cause 2 of 3 — GetMicrovmImageVersion reports the wrong baseImageVersion.
AWS: Smithy: GetMicrovmImageVersion GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, HTTP 200; GetMicrovmImageVersionOutput carries `baseImageVersion` (target `Version`, @length 1..2048, @pattern ^[^\s]+$). The read is a projection of the stored version and must report the same base version the create reported — recorded value `"2.0"`.
Emulator: 200 with `$.baseImageVersion` `"1.0"`.
Why: the read-back of a just-created version contradicts nothing in the emulator but everything about the real base, so a client that creates then confirms sees a consistent-looking but wrong base lineage, and cannot detect the error by re-reading.
Fix: the same stored image-version record; GetMicrovmImageVersion's serializer should emit the persisted base version rather than a default.
Traces: lambdamicrovms-customer-image-lifecycle#task#6.

Cause 3 of 3 — ListMicrovmImageVersions rows report the wrong baseImageVersion.
AWS: Smithy: ListMicrovmImageVersions GET /2025-09-09/microvm-images/{imageIdentifier}/versions, HTTP 200, paginated (items/nextToken/maxResults range 1..50); each row of `items` (MicrovmImageVersionSummaryList) carries `baseImageVersion`. Each row must report the base version of that version, matching the single-version read — recorded value for the row `"2.0"`.
Emulator: 200 with `$.items[0].baseImageVersion` `"1.0"`.
Why: a client enumerating an image's versions to pick the one built on the newest base cannot distinguish versions at all — every row claims the same oldest base — so version-selection and rebuild decisions driven off the listing are wrong.
Fix: the ListMicrovmImageVersions row projection, which must read `baseImageVersion` from the stored version record (the state fix in Cause 1) instead of substituting a default.
Traces: lambdamicrovms-customer-image-lifecycle#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, bootstrap_signal=false, 192/232 steps passed, score 82.8%). Three clusters with empty `stub_path` and empty `owned_by`:

1) fixture lambdamicrovms-customer-image-lifecycle, step setup#2, CreateMicrovmImage, status 201 expected and 201 actual:
   $.baseImageVersion: value_mismatch (expected '2.0', got '1.0')
   divergence_key service=lambda-microvms|CreateMicrovmImage|status=201->201|keys=$.baseImageVersion

2) fixture lambdamicrovms-customer-image-lifecycle, step task#6, GetMicrovmImageVersion, status 200 expected and 200 actual:
   $.baseImageVersion: value_mismatch (expected '2.0', got '1.0')
   divergence_key service=lambda-microvms|GetMicrovmImageVersion|status=200->200|keys=$.baseImageVersion

3) fixture lambdamicrovms-customer-image-lifecycle, step task#7, ListMicrovmImageVersions, status 200 expected and 200 actual:
   $.items[0].baseImageVersion: value_mismatch (expected '2.0', got '1.0')
   divergence_key service=lambda-microvms|ListMicrovmImageVersions|status=200->200|keys=$.items[0].baseImageVersion

Status codes, error codes and every other asserted member of these three responses match; the sole divergence is the value of `baseImageVersion`. The constant `1.0` the emulator returns is the first version of the seeded managed base image arn:aws:lambda:<region>:aws:microvm-image:al2023-1, which indicates a default rather than a resolved value. A corroborating observation under a different open issue (ListMicrovmImageVersions on fixture lambda-microvms-image-version-delete, step task#10) shows the same emulator row reporting baseImageVersion '1.0' where the recording does not assert it, consistent with the field never being resolved.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture `lambdamicrovms-customer-image-lifecycle`:
   a. setup#2 — POST /2025-09-09/microvm-images (CreateMicrovmImage) creating a customer image whose base is the seeded managed image arn:aws:lambda:<region>:aws:microvm-image:al2023-1, selecting base version 2.0. Read `$.baseImageVersion` of the 201 response: the emulator returns '1.0', the recording '2.0'.
   b. task#6 — GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} (GetMicrovmImageVersion) for the version just created. Read `$.baseImageVersion` of the 200 response: '1.0' instead of '2.0'.
   c. task#7 — GET /2025-09-09/microvm-images/{imageIdentifier}/versions (ListMicrovmImageVersions). Read `$.items[0].baseImageVersion`: '1.0' instead of '2.0'.
3. All three report the base image's oldest version rather than the version the create selected.
