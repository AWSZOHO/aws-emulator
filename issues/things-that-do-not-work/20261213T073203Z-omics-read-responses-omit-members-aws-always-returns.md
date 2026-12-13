Issue-Source: trace-sweep-divergence
Issue-Trace: omics-private-workflow-and-version-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-private-workflow-and-version-lifecycle omics-run-batch-processed-then-deleted omics-run-cancel-then-delete-removes-run omics-update-workflow-persists-name-description-and-storage omics-update-workflow-version-persists-description-and-storage omics-workflow-run-completes-and-deletes omics-workflow-version-lifecycle omics-read-set-import-export-activation-jobs-complete omics-read-set-import-from-own-bucket-completes
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetWorkflow|2xx->2xx|$.main
Issue-Key: omics|GetWorkflow|2xx->2xx|$.statusMessage
Issue-Key: omics|GetWorkflow|2xx->2xx|$.storageType
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.main
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.statusMessage
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.storageType
Issue-Key: omics|GetRun|2xx->2xx|$.runMode
Issue-Key: omics|GetReadSetImportJob|2xx->2xx|$.sources[*].sourceFiles.source2
Issue-Related: 20261209T095419Z-omics-workflow-reads-omit-modeled-members-and-return-the.md
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: d5dbfef25d1e6586334a8442d899176799f99da0

# omics read responses omit members AWS always returns

> _Note: this issue was identified against the code base at commit `d5dbfef25d1e6586334a8442d899176799f99da0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkflow

## Description
The omics read serializers return a 200/201 whose body is missing members AWS populates on every such read: the workflow and workflow-version reads drop definition-derived members (main, parameterTemplate, statusMessage) and the storage selection (storageType) and tags; GetRun drops runMode; GetReadSetImportJob drops the second source-file slot of an import source. In every case the status line and the rest of the body are correct, so the defect is purely that modelled members are left out of the serialized body. Ten causes, one per diverging replay step.

Note on an existing issue: 20261209T095419Z-omics-workflow-reads-omit-modeled-members-and-return-the.md describes the same family and its digest-prefix cause appears fixed (the digest no longer diverges), but the replay does NOT report these ten steps as owned by it — each still diverges on the member keys listed below, so they are filed here rather than assumed covered.

Cause 1 of 10: GetWorkflow omits main, parameterTemplate, statusMessage and storageType.
AWS: Smithy GetWorkflowResponse models main (WorkflowMain, length 1..128), parameterTemplate (WorkflowParameterTemplate, map, length 1..2000), statusMessage (WorkflowStatusMessage) and storageType (StorageType, enum STATIC|DYNAMIC). For a private WDL workflow AWS returns main = the entry-point file name taken from the uploaded definition, parameterTemplate = one entry per input parameter parsed out of the definition, each with description and optional, statusMessage = the engine's parse report for that definition, and storageType = the workflow's storage selection, DYNAMIC when the create request named none.
Emulator: the 200 body contains none of those four members.
Why: a client that builds a run's parameters from parameterTemplate sees no parameters at all, a client that dispatches on storageType sees null instead of DYNAMIC, and the parse diagnostics AWS exposes in statusMessage are unavailable.
Fix: the GetWorkflow serializer and the workflow state it reads (the definition ingest that should derive main, parameterTemplate and statusMessage, and the stored storage selection).
Traces: omics-private-workflow-and-version-lifecycle#task#2.

Cause 2 of 10: GetWorkflowVersion omits main, parameterTemplate, statusMessage, storageType and tags.
AWS: Smithy GetWorkflowVersionResponse models main, parameterTemplate, statusMessage, storageType and tags (TagMap). AWS returns the same definition-derived members as cause 1 for the version, and returns tags as a present map — an empty object when the version carries no tags.
Emulator: all five members are absent from the 200 body.
Why: a version read cannot be used to construct a run, and absent is not the same as an empty map: SDK callers reading response.tags get null rather than an empty collection.
Fix: the GetWorkflowVersion serializer and the workflow-version state.
Traces: omics-private-workflow-and-version-lifecycle#task#6.

Cause 3 of 10: GetWorkflow omits parameterTemplate and storageType.
AWS: as cause 1 — parameterTemplate derived from the definition and storageType (DYNAMIC by default) are present on every workflow read.
Emulator: both members are absent from the 200 body.
Why: as cause 1.
Fix: the GetWorkflow serializer / workflow state.
Traces: omics-run-batch-processed-then-deleted#task#5.

Cause 4 of 10: GetWorkflow omits main and storageType.
AWS: as cause 1.
Emulator: both members are absent from the 200 body.
Why: as cause 1.
Fix: the GetWorkflow serializer / workflow state.
Traces: omics-run-cancel-then-delete-removes-run#task#5.

Cause 5 of 10: GetWorkflow omits main and statusMessage, including the fixed no-input-parameters diagnostic.
AWS: as cause 1. When the definition declares no input parameters, the recorded statusMessage begins with the fixed sentence 'No input parameters found in the workflow definition. Ensure your workflow definition contains valid parameter names or upload a parameters template to define the workflow parameters.' followed by the parsed definition outline; the outline text (file names, workflow and task names) is taken from the uploaded definition and is not fixed text.
Emulator: main and statusMessage are absent from the 200 body.
Why: a client cannot tell why the workflow exposes no parameters — the service's own explanation is dropped.
Fix: the GetWorkflow serializer and the definition-ingest step that should produce statusMessage.
Traces: omics-update-workflow-persists-name-description-and-storage#task#2 (same cluster also at task#4 and task#6 of that fixture).

Cause 6 of 10: GetWorkflowVersion omits main and statusMessage.
AWS: as causes 2 and 5 — the version read carries the entry-point file name and the same parse report.
Emulator: both members are absent from the 200 body.
Why: as cause 5.
Fix: the GetWorkflowVersion serializer / workflow-version ingest.
Traces: omics-update-workflow-version-persists-description-and-storage#task#4 (same cluster also at task#6 and task#9).

Cause 7 of 10: GetWorkflow omits parameterTemplate and statusMessage.
AWS: as causes 1 and 5; here the definition declares an input parameter, so parameterTemplate carries one entry per declared parameter with its description and optional flag.
Emulator: both members are absent from the 200 body.
Why: as cause 1 — the declared parameter is invisible to a client preparing a run.
Fix: the GetWorkflow serializer / workflow state.
Traces: omics-workflow-run-completes-and-deletes#task#5.

Cause 8 of 10: GetWorkflowVersion omits main, parameterTemplate and statusMessage.
AWS: as causes 2 and 5; the parse report also carries the engine's container-image findings for the parsed definition (the image reference quoted in it comes from the definition, not from fixed text).
Emulator: all three members are absent from the 200 body.
Why: as causes 2 and 5.
Fix: the GetWorkflowVersion serializer / workflow-version ingest.
Traces: omics-workflow-version-lifecycle#task#4.

Cause 9 of 10: GetRun omits runMode.
AWS: recorded behavior only — the on-disk Smithy GetRunResponse does not model runMode, but the recording shows AWS returning runMode on a plain run read, with the value for a run started outside a batch being 'STANDARD'. (Smithy consulted: GetRun, GET /run/{id}, output members as modelled.)
Emulator: the 200 body has no runMode member.
Why: a client that branches on how the run was dispatched reads null and cannot distinguish a standard run from any other mode.
Fix: the GetRun serializer and the run state that should record the run's mode at start.
Traces: omics-workflow-run-completes-and-deletes#task#7.

Cause 10 of 10: GetReadSetImportJob omits sources[].sourceFiles.source2 for a single-file import.
AWS: Smithy GetReadSetImportJobResponse.sources (ImportReadSetSourceList, required), whose source files are SourceFiles with required source1 and optional source2 (both S3Uri). Recorded behavior only for the value: AWS echoes the job's source files with source2 PRESENT as an empty string when the import named only one file, rather than leaving the member out.
Emulator: sourceFiles carries source1 only; source2 is absent from the 200 body.
Why: a client that reads sourceFiles.source2 to decide whether an import was paired-end gets null instead of the empty value AWS reports, so absent/empty cannot be told apart from the service's answer.
Fix: the GetReadSetImportJob serializer / the stored import-job source record.
Traces: omics-read-set-import-export-activation-jobs-complete#task#8 (same cluster also at omics-read-set-import-from-own-bucket-completes#task#7).

## Evidence
Cause 1: GetWorkflow 200 -> 200 — $.main missing (expected 'main.wdl'), $.parameterTemplate missing (expected a one-entry map, e.g. {'label': {'description': '', 'optional': True}}), $.statusMessage missing (expected the definition parse report), $.storageType missing (expected 'DYNAMIC'). The quoted file name, parameter name and report text are this recording's definition-derived values, not fixed text.
Cause 2: GetWorkflowVersion 200 -> 200 — $.main, $.parameterTemplate, $.statusMessage, $.storageType and $.tags all missing; $.tags expected {} (present-and-empty).
Cause 3: GetWorkflow 200 -> 200 — $.parameterTemplate missing, $.storageType missing (expected 'DYNAMIC').
Cause 4: GetWorkflow 200 -> 200 — $.main missing, $.storageType missing (expected 'DYNAMIC').
Cause 5: GetWorkflow 200 -> 200 — $.main missing, $.statusMessage missing; expected statusMessage starts with the fixed sentence 'No input parameters found in the workflow definition. Ensure your workflow definition contains valid parameter names or upload a parameters template to define the workflow parameters.' and continues with the parsed outline of the submitted definition.
Cause 6: GetWorkflowVersion 200 -> 200 — $.main and $.statusMessage missing (same fixed sentence plus parsed outline).
Cause 7: GetWorkflow 200 -> 200 — $.parameterTemplate missing (expected one entry for the definition's declared input parameter), $.statusMessage missing (presence asserted, value not pinned).
Cause 8: GetWorkflowVersion 200 -> 200 — $.main, $.parameterTemplate and $.statusMessage missing; expected statusMessage is the parsed outline plus the engine's container-image finding for the task's image.
Cause 9: GetRun 200 -> 200 — $.runMode missing (expected 'STANDARD').
Cause 10: GetReadSetImportJob 200 -> 200 — $.sources[0].sourceFiles.source2 missing (expected '', the empty string).

## Steps to Reproduce
1. Replay fixture omics-private-workflow-and-version-lifecycle and inspect task#2 (GetWorkflow) and task#6 (GetWorkflowVersion): the 200 bodies lack main/parameterTemplate/statusMessage/storageType (and tags on the version read).
2. Replay omics-run-batch-processed-then-deleted#task#5, omics-run-cancel-then-delete-removes-run#task#5 and omics-workflow-run-completes-and-deletes#task#5 (GetWorkflow) — each lacks the subset of parameterTemplate/storageType/main/statusMessage listed in its cause.
3. Replay omics-update-workflow-persists-name-description-and-storage#task#2 (GetWorkflow) and omics-update-workflow-version-persists-description-and-storage#task#4 plus omics-workflow-version-lifecycle#task#4 (GetWorkflowVersion) — main and statusMessage (and parameterTemplate) absent.
4. Replay omics-workflow-run-completes-and-deletes#task#7 (GetRun) — no runMode member.
5. Replay omics-read-set-import-export-activation-jobs-complete#task#8 (GetReadSetImportJob) — sources[0].sourceFiles has no source2 member.
