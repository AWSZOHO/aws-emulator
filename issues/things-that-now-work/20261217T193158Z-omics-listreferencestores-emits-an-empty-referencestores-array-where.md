Issue-Source: trace-sweep-divergence
Issue-Trace: omics-reference-store-name-filter-lists-then-drops-own-store
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-reference-store-name-filter-lists-then-drops-own-store
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|ListReferenceStores|2xx->2xx|$.referenceStores
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 4461660e7d97f91d1a3ca0859970b983d815b31b

# omics ListReferenceStores emits an empty referenceStores array where AWS omits the member

> _Note: this issue was identified against the code base at commit `4461660e7d97f91d1a3ca0859970b983d815b31b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReferenceStores

## Description
One net-new 200-response body divergence in the omics reference-store listing surface: the paginated item list is materialized as an empty JSON array where the recorded AWS body omits the member entirely. A fixer must close the one cause below (1 in total); it names its own fixture and step.

Cause 1 of 1: ListReferenceStores serializes referenceStores as [] when the filter matches no reference store.
AWS: Smithy: ListReferenceStores (POST /referencestores, code 200 (defaulted), @readonly, endpoint hostPrefix control-storage-); output shape ListReferenceStoresResponse models exactly two members, nextToken (NextToken, optional, @length 1..6144) and referenceStores (ReferenceStoreDetailList, type list, marked @required in the model); @paginated{inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: referenceStores}. The model marks referenceStores required, but recorded behavior governs the wire here: the recorded AWS 200 body for a ListReferenceStores whose filter matches nothing carries NO referenceStores key at all, so AWS omits the empty collection despite the @required annotation. Status 200; no error code and no error message are involved — presence-or-absence of the member is the whole requirement.
Emulator: the 200 body carries "referenceStores": [] — the member is present and set to an empty array where the recording has no such key. Replay detail: $.referenceStores: type_mismatch (expected None, got []).
Why: a client that distinguishes an absent optional collection from a positively-empty one reads the two bodies differently. Raw-JSON consumers (`if 'referenceStores' in body`), strict-presence/JSON-schema checks and diffs against a recorded AWS body all see a member AWS never sent, so "nothing is known about reference stores" is reported as "there are definitively zero reference stores".
Fix: the ListReferenceStores output serializer (restJson1 serialization of ListReferenceStoresResponse) — skip the referenceStores member when the filtered result set is empty, the way nextToken is already skipped when there is no further page, instead of defaulting it to an empty list.
Traces: omics-reference-store-name-filter-lists-then-drops-own-store#task#5.

Related but NOT covering this cause: 20261215T193636Z-omics-list-responses-diverge-from-aws-empty-item.md is the identical empty-collection fault on ListReadSetExportJobs and ListReferences, 20261213T221935Z-omics-sequence-store-job-listings-emit-an-empty.md the same on ListReadSetActivationJobs and ListReadSetImportJobs, and 20261212T104607Z-omics-listreferenceimportjobs-emits-an-empty-importjobs-list-where.md the same on ListReferenceImportJobs. Each carries only its own operations' replay keys, so none of them exercises ListReferenceStores; this cause is filed here. It should nevertheless be fixed in the same shared storage-list serialization path.

## Evidence
Cause 1: ListReferenceStores, fixture omics-reference-store-name-filter-lists-then-drops-own-store step task#5. Status: expected 200, got 200 (status agrees; the divergence is body-only). Body: $.referenceStores — type_mismatch, expected None (member absent from the recorded AWS response), got [] (member present as an empty array). No error code, no x-amzn-errortype header and no error message are involved. Divergence key: service=omics|ListReferenceStores|status=200->200|keys=$.referenceStores; cluster size 1 (no other affected steps). Smithy citation: ListReferenceStoresResponse members = {nextToken: NextToken (optional, @length 1..6144, @pattern ^[\p{L}||\p{M}||\p{Z}||\p{S}||\p{N}||\p{P}]+$), referenceStores: ReferenceStoreDetailList (list, @required)}; @paginated items = referenceStores; http POST /referencestores, code 200 (defaulted); errors AccessDeniedException(403), InternalServerException(500), RequestTimeoutException(408), ThrottlingException(429), ValidationException(400) — none of which applies to this 200 path. Recorded AWS body omits the member notwithstanding @required.

## Steps to Reproduce
1. Replay fixture omics-reference-store-name-filter-lists-then-drops-own-store against the emulator.
2. Earlier steps of that fixture create a reference store and list it by name filter, then delete it.
3. At step task#5 the fixture issues ListReferenceStores (POST /referencestores) with a name filter that now matches no reference store.
4. Observe the 200 body {"referenceStores": []}; the recorded AWS response for the same request contains no referenceStores member at all.
5. Expected: the item-list member is omitted from the 200 body when the filtered result set is empty (same convention AWS uses for the other omics storage listings).
