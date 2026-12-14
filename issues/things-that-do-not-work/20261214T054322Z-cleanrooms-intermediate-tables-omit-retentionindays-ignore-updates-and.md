Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-disallow-intermediate-table-by-its-owner-rejected
Issue-Step: setup#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-disallow-intermediate-table-by-its-owner-rejected cleanrooms-intermediate-table-get-list-delete cleanrooms-intermediate-table-lifecycle
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|CreateIntermediateTable|2xx->2xx|$.intermediateTable.retentionInDays
Issue-Key: cleanrooms|GetIntermediateTable|2xx->2xx|$.intermediateTable.retentionInDays
Issue-Key: cleanrooms|GetIntermediateTable|4xx->2xx|$.message
Issue-Key: cleanrooms|GetIntermediateTable|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|GetIntermediateTable|4xx->2xx|status
Issue-Key: cleanrooms|GetIntermediateTable|2xx->2xx|$.intermediateTable.description
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: a7c027b099843adbff3873b1cd1968f9323e9a13

# cleanrooms intermediate tables omit retentionInDays, ignore updates and survive delete

> _Note: this issue was identified against the code base at commit `a7c027b099843adbff3873b1cd1968f9323e9a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIntermediateTable

## Description
The emulator's intermediate-table resource is incomplete in four independent ways: it drops a modeled member from the create and read projections, it never applies an update to stored state, and it never applies a delete. 4 causes, all on the cleanrooms intermediate-table surface.

Cause 1 of 4: CreateIntermediateTable response omits retentionInDays.
  AWS: Smithy: CreateIntermediateTable input member `retentionInDays` (target Integer, @range min 1 max 365) and output `intermediateTable` (required, target IntermediateTable); IntermediateTable.retentionInDays (target Integer, doc "The number of days that populated data is retained before expiring."). AWS echoes the retention the caller supplied back in the created resource. Recorded response: 200 with `intermediateTable.retentionInDays` present and equal to the request's value.
  Emulator: 200, but `$.intermediateTable.retentionInDays` is absent from the body (replay: "$.intermediateTable.retentionInDays: missing (expected 30, got None)").
  Why: a client that creates an intermediate table with an explicit retention cannot read back the retention it just set; code that asserts the server accepted the retention, or that renders it in a console/report, sees an unset optional and concludes retention was never configured.
  Fix: the CreateIntermediateTable handler/serializer - the request member must be stored on the intermediate-table record and projected into the IntermediateTable structure.
  Traces: cleanrooms-disallow-intermediate-table-by-its-owner-rejected#setup#10.

Cause 2 of 4: GetIntermediateTable response omits retentionInDays.
  AWS: Smithy: GetIntermediateTable output `intermediateTable` (required, target IntermediateTable), whose `retentionInDays` member carries the configured retention. A read of a table created with a retention returns that retention. Recorded response: 200 with `intermediateTable.retentionInDays` present.
  Emulator: 200 with `$.intermediateTable.retentionInDays: missing (expected 30, got None)` - the read projection drops the member exactly as the create projection does.
  Why: retention is invisible on every read path, so a client cannot discover the lifetime of materialized data, and a read-after-write check on retention fails even where the create succeeded.
  Fix: the GetIntermediateTable serializer / the shared IntermediateTable projection and the stored intermediate-table state the projection reads.
  Traces: cleanrooms-disallow-intermediate-table-by-its-owner-rejected#task#11, cleanrooms-disallow-intermediate-table-by-its-owner-rejected#task#13.

Cause 3 of 4: GetIntermediateTable serves a deleted intermediate table with 200 instead of ResourceNotFoundException.
  AWS: Smithy: GetIntermediateTable errors include ResourceNotFoundException (client, httpError 404) with required members `message`, `resourceId`, `resourceType`; DeleteIntermediateTable removes the resource, so a subsequent read of the deleted identifier is a 404. Recorded response: HTTP 404 with x-amzn-errortype naming ResourceNotFoundException and message "The intermediate table: <intermediateTableId> does not exist for membership: <membershipId>. Confirm the intermediate table exists and try again." - the fixed text is "The intermediate table: ", " does not exist for membership: ", and ". Confirm the intermediate table exists and try again."; the two variable parts are the intermediate-table identifier from the request path and the membership identifier from the request path (the recorded run shows 20eba0ea-eddb-4be9-9601-ba71f58d0cc9 and 0937947a-27f9-46d4-9e1e-b0f1c66ab048 in those slots - those values fill the template, they are not part of it).
  Emulator: HTTP 200 with a full intermediate-table body; no `message` and no x-amzn-errortype header (replay: "status: expected 404, got 200").
  Why: delete is not durable, so a client that deletes an intermediate table and polls for its disappearance never terminates, and cleanup/idempotency logic that treats a successful read as "still exists" loops or re-deletes forever; name-reuse after delete also mis-detects a conflict.
  Fix: the DeleteIntermediateTable handler's effect on intermediate-table state (the record must be removed or tombstoned) plus the GetIntermediateTable handler's not-found path, which must raise ResourceNotFoundException with the message above. An open issue, 20261209T181751Z-cleanrooms-deletes-are-not-applied-removed-tables-associations.md, reports the same class of fault for configured tables, associations and schemas, but it does not cover the intermediate-table resource and does not carry this replay key.
  Traces: cleanrooms-intermediate-table-get-list-delete#task#7, cleanrooms-intermediate-table-lifecycle#task#12.

Cause 4 of 4: UpdateIntermediateTable does not persist the new description.
  AWS: Smithy: UpdateIntermediateTable (PATCH /memberships/{membershipIdentifier}/intermediateTables/{intermediateTableIdentifier}) takes `description` (target ResourceDescription, @length max 255) and returns the updated `intermediateTable`; a following GetIntermediateTable reflects the new description. Recorded response: 200 whose `intermediateTable.description` is the value sent by the most recent update.
  Emulator: 200 whose `$.intermediateTable.description` is still the value set at create time ("$.intermediateTable.description: value_mismatch (expected 'second description', got 'first description')") - the update's new value is accepted and discarded.
  Why: an update silently no-ops, so a client that renames/re-describes an intermediate table and then reads it back sees the stale value and concludes its write was lost or that it is reading a different resource.
  Fix: the UpdateIntermediateTable handler - the mutable members must be written into the stored intermediate-table record before the response is projected. The open issue 20261209T181751Z-cleanrooms-update-paths-discard-the-new-value-and.md reports this class of fault on other cleanrooms update paths but does not cover UpdateIntermediateTable and does not carry this replay key.
  Traces: cleanrooms-intermediate-table-lifecycle#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout:

Cause 1 - fixture cleanrooms-disallow-intermediate-table-by-its-owner-rejected, step setup#10, CreateIntermediateTable: expected 200, got 200; $.intermediateTable.retentionInDays: missing (expected 30, got None).

Cause 2 - fixture cleanrooms-disallow-intermediate-table-by-its-owner-rejected, steps task#11 and task#13, GetIntermediateTable: expected 200, got 200; $.intermediateTable.retentionInDays: missing (expected 30, got None).

Cause 3 - fixture cleanrooms-intermediate-table-get-list-delete, step task#7 (also cleanrooms-intermediate-table-lifecycle#task#12), GetIntermediateTable: expected 404, got 200; $.message missing (expected 'The intermediate table: 20eba0ea-eddb-4be9-9601-ba71f58d0cc9 does not exist for membership: 0937947a-27f9-46d4-9e1e-b0f1c66ab048. Confirm the intermediate table exists and try again.', got None); $headers.x-amzn-errortype missing.

Cause 4 - fixture cleanrooms-intermediate-table-lifecycle, step task#8, GetIntermediateTable: expected 200, got 200; $.intermediateTable.description: value_mismatch (expected 'second description', got 'first description').

Model evidence (services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/smithy-model): IntermediateTable.retentionInDays is a modeled Integer member; CreateIntermediateTable/UpdateIntermediateTable/GetIntermediateTable all return the required `intermediateTable`; GetIntermediateTable models ResourceNotFoundException at httpError 404 with required message/resourceId/resourceType.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the cleanrooms wire fixtures.
2. Cause 1/2: POST /memberships/{membershipId}/intermediateTables with retentionInDays set (e.g. 30), then GET /memberships/{membershipId}/intermediateTables/{intermediateTableId}. Both bodies come back without intermediateTable.retentionInDays (replay cleanrooms-disallow-intermediate-table-by-its-owner-rejected steps setup#10, task#11, task#13).
3. Cause 3: create an intermediate table, DELETE /memberships/{membershipId}/intermediateTables/{intermediateTableId}, then GET the same path. The emulator answers 200 with the table instead of 404 ResourceNotFoundException (replay cleanrooms-intermediate-table-get-list-delete step task#7).
4. Cause 4: create an intermediate table with one description, PATCH it with a different description, then GET it. The response still carries the original description (replay cleanrooms-intermediate-table-lifecycle step task#8).
