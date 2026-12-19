Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-batch-compute-types-allowed-unknown-type
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-batch-compute-types-allowed-unknown-type
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|CreateProject|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 56c006cf0091e6f43faae55e647046e9803526a1

# CodeBuild CreateProject rejects an invalid computeTypesAllowed entry with the generic Smithy constraint message

> _Note: this issue was identified against the code base at commit `56c006cf0091e6f43faae55e647046e9803526a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
Cause 1 of 1 - CreateProject with an unusable value in buildBatchConfig.restrictions.computeTypesAllowed.

AWS: Smithy (services/service-com-amazonaws-codebuild-codebuild-20161006): CreateProject input carries buildBatchConfig -> ProjectBuildBatchConfig.restrictions -> BatchRestrictions.computeTypesAllowed -> ComputeTypesAllowed, a list whose member targets NonEmptyString (@length min 1). The list member is NOT a modeled enum, so the model itself states no value domain for it; CodeBuild validates the entries against its compute-type domain in the service and raises the modeled error InvalidInputException (httpError 400). Recorded behavior: 400 InvalidInputException whose message is the entirely fixed sentence "Compute type is invalid in AllowedComputeTypes" - no value, member path, index or constraint phrase is interpolated into it. AWS classifies any entry it cannot map to a compute type (including an empty one) as an invalid compute type rather than as a string-length violation.

Emulator: answers 400 InvalidInputException (status and error code are correct) but serves the shared Smithy constraint rendering instead: "1 validation error detected: Value '[]' at 'buildBatchConfig.restrictions.computeTypesAllowed' failed to satisfy constraint: Member must satisfy constraint: [Member must have length greater than or equal to 1]". That text is a generated constraint report - its fixed parts are the "1 validation error detected: Value '...' at '...' failed to satisfy constraint: ..." frame, and the member path and constraint clause are filled in from the shape - whereas the required message has no variable parts at all.

Why: a client that classifies the refusal by CodeBuild's documented message (log scraping, retry/no-retry classification, surfacing the reason to a user, a test asserting the service's text) does not recognise the rejection, and is told the problem is a too-short list member rather than an unrecognised compute type - the wrong remediation. It also reports the member-level @length constraint as the cause for a value whose real defect is domain membership.

Fix: CreateProject's input validation for buildBatchConfig.restrictions.computeTypesAllowed - validate each entry against the compute-type domain and raise InvalidInputException with the service's own fixed message, rather than letting the entry fall through to the generic Smithy constraint reporter.

Related but NOT covering this: open issue 20261209T141626Z-codebuild-serves-the-generic-smithy-constraint-message-instead.md records the same class of defect for ten OTHER operations (BatchDeleteBuilds, BatchGetReportGroups, BatchGetReports, DeleteBuildBatch, DeleteResourcePolicy, ListProjects, DeleteProject, DeleteReport, GetReportGroupTrend, ListSharedReportGroups). CreateProject / computeTypesAllowed is not among its causes or its replay keys, so it is filed here.

Traces: codebuild-batch-compute-types-allowed-unknown-type#task#3.

## Evidence
Replay cluster service=codebuild|CreateProject|status=400->400|keys=$.message, fixture codebuild-batch-compute-types-allowed-unknown-type step task#3: expected_status 400, actual_status 400, sole diverging key $.message.
Expected: "Compute type is invalid in AllowedComputeTypes"
Actual:   "1 validation error detected: Value '[]' at 'buildBatchConfig.restrictions.computeTypesAllowed' failed to satisfy constraint: Member must satisfy constraint: [Member must have length greater than or equal to 1]"
HTTP status (400) and error code (InvalidInputException) agree with the recording; only the message body diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture codebuild-batch-compute-types-allowed-unknown-type, step task#3: CreateProject with buildBatchConfig.restrictions.computeTypesAllowed containing an entry that is not a valid CodeBuild compute type.
3. Observe a 400 InvalidInputException whose $.message is the generic constraint sentence above instead of the service's fixed message "Compute type is invalid in AllowedComputeTypes".
