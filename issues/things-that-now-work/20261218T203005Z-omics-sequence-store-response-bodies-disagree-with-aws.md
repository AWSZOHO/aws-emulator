Issue-Source: trace-sweep-divergence
Issue-Trace: omics-list-read-sets-filters-own-read-set
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-list-read-sets-filters-own-read-set omics-sequence-store-update-list-and-delete omics-sequence-store-update-renames-and-relists
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|ListReadSets|2xx->2xx|$.readSets
Issue-Key: omics|BatchDeleteReadSet|2xx->2xx|$
Issue-Key: omics|ListSequenceStores|2xx->2xx|$.sequenceStores
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 75df1c817079b2dfa1e679fa4a9259efed7c13b2

# omics sequence-store response bodies disagree with AWS on collection member presence

> _Note: this issue was identified against the code base at commit `75df1c817079b2dfa1e679fa4a9259efed7c13b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReadSets

## Description
Three 200-response body divergences in the omics sequence-store control-storage surface, all of them the same root fault: the emulator's restJson1 output serialization disagrees with AWS about WHICH members appear in the body when a collection has nothing in it. Two listings materialize their item list as an empty JSON array where the recorded AWS body omits the member entirely, and one batch operation drops the member AWS does send. A fixer must close ALL THREE causes below (3 in total) before submitting; each names its own fixture and step.

Cause 1 of 3: ListReadSets serializes readSets as [] when no read set in the sequence store matches the filter.
AWS: Smithy: ListReadSets (POST /sequencestore/{sequenceStoreId}/readsets, code 200 (defaulted), @readonly, endpoint hostPrefix control-storage-); output shape ListReadSetsResponse models exactly two members, nextToken (NextToken, optional, @length 1..6144) and readSets (ReadSetList, type list, marked @required); @paginated{inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: readSets}. The model marks readSets required, but recorded behavior governs the wire here: the recorded AWS 200 body for a ListReadSets whose filter matches nothing carries NO readSets key at all, so AWS omits the empty collection notwithstanding the @required annotation. Status 200; no error code and no error message are involved — presence-or-absence of the member is the whole requirement.
Emulator: the 200 body carries "readSets": [] — the member is present and set to an empty array where the recording has no such key.
Why: a client that distinguishes an absent optional collection from a positively-empty one reads the two bodies differently. Raw-JSON consumers (`if 'readSets' in body`), JSON-schema/strict-presence checks and diffs against a recorded AWS body all see a member AWS never sent, so "nothing is known about read sets" is reported as "there are definitively zero read sets".
Fix: the ListReadSets output serializer (restJson1 serialization of ListReadSetsResponse) — skip the readSets member when the filtered result set is empty, the way nextToken is already skipped when there is no further page, instead of defaulting it to an empty list.
Traces: omics-list-read-sets-filters-own-read-set#task#10 (and step task#13 of the same fixture, the same cluster).

Cause 2 of 3: BatchDeleteReadSet returns an empty body where AWS returns a body carrying the errors member.
AWS: Smithy: BatchDeleteReadSet (POST /sequencestore/{sequenceStoreId}/readset/batch/delete, code 200 (defaulted), @idempotent, hostPrefix control-storage-); input ids (ReadSetIdList, @required, @length 1..100) + sequenceStoreId (@httpLabel, @required); output shape BatchDeleteReadSetResponse models a single member, errors (ReadSetBatchErrorList, type list, optional). Recorded behavior: for a batch delete in which every requested read set is deleted successfully, the recorded AWS 200 body is NOT empty — it carries the errors member (recorded with a null/absent-valued errors entry, i.e. the key is present in the body object). Status 200; no error code and no error message are involved.
Emulator: the 200 body is `{}` — the response object carries no members at all, so the errors member the recording shows is missing.
Why: a caller that inspects the per-item error report of a batch delete — the only way BatchDeleteReadSet reports partial failure — gets a body with no errors member. Raw-wire consumers and recorded-body diffs see a structurally different response object than AWS sends, and presence-based logic (`'errors' in body`) takes the opposite branch on the all-succeeded path, which is precisely the path that must be distinguishable from a partial failure.
Fix: the BatchDeleteReadSet handler's output serialization (restJson1 serialization of BatchDeleteReadSetResponse) — emit the response object with its errors member as AWS does on the all-succeeded path instead of short-circuiting to an empty body.
Traces: omics-list-read-sets-filters-own-read-set#task#12.

Cause 3 of 3: ListSequenceStores serializes sequenceStores as [] when no sequence store matches the request.
AWS: Smithy: ListSequenceStores (POST /sequencestores, code 200 (defaulted), @readonly, hostPrefix control-storage-); output shape ListSequenceStoresResponse members = nextToken (NextToken, optional) and sequenceStores (SequenceStoreDetailList, type list, marked @required); @paginated items = sequenceStores. As in cause 1, the recorded AWS 200 body for a listing with nothing to return carries no sequenceStores key at all. Status 200, no error code, no message.
Emulator: the 200 body carries "sequenceStores": [] where the recording has no sequenceStores member.
Why: same client-visible consequence as cause 1 — an unset collection is reported as a definitively empty one, so presence-sensitive consumers and recorded-body diffs disagree with AWS. This is the account-level listing, so it is the body callers poll after a store delete to confirm the store is gone.
Fix: the ListSequenceStores output serializer (restJson1 serialization of ListSequenceStoresResponse) — omit sequenceStores when the result set is empty rather than emitting []. Causes 1 and 3 are the same empty-collection convention and should be fixed together in the storage list serialization path; cause 2 is the inverse direction of the same presence rule in the same crate.
Traces: omics-sequence-store-update-list-and-delete#task#6 (and steps task#10 of that fixture and task#6 of omics-sequence-store-update-renames-and-relists, the same cluster).

Related but NOT covering these causes: 20261213T221935Z-omics-sequence-store-job-listings-emit-an-empty.md (ListReadSetActivationJobs/ListReadSetImportJobs), 20261212T104607Z-omics-listreferenceimportjobs-emits-an-empty-importjobs-list-where.md (ListReferenceImportJobs), 20261217T193158Z-omics-listreferencestores-emits-an-empty-referencestores-array-where.md (ListReferenceStores) and 20261215T193636Z-omics-list-responses-diverge-from-aws-empty-item.md (ListReadSetExportJobs/ListReferences) are the identical empty-collection fault on OTHER operations; each carries only its own operations' replay keys, so none of them exercises ListReadSets, ListSequenceStores or BatchDeleteReadSet. 20261213T073203Z-omics-read-responses-omit-members-aws-always-returns.md is the inverse fault on the read operations (GetWorkflow/GetWorkflowVersion/GetRun/GetReadSetImportJob) and does not name BatchDeleteReadSet.

## Evidence
Cause 1: ListReadSets, fixture omics-list-read-sets-filters-own-read-set step task#10 (cluster also covers step task#13). Status: expected 200, got 200 (status agrees; the divergence is body-only). Body: $.readSets — type_mismatch, expected None (member absent from the recorded AWS response), got [] (member present as an empty array). No error code or error message involved. Smithy citation: ListReadSetsResponse members = {nextToken: NextToken (optional), readSets: ReadSetList (list, @required)}; @paginated items = readSets; http POST /sequencestore/{sequenceStoreId}/readsets, code 200 (defaulted); endpoint hostPrefix control-storage-.

Cause 2: BatchDeleteReadSet, fixture omics-list-read-sets-filters-own-read-set step task#12. Status: expected 200, got 200. Body: $ — empty_body, expected {'errors': None} (the recorded AWS response object carries the errors member), got {} (an object with no members). No error code or error message involved. Smithy citation: BatchDeleteReadSetResponse members = {errors: ReadSetBatchErrorList (list, optional)}; http POST /sequencestore/{sequenceStoreId}/readset/batch/delete, code 200 (defaulted), @idempotent.

Cause 3: ListSequenceStores, fixture omics-sequence-store-update-list-and-delete step task#6 (cluster also covers task#10 of that fixture and task#6 of omics-sequence-store-update-renames-and-relists). Status: expected 200, got 200. Body: $.sequenceStores — type_mismatch, expected None (member absent), got []. Smithy citation: ListSequenceStoresResponse members = {nextToken: NextToken (optional), sequenceStores: SequenceStoreDetailList (list, @required)}; @paginated items = sequenceStores; http POST /sequencestores, code 200 (defaulted).

All three divergences were produced by replaying trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up = true, 470/517 steps passed).

## Steps to Reproduce
1. Replay fixture omics-list-read-sets-filters-own-read-set against the emulator. At step task#10 it issues ListReadSets (POST /sequencestore/{sequenceStoreId}/readsets) with a filter that matches no read set in the store. Observe the 200 body {"readSets": []}; the recorded AWS response contains no readSets member. Expected: the item-list member is omitted when the result set is empty. Step task#13 of the same fixture repeats the divergence.
2. In that same fixture, at step task#12, BatchDeleteReadSet (POST /sequencestore/{sequenceStoreId}/readset/batch/delete) deletes the read sets requested, all successfully. Observe the 200 body {} with no members; the recorded AWS response object carries the errors member. Expected: the response object is serialized with its errors member as AWS sends it on the all-succeeded path.
3. Replay fixture omics-sequence-store-update-list-and-delete. At step task#6 it issues ListSequenceStores (POST /sequencestores) with nothing to list. Observe the 200 body {"sequenceStores": []}; the recorded AWS response contains no sequenceStores member. Expected: sequenceStores omitted when empty. Step task#10 of that fixture and step task#6 of omics-sequence-store-update-renames-and-relists reproduce the same divergence.
