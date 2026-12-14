Issue-Source: trace-sweep-divergence
Issue-Trace: omics-read-set-import-export-activation-jobs-complete
Issue-Step: task#13
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-read-set-import-export-activation-jobs-complete
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetReadSetActivationJob|2xx->2xx|$.sources[*].statusMessage
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: eb7481b74192a146c918ab23be23890e6e0693d4

# omics GetReadSetActivationJob reports a generic per-source status message for an already-active read set

> _Note: this issue was identified against the code base at commit `eb7481b74192a146c918ab23be23890e6e0693d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetReadSetActivationJob

## Description
Cause 1 of 1: GetReadSetActivationJob returns the wrong statusMessage on a per-source activation entry when the requested read set needed no activation.
AWS: recorded behavior only — the Smithy model (GetReadSetActivationJob, GET /sequencestore/{sequenceStoreId}/activationjob/{id}, code 200, @readonly) binds sources to ActivateReadSetSourceList of ActivateReadSetSourceItem{readSetId (required), status: ReadSetActivationJobItemStatus = NOT_STARTED|IN_PROGRESS|FINISHED|FAILED (required), statusMessage: JobStatusMessage (optional, length 1..127)} and documents statusMessage only as "The source's status message", so the model does not state the text. The recording does: when the activation job targets a read set that is already in ACTIVATING or ACTIVE state, AWS reports that source's statusMessage as the fixed sentence "No activation needed as read set is already in ACTIVATING or ACTIVE state." — the message is entirely fixed text for this outcome class, with no values taken from the request or from state. Status 200, no error code.
Emulator: the 200 body reports $.sources[0].statusMessage as "The source job has completed successfully." — a generic completion sentence emitted for every finished source, regardless of whether the source actually had to be activated or was already active.
Why: the per-source statusMessage is the only field that tells a caller WHY a source finished; a client (or an operator's console/CLI reading the activation job) cannot distinguish "this read set was restored from archive by this job" from "this read set was already active, so the job did nothing". Automation that keys off this message to decide whether an archival restore actually occurred, or that diffs the activation-job record against a recorded AWS response, reads the wrong outcome.
Fix: the GetReadSetActivationJob handler / the sequence-store activation-job state that populates each ActivateReadSetSourceItem — the per-source statusMessage must be derived from the read set's state at activation time (already ACTIVATING/ACTIVE => "No activation needed as read set is already in ACTIVATING or ACTIVE state.") rather than being a single hard-coded completion string set when the job reaches its terminal status.
Traces: omics-read-set-import-export-activation-jobs-complete#task#13.

Related but NOT covering this cause: 20261213T073203Z-omics-resourcenotfoundexception-messages-reword-aws-s-fixed-not.md covers reworded ResourceNotFoundException texts on 404 paths and carries no replay key for this 200-path source message; 20261213T073203Z-omics-read-responses-omit-members-aws-always-returns.md covers members omitted entirely, not a member present with the wrong fixed text.

## Evidence
Fixture omics-read-set-import-export-activation-jobs-complete, step task#13, operation GetReadSetActivationJob. Status: expected 200, got 200 (status agrees; the divergence is body-only). Body: $.sources[0].statusMessage — value_mismatch, expected 'No activation needed as read set is already in ACTIVATING or ACTIVE state.', got 'The source job has completed successfully.'. The whole expected string is fixed text for this outcome class; it interpolates nothing from the request or from emulator state, so it is reproducible verbatim. Smithy citation: GetReadSetActivationJobResponse.sources -> ActivateReadSetSourceList -> ActivateReadSetSourceItem.statusMessage (JobStatusMessage, optional, length 1..127), doc "The source's status message"; ActivateReadSetSourceItem.status enum ReadSetActivationJobItemStatus = [NOT_STARTED, IN_PROGRESS, FINISHED, FAILED].

## Steps to Reproduce
1. Replay fixture omics-read-set-import-export-activation-jobs-complete against the emulator.
2. The fixture imports a read set into a sequence store (so the read set is already ACTIVE), then starts a read-set activation job for it and polls it to a terminal state.
3. At step task#13 the fixture issues GetReadSetActivationJob (GET /sequencestore/{sequenceStoreId}/activationjob/{id}).
4. Observe $.sources[0].statusMessage in the 200 body: the emulator returns 'The source job has completed successfully.' while AWS returns 'No activation needed as read set is already in ACTIVATING or ACTIVE state.'
5. Expected: the per-source statusMessage states that no activation was needed because the read set was already in ACTIVATING or ACTIVE state.
