Issue-Source: trace-sweep-divergence
Issue-Trace: omics-reference-import-from-s3-serves-metadata
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-reference-import-from-s3-serves-metadata
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|StartReferenceImportJob|4xx->2xx|$.message
Issue-Key: omics|StartReferenceImportJob|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: omics|StartReferenceImportJob|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: ef82e4fd9ab4e6c20d51f489842406a5b6dad737

# omics StartReferenceImportJob accepts an import into a nonexistent reference store, answering 200 where AWS answers 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `ef82e4fd9ab4e6c20d51f489842406a5b6dad737`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartReferenceImportJob

## Description
StartReferenceImportJob does not resolve its target reference store before admitting the job: a request whose referenceStoreId names no existing reference store (never created, or already deleted) is accepted and answered 200 with a created import job, where AWS refuses it 404 ResourceNotFoundException. A fixer must close ONE cause (1 in total).

Cause 1 of 1: the referenceStoreId path label is not resolved against state before the import job is created.
AWS: Smithy: StartReferenceImportJob, http POST /referencestore/{referenceStoreId}/importjob, code 200 (defaulted), endpoint hostPrefix control-storage-; input member referenceStoreId -> ReferenceStoreId is @httpLabel + @required with @length(min 10, max 36) and @pattern ^[0-9]+$; the operation's modeled errors include ResourceNotFoundException (errorKind client, httpError 404, documented "The target resource was not found in the current Region.", single @required member `message`), alongside ValidationException (400), AccessDeniedException (403), RequestTimeoutException (408), ServiceQuotaExceededException (402), ThrottlingException (429) and InternalServerException (500). A referenceStoreId that is well-formed (passes the length and digits-only constraints) but resolves to no reference store is therefore a not-found condition, not a validation one: AWS answers HTTP 404 with the restJson1 error header x-amzn-errortype naming ResourceNotFoundException and a body whose `message` is the fixed sentence "The specified reference store does not exist." — that text is entirely fixed for this error class, with no variable part interpolated from the request (the requested store id does not appear in it), as the recorded response shows. No import job is created, so no reference is materialized into any store.
Emulator: the request is answered HTTP 200 with a StartReferenceImportJobResponse body (id/referenceStoreId/roleArn/status/creationTime) — the job is created. The response carries no `message` member and no x-amzn-errortype header at all, because no error is produced: the handler never checks that the reference store resolves.
Why: a client that relies on AWS's behavior is told an import into a store that does not exist succeeded. It receives an import job id it can neither track nor correlate to a real store, and never sees the 404 that should make it create or re-resolve the reference store first; SDK retry/branching keyed on ResourceNotFoundException never fires. Worse, the wrongly-accepted job mutates state: it materializes a reference that AWS never creates, so subsequent ListReferences/GetReference on the surviving store enumerate a reference with no AWS counterpart (see the ListReferences body divergence at task#10 of the same fixture).
Fix: the StartReferenceImportJob handler in the omics reference-store component — resolve the {referenceStoreId} path label against reference-store state as the first step after input-constraint validation, and when it does not resolve return ResourceNotFoundException (404, x-amzn-errortype: ResourceNotFoundException, message "The specified reference store does not exist.") before any import job or reference is inserted into state. The other reference-store-scoped operations already perform this resolution; this handler does not.
Traces: omics-reference-import-from-s3-serves-metadata#task#7.

Already-open issues that do NOT cover this: 20261215T193636Z-omics-list-responses-diverge-from-aws-empty-item.md names this step only as a hypothesis for its cause 3 and carries the replay key for task#10 (the ListReferences body), not task#7, so the status divergence itself is left unexercised by it. 20261213T073203Z-omics-resourcenotfoundexception-messages-reword-aws-s-fixed-not.md concerns reworded 404 text on operations that DO answer 404 (UpdateRunCache, UpdateWorkflowVersion); here no 404 is produced at all. The previously filed 20261209T095419Z-omics-validation-and-not-found-paths-accept-invalid.md is RESOLVED, and this divergence still reproduces, so it is filed net-new.

## Evidence
Fixture omics-reference-import-from-s3-serves-metadata, step task#7, operation StartReferenceImportJob (POST /referencestore/{referenceStoreId}/importjob), verdict mismatch.

Expected (recorded AWS): status 404; body $.message = "The specified reference store does not exist." (fixed text for this error class, no interpolated request values); header x-amzn-errortype present (shape asserted, value not pinned) naming the restJson1 error — ResourceNotFoundException, the modeled 404 client error on this operation.

Actual (emulator): status 200; $.message missing (got None); $headers.x-amzn-errortype missing (got None). Replay detail verbatim: "status: expected 404, got 200 / $.message: missing (expected 'The specified reference store does not exist.', got None) / $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)". Divergence key: service=omics|StartReferenceImportJob|status=404->200|keys=$.message,$headers.x-amzn-errortype,status.

Smithy citations: StartReferenceImportJob errors include ResourceNotFoundException {errorKind: client, httpError: 404, members: {message: String @required}}; referenceStoreId is @httpLabel @required, @length(min 10, max 36), @pattern ^[0-9]+$ — so a well-formed-but-unknown id is a 404, not a 400.

Downstream effect in the same fixture: at task#10 ListReferences returns a second references entry produced by this wrongly-accepted import (per-run ids/names/timestamps; the requirement is the entry count).

## Steps to Reproduce
1. Replay fixture omics-reference-import-from-s3-serves-metadata against the emulator.
2. At step task#7 the fixture issues StartReferenceImportJob (POST /referencestore/{referenceStoreId}/importjob) with a well-formed referenceStoreId (digits only, length within 10..36) that names no existing reference store, plus a valid roleArn and a one-entry sources list.
3. Observe the emulator answers HTTP 200 with a StartReferenceImportJobResponse body and no x-amzn-errortype header.
4. Expected: HTTP 404 with header x-amzn-errortype naming ResourceNotFoundException and body {"message": "The specified reference store does not exist."}, and NO import job or reference created.
5. Continue to step task#10 of the same fixture: ListReferences on the reference store lists an extra reference materialized by the wrongly-accepted job, confirming the accepted request mutated state.
