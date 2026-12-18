Issue-Source: trace-sweep-divergence
Issue-Trace: lambdamicrovms-customer-image-lifecycle
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambdamicrovms-customer-image-lifecycle
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|CreateMicrovmImage|2xx->2xx|$.baseImageVersion
Issue-Key: lambda-microvms|GetMicrovmImageVersion|2xx->2xx|$.baseImageVersion
Issue-Key: lambda-microvms|ListMicrovmImageVersions|2xx->2xx|$.items[*].baseImageVersion
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 147b0ce8fe1e93c125edebc4bb663f8d67e13537

# lambda-microvms CreateMicrovmImage discards the requested baseImageVersion and pins every projection to 1.0

> _Note: this issue was identified against the code base at commit `147b0ce8fe1e93c125edebc4bb663f8d67e13537`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMicrovmImage

## Description
One root cause with three observed causes: the emulator does not persist the `baseImageVersion` supplied on CreateMicrovmImage. Instead it emits a fabricated constant ("1.0") in the create response, and the same wrong value is then served back by every read path that projects the minted image version. All three causes are in the lambda-microvms (lambdamicrovms / LambdaMicrovms) service and are fixed together by storing the request's `baseImageVersion` on the image/version record and projecting the stored value.

Cause 1 of 3 — CreateMicrovmImage echoes a fabricated baseImageVersion (fixture lambdamicrovms-customer-image-lifecycle, step setup#2).
AWS: Smithy model com-amazonaws-lambdamicrovms-lambdamicrovms, CreateMicrovmImage: input member `baseImageVersion` targets `Version` (@length min 1 max 2048, @pattern ^[^\s]+$), optional; output member `baseImageVersion` targets the same `Version` shape; http POST /2025-09-09/microvm-images with success code 201. The member is a caller-chosen value that selects which version of the base image the guest is built from, and the 201 response echoes the value the caller supplied (the recording shows the create request naming a base image version other than the default and the response carrying exactly that value back).
Emulator: returns 201 but with `$.baseImageVersion` set to "1.0" where the recorded AWS response carries the requested value (replay detail: `$.baseImageVersion: value_mismatch (expected '2.0', got '1.0')`). The value is not derived from the request at all — it is the emulator's own default. ("2.0" and "1.0" are this recording's values; the requirement is that the response member equals whatever `baseImageVersion` the request carried, and that the service's own default is used only when the request omits the member.)
Why: a client that pins its guests to a specific base-image version reads back a different version than it asked for, so version pinning, drift detection and any "did my requested base image take effect?" check all silently report the wrong base image. Nothing errors, so the client proceeds on false state.
Fix: the CreateMicrovmImage handler and the image/version state record — capture the request's `baseImageVersion` into the stored image-version entity instead of writing a constant, and serialize the stored value.
Traces: lambdamicrovms-customer-image-lifecycle#setup#2.

Cause 2 of 3 — GetMicrovmImageVersion projects the fabricated baseImageVersion (fixture lambdamicrovms-customer-image-lifecycle, step task#6).
AWS: Smithy GetMicrovmImageVersion, GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, 200; output member `baseImageVersion` targets `Version`. The read of a minted version reports the base image version that version was actually built against, i.e. the value recorded at create time.
Emulator: 200 with `$.baseImageVersion: value_mismatch (expected '2.0', got '1.0')` — it reports the same fabricated default rather than the created version's stored value.
Why: the authoritative single-resource read disagrees with what the caller created, so a client reconciling desired vs actual base-image version sees a permanent false mismatch (or, worse, concludes every version is on the default base image).
Fix: the GetMicrovmImageVersion projection of the stored image-version record — read `baseImageVersion` from state rather than defaulting it.
Traces: lambdamicrovms-customer-image-lifecycle#task#6.

Cause 3 of 3 — ListMicrovmImageVersions rows project the fabricated baseImageVersion (fixture lambdamicrovms-customer-image-lifecycle, step task#7).
AWS: Smithy ListMicrovmImageVersions, GET /2025-09-09/microvm-images/{imageIdentifier}/versions, 200, paginated over required output list `items` (MicrovmImageVersionSummaryList); each summary carries `baseImageVersion`. A listing row reports the same base image version as the single-resource read of that version.
Emulator: 200 with `$.items[0].baseImageVersion: value_mismatch (expected '2.0', got '1.0')` — the summary row carries the fabricated default instead of the version's stored base image version.
Why: inventory and fleet-wide audit flows that enumerate versions rather than fetching each one cannot distinguish versions built on different base images; every row looks like it is on the default.
Fix: the ListMicrovmImageVersions summary projection — populate each row's `baseImageVersion` from the stored image-version record.
Traces: lambdamicrovms-customer-image-lifecycle#task#7.

Related but NOT duplicate: open issues 20261212T061855Z-lambda-microvms-listing-rows-misreport-a-microvm-image-version-s.md, 20261212T061855Z-lambda-microvm-image-version-projections-omit-the-version-s.md and 20261212T084219Z-lambda-microvms-getmicrovmimageversion-omits-the-create-time-tags-the-minted.md cover the same projections' `tags` and `status` members; none of them covers `baseImageVersion` or the create-time loss of the request value.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 150 steps, 146 passed, 4 mismatched):

1) fixture lambdamicrovms-customer-image-lifecycle, step setup#2, CreateMicrovmImage — expected_status 201, actual_status 201; detail: $.baseImageVersion: value_mismatch (expected '2.0', got '1.0'). divergence_key service=lambda-microvms|CreateMicrovmImage|status=201->201|keys=$.baseImageVersion

2) fixture lambdamicrovms-customer-image-lifecycle, step task#6, GetMicrovmImageVersion — expected_status 200, actual_status 200; detail: $.baseImageVersion: value_mismatch (expected '2.0', got '1.0'). divergence_key service=lambda-microvms|GetMicrovmImageVersion|status=200->200|keys=$.baseImageVersion

3) fixture lambdamicrovms-customer-image-lifecycle, step task#7, ListMicrovmImageVersions — expected_status 200, actual_status 200; detail: $.items[0].baseImageVersion: value_mismatch (expected '2.0', got '1.0'). divergence_key service=lambda-microvms|ListMicrovmImageVersions|status=200->200|keys=$.items[0].baseImageVersion

Expected (AWS, per the recording and the Smithy model): the create response and both read projections carry the `baseImageVersion` the create request supplied.
Actual (emulator): all three carry the constant "1.0" regardless of the request. The HTTP statuses (201/200/200) and the response shapes are correct; only the member value diverges, so the defect is silent.

Smithy evidence (services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/smithy-model/com-amazonaws-lambdamicrovms-lambdamicrovms.json):
- CreateMicrovmImage input.baseImageVersion -> Version (@length 1..2048, @pattern ^[^\\s]+$), optional; output.baseImageVersion -> Version; http POST /2025-09-09/microvm-images, code 201
- GetMicrovmImageVersion output.baseImageVersion -> Version; http GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, code 200
- ListMicrovmImageVersions output.items -> MicrovmImageVersionSummaryList (required), summaries carry baseImageVersion; http GET /2025-09-09/microvm-images/{imageIdentifier}/versions, code 200

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture lambdamicrovms-customer-image-lifecycle step setup#2 — CreateMicrovmImage with a `baseImageVersion` other than the service default (the fixture sends "2.0"). Observe the 201 body reports baseImageVersion "1.0" instead of the value sent.
3. Cause 2: replay the same fixture's step task#6 — GetMicrovmImageVersion for the version minted in step 2. Observe $.baseImageVersion is "1.0", not the created value.
4. Cause 3: replay the same fixture's step task#7 — ListMicrovmImageVersions for that image. Observe $.items[0].baseImageVersion is "1.0", not the created value.
5. All three steps return the correct HTTP status; compare only the baseImageVersion member against the recorded response.

## Fix status

The rule all three causes rest on — `baseImageVersion` is the value the REQUEST carried, recorded on
the version record verbatim and projected unchanged by the create, by the single-version read and by
every listing row, with the service resolving a release of its own ONLY for a request that OMITS the
member — is SERVED on this checkout, and the premise of this report (that the recorded create
SUPPLIED a value and the emulator dropped it) is refuted on it:

- `src/ops/create_microvm_image.rs` stores `input.base_image_version`, falling back to the one shared
  `state::resolve_base_image_version` only when the request carries none; `src/ops/
  get_microvm_image_version.rs` and `src/ops/list_microvm_image_versions.rs` both clone that stored
  value, and the two update paths resolve through the same function;
- `tests/all/supplied_base_image_version.rs` pins that over the member's whole modelled constraint
  (the shortest and the longest value `Version` admits, a release the named base image publishes for
  an older generation, the unpinned contrast row, and values past the `@length` ceiling or carrying
  whitespace refused with the 400 `ValidationException` that states the constraint), asserting the
  create response, the version read and the listing row all report the supplied value. It passes.

What is left of all three causes is therefore only the release label AWS's catalogue happened to
publish for the named base image at recording time, which the corpus answers two ways for the same
unpinned create against the same managed base image ARN in the same Region, a fortnight apart:
`1.0` in `lambdamicrovms-image-version-status-and-update` (five steps) and `2.0` here. Nothing in
either request distinguishes them and one emulator clock serves both replays, so no rule over the
request serves both, and serving this fixture's literal re-breaks the other five steps — the recorded
history of this member (`20261117T040517Z`, `20261125T223148Z`, `20261209T005606Z`,
`20261212T170526Z`). The value this checkout serves has the member's modelled type and the dotted
release-label form the catalogue publishes, is resolved from the base image the request names, is
stable across every read of the version, and changes only when a new version record is written.

All three causes are DECLINED on that remainder as a per-run value. This report duplicates
`issues/things-that-now-work/20261212T170526Z-lambda-microvms-createmicrovmimage-ignores-the-request-s-baseimageversion-and-pins.md`,
which carries the same three `Issue-Key` lines and the same conclusion.
