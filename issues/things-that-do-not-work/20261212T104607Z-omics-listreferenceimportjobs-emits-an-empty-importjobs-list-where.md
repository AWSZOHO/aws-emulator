Issue-Source: trace-sweep-divergence
Issue-Trace: omics-get-and-list-reference-and-import-job-not-found
Issue-Step: task#4
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-get-and-list-reference-and-import-job-not-found
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|ListReferenceImportJobs|2xx->2xx|$.importJobs
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 79223323abca8f65af3c4301f555b6baeb8ef655

# omics ListReferenceImportJobs emits an empty importJobs list where AWS omits the member

> _Note: this issue was identified against the code base at commit `79223323abca8f65af3c4301f555b6baeb8ef655`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReferenceImportJobs

## Description
One body-shape divergence in the omics reference-store read model: the paginated list response materializes its optional item list as an empty JSON array instead of omitting the member when there is nothing to list.

Cause 1 of 1: ListReferenceImportJobs serializes importJobs as [] when the reference store has no import jobs.
AWS: Smithy: ListReferenceImportJobs (POST /referencestore/{referenceStoreId}/importjobs, code 200) output shape ListReferenceImportJobsResponse models exactly two members, nextToken (NextToken) and importJobs (ImportReferenceJobList, type list); neither is marked @required, and the operation's @paginated items binding is importJobs. Because importJobs is optional, AWS's restJson1 serializer omits it entirely rather than emitting an empty array: the recorded 200 body for a reference store with no matching import jobs carries no importJobs key at all (and likewise no nextToken). The presence-or-absence of the member is the requirement here; the job entries themselves are not in play on this path. Status 200, no error code, no message.
Emulator: the 200 body carries "importJobs": [] — the member is present and set to an empty array where the recording has no such key.
Why: a client that distinguishes an absent list from an empty one reads the two responses differently. Raw-JSON and strict-presence consumers (code doing `if 'importJobs' in body`, JSON-schema or round-trip assertions, or a diff against a recorded AWS body) see a member AWS never sent, so a listing of a store with no import jobs is reported as a positively-empty result set rather than an unset one. It also makes the emulator's empty-collection convention inconsistent with the rest of its own omics surface, where optional empty members are dropped.
Fix: the ListReferenceImportJobs serializer (the restJson1 output serialization for ListReferenceImportJobsResponse) — skip the optional importJobs member when the filtered result set is empty, the same way nextToken is skipped when there is no further page, rather than defaulting it to an empty list.
Traces: omics-get-and-list-reference-and-import-job-not-found#task#4.

Related but NOT covering this cause: 20261209T095419Z-omics-storage-responses-hide-imported-read-sets-omit.md is the inverse fault (members AWS does send that the emulator omits, e.g. CreateWorkflow.tags) and carries no replay key for this step; 20261209T135738Z-omics-3-net-new-root-causes-reference-import.md covers reference-import jobs never leaving SUBMITTED, which is a state-machine fault, not this serializer's empty-collection handling.

## Evidence
Cause 1: ListReferenceImportJobs, fixture omics-get-and-list-reference-and-import-job-not-found step task#4.
Status: expected 200, got 200 (status agrees; the divergence is body-only).
Body: $.importJobs — type_mismatch, expected None (member absent from the recorded AWS response), got [] (member present as an empty array).
No error code and no error message are involved: both sides answer 200.
Smithy citation: ListReferenceImportJobsResponse members = {nextToken: NextToken (optional), importJobs: ImportReferenceJobList (list, optional)}; @paginated{inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: importJobs}; http POST /referencestore/{referenceStoreId}/importjobs, code 200.

## Steps to Reproduce
1. Replay fixture omics-get-and-list-reference-and-import-job-not-found against the emulator.
2. At step task#4 the fixture issues ListReferenceImportJobs (POST /referencestore/{referenceStoreId}/importjobs) against a reference store that has no import jobs matching the request.
3. Observe the 200 response body: the emulator returns {"importJobs": []}, while the recorded AWS response contains no importJobs member at all.
4. Expected: the 200 body omits the optional importJobs member when the result set is empty.
