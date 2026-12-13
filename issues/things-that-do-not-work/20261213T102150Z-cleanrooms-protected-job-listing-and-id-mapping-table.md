Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-protected-job-cancel-settles-cancelled
Issue-Step: task#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-protected-job-cancel-settles-cancelled cleanrooms-id-mapping-table-lifecycle
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|ListProtectedJobs|2xx->2xx|$.protectedJobs[*]
Issue-Key: cleanrooms|GetIdMappingTable|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: f492370b0eafc6536228e43ecbe92ec18cc8a74a

# cleanrooms protected-job listing and ID-mapping-table not-found responses diverge from AWS

> _Note: this issue was identified against the code base at commit `f492370b0eafc6536228e43ecbe92ec18cc8a74a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProtectedJobs

## Description
Two membership-scoped Clean Rooms read paths answer with a body that is not AWS's: one drops a protected job from its listing entirely, the other refuses with the emulator's own not-found sentence. This issue bundles TWO causes; BOTH must be closed before it is submitted.

Cause 1 of 2: ListProtectedJobs omits a protected job that exists in the membership (observed for a job in the CANCELLED terminal state).
  AWS: Smithy: ListProtectedJobs is GET /memberships/{membershipIdentifier}/protectedJobs; its output member `protectedJobs` is REQUIRED and targets ProtectedJobSummaryList, with an optional `status` httpQuery filter targeting the ProtectedJobStatus enum, and it is paginated (inputToken/outputToken nextToken, items protectedJobs). Smithy: ProtectedJobSummary requires id, membershipId, membershipArn, createTime, status and receiverConfigurations (default []), with optional jobComputePayerAccountId. Recorded behavior: after a protected job in the membership has been driven to its terminal CANCELLED state, ListProtectedJobs for that membership returns that job as a summary element carrying its id, membershipId and membershipArn, createTime, status CANCELLED, jobComputePayerAccountId and its receiverConfigurations (analysisType DIRECT_ANALYSIS with directAnalysisConfigurationDetails.receiverAccountIds). A protected job is not deleted when it is cancelled; reaching a terminal status does not remove it from the listing.
  Emulator: answers 200 but with no element at $.protectedJobs[0] — the list comes back empty and the job that was just started and cancelled in the same membership is absent. The status and the envelope are right; the job is simply not listed. Hypothesis: the listing reads a store the start/update path does not write, or the status filter rejects terminal statuses.
  Why: a client that starts a protected job and then polls or paginates ListProtectedJobs to follow it never sees it, so cancellation (or any terminal settle) is indistinguishable from the job never having existed. Anything that enumerates a membership's job history, or filters it by a terminal status, gets an empty answer and concludes there is nothing to reconcile.
  Fix: the ListProtectedJobs handler's listing and status-filter logic over the protected-job state written by the StartProtectedJob / UpdateProtectedJob paths.
  Traces: cleanrooms-protected-job-cancel-settles-cancelled#task#19.

Cause 2 of 2: GetIdMappingTable's ResourceNotFoundException message is emulator-authored.
  AWS: Smithy: GetIdMappingTable is GET /memberships/{membershipIdentifier}/idmappingtables/{idMappingTableIdentifier} and declares ResourceNotFoundException (errorKind client, httpError 404); the error shape requires `message`, `resourceId` and `resourceType`. Recorded response: 404 with message "The ID mapping table: <idMappingTableIdentifier> does not exist for membership: <membershipIdentifier>. Confirm the ID mapping table exists and try again." Its FIXED text is "The ID mapping table: ", " does not exist for membership: " and the whole remediation sentence "Confirm the ID mapping table exists and try again."; the only VARIABLE parts are the ID mapping table identifier and the membership identifier, both taken verbatim from the request path.
  Emulator: 404 with "No ID mapping table found with id <idMappingTableIdentifier> for membership <membershipIdentifier>" — the same two facts in the emulator's own word order, with the "ID mapping table" subject moved, the colons dropped, no remediation sentence and no terminating period.
  Why: a client or test that keys on AWS's not-found sentence, or that surfaces AWS's remediation instruction to an operator, does not recognise the emulator's refusal and loses the instruction telling it to confirm the table exists.
  Fix: the ResourceNotFoundException message template in the GetIdMappingTable handler's lookup path.
  Traces: cleanrooms-id-mapping-table-lifecycle#task#19.

Related but NOT covering cause 2: the open issue 20261209T181751Z-cleanrooms-resourcenotfoundexception-messages-are-emulator-authored-on-three.md bundles the same class of defect for GetConfiguredTableAssociation, UpdateConfiguredTableAssociationAnalysisRule and GetSchema only — GetIdMappingTable's template is not among its causes and is not closed by it.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout.

Cause 1 — cleanrooms-protected-job-cancel-settles-cancelled#task#19, ListProtectedJobs, 200 -> 200:
  expected $.protectedJobs[0]: {'createTime': <generated>, 'id': <the job id captured from the start step>, 'jobComputePayerAccountId': '000000000000', 'membershipArn': 'arn:aws:cleanrooms:us-west-2:000000000000:membership/789f8f1a-66ae-47c4-a910-d6ac31981d3d', 'membershipId': '789f8f1a-66ae-47c4-a910-d6ac31981d3d', 'receiverConfigurations': [{'analysisType': 'DIRECT_ANALYSIS', 'configurationDetails': {'directAnalysisConfigurationDetails': {'receiverAccountIds': ['000000000000']}}}], 'status': 'CANCELLED'}
  actual   $.protectedJobs[0]: missing (the list is empty)

Cause 2 — cleanrooms-id-mapping-table-lifecycle#task#19, GetIdMappingTable, 404 -> 404 with only $.message diverging:
  expected $.message: "The ID mapping table: cf70f8e2-71b4-4031-b7ce-e3a817e6a32e does not exist for membership: 380a9f24-acf2-4e2d-8f86-792a7d2b5f90. Confirm the ID mapping table exists and try again."
  actual   $.message: "No ID mapping table found with id cf70f8e2-71b4-4031-b7ce-e3a817e6a32e for membership 380a9f24-acf2-4e2d-8f86-792a7d2b5f90"

The account id, membership id, job id and table id above are this run's values. The requirement is the presence and shape of the summary element (cause 1) and the fixed text plus the placement of the request-derived identifiers (cause 2), never these literals.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: create a collaboration and membership, StartProtectedJob in that membership, drive the job to its terminal CANCELLED state via UpdateProtectedJob, then GET /memberships/{membershipId}/protectedJobs and inspect $.protectedJobs — the cancelled job should be listed as a ProtectedJobSummary with status CANCELLED; the emulator returns an empty list. Re-replay cleanrooms-protected-job-cancel-settles-cancelled#task#19.
3. Cause 2: GET /memberships/{membershipId}/idmappingtables/{idMappingTableId} for an ID mapping table identifier that does not exist in that membership (e.g. one that was just deleted) and compare $.message of the 404 against AWS's sentence. Re-replay cleanrooms-id-mapping-table-lifecycle#task#19.
