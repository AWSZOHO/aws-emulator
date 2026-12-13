Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-compilation-job-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-compilation-job-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateCompilationJob|2xx->4xx|$.CompilationJobArn
Issue-Key: sagemaker|CreateCompilationJob|2xx->4xx|status
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.CompilationEndTime
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.CompilationJobArn
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.CompilationJobName
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.CompilationJobStatus
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.CompilationStartTime
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.CreationTime
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.FailureReason
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.InferenceImage
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.InputConfig
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.LastModifiedTime
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.OutputConfig
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.RoleArn
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|$.StoppingCondition
Issue-Key: sagemaker|DescribeCompilationJob|2xx->4xx|status
Issue-Key: sagemaker|DescribeCompilationJob|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: cf0f3ad5bf78d86ef4d5c820fb25f8300622a99f

# SageMaker CreateCompilationJob refuses a valid compilation job, breaking describe and the not-found wording

> _Note: this issue was identified against the code base at commit `cf0f3ad5bf78d86ef4d5c820fb25f8300622a99f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCompilationJob

## Description
The SageMaker Neo compilation-job surface is unusable: a well-formed CreateCompilationJob is refused, so nothing is ever stored, every DescribeCompilationJob on that name refuses, and the one refusal the emulator does author uses its own wording instead of AWS's. 3 net-new causes, all on the sagemaker service.

Cause 1 of 3 — CreateCompilationJob refuses a valid request with HTTP 400 instead of creating the job.
AWS: Smithy CreateCompilationJob requires CompilationJobName (EntityName, @length 1-63, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$), RoleArn (@pattern ^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$), OutputConfig and StoppingCondition; its only modeled errors are ResourceInUse and ResourceLimitExceeded (both HTTP 400). Its output requires CompilationJobArn, matching @pattern ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:compilation-job/. A request that satisfies those constraints and names a job that does not yet exist is accepted with HTTP 200 and the minted compilation-job ARN — AWS does NOT validate the execution role's trust policy synchronously; an un-assumable role surfaces later as a FailureReason on the job (the recording's DescribeCompilationJob shows exactly that: CompilationJobStatus FAILED with an AssumeRoleException FailureReason).
Emulator: answers HTTP 400 and omits CompilationJobArn entirely, so no compilation job is created.
Why: a client cannot create a compilation job at all. Neo compilation flows (compile a model artifact, poll to FAILED/COMPLETED, read InferenceImage/ModelArtifacts) cannot even start, and a client that treats a 400 as a permanent input error will never retry.
Fix: the CreateCompilationJob handler's request validation and its state write — it must accept a constraint-satisfying request, persist the job, and return the minted ARN rather than refusing up front.
Traces: sagemaker-compilation-job-lifecycle#task#1.

Cause 2 of 3 — DescribeCompilationJob cannot read back a created job; it refuses the poll for the job's terminal state.
AWS: Smithy DescribeCompilationJob takes CompilationJobName and returns a response whose required members are CompilationJobName, CompilationJobArn, CompilationJobStatus, StoppingCondition, CreationTime, LastModifiedTime, FailureReason, ModelArtifacts, RoleArn, InputConfig and OutputConfig; its only modeled error is ResourceNotFound (HTTP 400). Recorded behavior: the describe answers HTTP 200 and the job reaches a terminal CompilationJobStatus (FAILED in the recording, with CompilationStartTime/CompilationEndTime set, the echoed InputConfig/OutputConfig/RoleArn/StoppingCondition, and a FailureReason naming the AssumeRole failure).
Emulator: answers HTTP 400 with {"__type": "ValidationException", "message": "Could not find requested job with name: <CompilationJobName>"} for the whole poll window, so none of the required output members is ever served and the status poll is capped out instead of observing a terminal state.
Why: a client that creates a compilation job and polls DescribeCompilationJob until the status is terminal never terminates — it sees a client-error refusal for a job it just created. This is the downstream half of cause 1, but it is also its own defect: a describe that finds no job must not be the steady state of the lifecycle.
Fix: the DescribeCompilationJob handler and the compilation-job state it reads — once CreateCompilationJob persists a job, the describe must serve it with every required member and drive it to a terminal CompilationJobStatus.
Traces: sagemaker-compilation-job-lifecycle#task#3.

Cause 3 of 3 — DescribeCompilationJob's genuinely-not-found refusal uses emulator wording instead of AWS's message.
AWS: recorded behavior for a describe of a deleted/never-created compilation job — HTTP 400 with the same error shape the emulator already uses, and the message "No Compilation Job with name <CompilationJobName> found". The fixed text is "No Compilation Job with name " and " found"; the single variable part is the CompilationJobName taken verbatim from the request. (Smithy models the error shape as ResourceNotFound with httpError 400 but says nothing about the text, so the text is recorded behavior only.)
Emulator: the status and error shape match, but the message is "Could not find requested job with name: <CompilationJobName>" — different fixed text, and a colon-prefixed name instead of AWS's "with name <name> found" framing.
Why: clients and test suites that match on the refusal text (log scrapers, retry/branch logic keyed on the message, assertions in customer tests) behave differently against the emulator than against AWS. The open issue "SageMaker describe, list, stop and delete refusals use emulator wording instead of AWS's" (20261210T034307Z-sagemaker-describe-list-stop-and-delete-refusals-use.md) describes the same class of defect but does not carry this step's replay key, so this cause is net-new and must be closed separately.
Fix: the DescribeCompilationJob handler's not-found refusal message template.
Traces: sagemaker-compilation-job-lifecycle#task#5.

## Evidence
Cause 1 — fixture sagemaker-compilation-job-lifecycle step task#1, CreateCompilationJob: expected HTTP 200 with $.CompilationJobArn = arn:aws:sagemaker:<region>:<account>:compilation-job/<CompilationJobName>; actual HTTP 400 with $.CompilationJobArn missing.

Cause 2 — same fixture, step task#3, DescribeCompilationJob: expected HTTP 200 with CompilationJobName, CompilationJobArn, CompilationJobStatus (terminal, FAILED in the recording), CompilationStartTime, CompilationEndTime, CreationTime, LastModifiedTime, FailureReason, InputConfig, OutputConfig, RoleArn, StoppingCondition, InferenceImage; actual HTTP 400 {"__type": "ValidationException", "message": "Could not find requested job with name: <CompilationJobName>"}, every listed member missing, and the CompilationJobStatus poll capped at 180s without ever reaching a terminal state.

Cause 3 — same fixture, step task#5, DescribeCompilationJob on a non-existent job: status 400 matches and the error shape matches; $.message diverges — expected "No Compilation Job with name <CompilationJobName> found", actual "Could not find requested job with name: <CompilationJobName>". Fixed text in AWS's message: "No Compilation Job with name " ... " found". Variable part: the CompilationJobName from the request.

## Steps to Reproduce
1. Replay fixture sagemaker-compilation-job-lifecycle against the emulator.
2. Step task#1: CreateCompilationJob with a valid 1-63 char CompilationJobName, a RoleArn matching the modeled IAM-role pattern, an InputConfig (Framework XGBOOST, an S3Uri, DataInputConfig), an OutputConfig (S3OutputLocation, TargetDevice ml_c5) and StoppingCondition{MaxRuntimeInSeconds}. Observe HTTP 400 and no CompilationJobArn where AWS answers 200 with the minted ARN.
3. Step task#3: DescribeCompilationJob with that CompilationJobName and poll for a terminal CompilationJobStatus. Observe a repeated HTTP 400 ValidationException "Could not find requested job with name: <name>" instead of a 200 carrying the job's required members and a terminal status.
4. Step task#5: DescribeCompilationJob for a compilation job that does not exist. Observe the message "Could not find requested job with name: <name>" instead of AWS's "No Compilation Job with name <name> found".
