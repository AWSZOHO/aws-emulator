Issue-Source: trace-sweep-divergence
Issue-Trace: textract-blueprint-create-read-list-delete
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-blueprint-create-read-list-delete textract-blueprint-schema-and-version-refusals textract-blueprint-version-and-update textract-project-update-lifecycle
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract|ListBlueprints|2xx->2xx|$.Blueprints[*].CreationTime
Issue-Key: textract|GetProject|2xx->2xx|$.CreationTime
Issue-Key: textract|GetProject|2xx->2xx|$.LastModifiedTime
Issue-Related: 20261216T202127Z-textract-blueprint-lifecycle-accepts-invalid-schemas-deletes-versioned.md
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: cef82a04a261a93e2c890591c06e11b8c20862ea

# Textract resource timestamps are emitted with sub-millisecond epoch precision AWS does not use

> _Note: this issue was identified against the code base at commit `cef82a04a261a93e2c890591c06e11b8c20862ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBlueprint

## Description
Three divergences, one fault: every Textract control-plane timestamp the emulator serializes fails the corpus's timestamp-shape assertion, because the emulator derives it straight from std::time::SystemTime::now() and serializes the full clock resolution.

Cause 1 of 3: GetBlueprint CreationTime/LastModifiedTime.
AWS: Smithy: GetBlueprintResponse$CreationTime and $LastModifiedTime target com.amazonaws.textract#DateTime (type timestamp, no timestampFormat trait), so under awsJson1_1 they go on the wire as epoch seconds. The recorded responses carry a value the corpus asserts by SHAPE ('<shaped-not-asserted>') rather than literally, and the emulator's value does not match that shape. Hypothesis: AWS emits epoch seconds at millisecond resolution (at most three fractional digits), while the emulator emits seven.
Emulator: $.CreationTime = 1797452064.0014846 and $.LastModifiedTime = 1797452064.0014846 — sub-microsecond fractional seconds, both identical because create_blueprint.rs:211 takes one SystemTime::now() and stores it as both created_at and last_modified_at, and intelligence.rs:516 converts it with aws_smithy_types::DateTime::from(SystemTime) with no rounding.
Why: a client that parses or re-serializes these timestamps (or asserts on their shape/precision, or stores them in a millisecond-precision column) gets a value AWS would not have sent; round-tripping the field back into a request or a checksum of the response body diverges.
Fix: the timestamp serializer for DateTime members in the service's state/intelligence.rs record-to-wire conversion — truncate the stored instant to AWS's resolution where the record is built, so every read of the resource reports the same shape.
Traces: textract-blueprint-create-read-list-delete#task#2 (also textract-blueprint-schema-and-version-refusals#task#7, textract-blueprint-version-and-update#task#2, textract-blueprint-version-and-update#task#7).

Cause 2 of 3: ListBlueprints BlueprintSummary.CreationTime.
AWS: Smithy: BlueprintSummary$CreationTime (required) and $LastModifiedTime also target DateTime; same wire form as cause 1. Recorded value is shape-asserted.
Emulator: $.Blueprints[0].CreationTime = 1797452085.6550949 — same unrounded SystemTime, surfaced through BlueprintRecord::summary (intelligence.rs:510-519).
Why: as cause 1, on the listing path, so paging over blueprints yields the same malformed shape for every entry.
Fix: the same record-to-wire timestamp conversion, shared by summary() and the Get* responses.
Traces: textract-blueprint-version-and-update#task#8.

Cause 3 of 3: GetProject CreationTime/LastModifiedTime.
AWS: Smithy: GetProjectResponse's timestamps target the same com.amazonaws.textract#DateTime; same wire form.
Emulator: $.CreationTime = $.LastModifiedTime = 1797452084.7016838, again the raw creation instant at full clock resolution, and again identical for a project that has never been updated.
Why: as cause 1, for projects.
Fix: the same conversion, applied where ProjectRecord is rendered.
Traces: textract-project-update-lifecycle#task#2 (also task#4, task#6, task#8).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator — status 200 in every case, only timestamp members diverged:
- GetBlueprint (textract-blueprint-create-read-list-delete#task#2, 4 steps affected): $.CreationTime value_mismatch (expected '<shaped-not-asserted>', got 1797452064.0014846); $.LastModifiedTime likewise.
- ListBlueprints (textract-blueprint-version-and-update#task#8): $.Blueprints[0].CreationTime value_mismatch (expected '<shaped-not-asserted>', got 1797452085.6550949).
- GetProject (textract-project-update-lifecycle#task#2, 4 steps affected): $.CreationTime and $.LastModifiedTime value_mismatch (expected '<shaped-not-asserted>', got 1797452084.7016838).
The concrete numbers above are this run's clock and are NOT the requirement; the divergence is the shape/precision of the emitted epoch value. Code: services/service-com-amazonaws-textract-textract/src/ops/create_blueprint.rs:211 (one SystemTime::now()) and src/state/intelligence.rs:516-517 (aws_smithy_types::DateTime::from(SystemTime), unrounded).

## Steps to Reproduce
1. Replay textract-blueprint-create-read-list-delete and inspect step task#2 (GetBlueprint right after a create): $.CreationTime and $.LastModifiedTime come back as epoch seconds with seven fractional digits.
2. Replay textract-blueprint-version-and-update step task#8 (ListBlueprints) for the same shape on $.Blueprints[0].CreationTime.
3. Replay textract-project-update-lifecycle step task#2 (GetProject) for the same on a project.
