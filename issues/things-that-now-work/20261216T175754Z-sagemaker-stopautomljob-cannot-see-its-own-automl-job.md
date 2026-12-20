Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-automl-job-stop-lifecycle
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-automl-job-stop-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|StopAutoMLJob|2xx->4xx|$
Issue-Key: sagemaker|StopAutoMLJob|2xx->4xx|status
Issue-Key: sagemaker|StopAutoMLJob|4xx->4xx|$.__type
Issue-Key: sagemaker|StopAutoMLJob|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 9b96871596662865eaed576e10decae326292b35

# sagemaker StopAutoMLJob cannot see its own AutoML job and refuses every stop with ResourceNotFound

> _Note: this issue was identified against the code base at commit `9b96871596662865eaed576e10decae326292b35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopAutoMLJob

## Description
StopAutoMLJob never resolves an AutoML job that the same emulator created and describes, so both the success path and the terminal-state refusal path come back as ResourceNotFound. Two causes, both on sagemaker, both on StopAutoMLJob.

Cause 1 of 2: stopping an existing, non-terminal AutoML job is refused 400 ResourceNotFound instead of succeeding with an empty 200.
AWS: Smithy com.amazonaws.sagemaker#StopAutoMLJob takes required input AutoMLJobName (AutoMLJobName, @length 1..32, pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,31}$), has output Unit (an empty body) and declares exactly one error, ResourceNotFound (client, httpError 400). For a job name that names a job in the account/region and is not yet terminal, AWS answers HTTP 200 with an empty JSON body {} and moves the job toward Stopped; ResourceNotFound is reserved for a name that identifies no AutoML job at all.
Emulator: answers HTTP 400 with body {'__type': 'ResourceNotFound', 'Message': "Amazon SageMaker can't find an AutoML job called <AutoMLJobName>."} for a job the preceding fixture steps created via CreateAutoMLJobV2 and that DescribeAutoMLJobV2 in the same fixture returns. So the status itself diverges (expected 200, got 400) and a body is returned where AWS returns none. Hypothesis: the stop handler looks the job up in a different store/key space than the one CreateAutoMLJobV2 writes (for example the V1 AutoML job table, or a name-vs-ARN keyed index), so the lookup never hits.
Why: a client cannot cancel an AutoML job at all. Every SDK stop call raises ResourceNotFoundException, so cost-control and abort paths (stop-on-budget, stop-and-recreate, teardown in test harnesses) fail hard, and a client that treats ResourceNotFound as 'the job is already gone' concludes the job no longer exists while the emulator still runs/holds it.
Fix: the StopAutoMLJob handler's resource resolution must look the job up in the same AutoML job state that CreateAutoMLJobV2/DescribeAutoMLJobV2 use, and on a hit transition the job's status and return an empty 200 body.
Traces: sagemaker-automl-job-stop-lifecycle#task#6.

Cause 2 of 2: stopping an AutoML job that has already reached a terminal state returns ResourceNotFound instead of ValidationException with AWS's terminal-state text.
AWS: recorded behavior only for the error selection — the model binds only ResourceNotFound to StopAutoMLJob, and the recording shows AWS answering HTTP 400 with __type ValidationException (a service-common error) and the message "You can't stop the <AutoMLJobName> AutoML job because it has already reached a terminal state." The fixed text is "You can't stop the " ... " AutoML job because it has already reached a terminal state."; the only variable part is <AutoMLJobName>, taken verbatim from the request.
Emulator: HTTP 400 with __type 'ResourceNotFound' and Message "Amazon SageMaker can't find an AutoML job called <AutoMLJobName>." — wrong error code and wrong message, the same not-found answer as Cause 1, because the lookup fails before any state check can run.
Why: a client distinguishes 'job already finished, nothing to stop' (benign, ValidationException) from 'job does not exist' (a bug in its own bookkeeping) by the error code. Against the emulator a stop issued just after a job completes is reported as a missing resource, so idempotent stop-then-poll loops and teardown logic take the wrong branch.
Fix: once Cause 1's resolution is fixed, the StopAutoMLJob handler must classify a resolved-but-terminal job as ValidationException with the message above, interpolating only the requested job name; only a genuinely unknown name keeps ResourceNotFound.
Traces: sagemaker-automl-job-stop-lifecycle#task#10.

Neither cluster is owned by an open issue. The open 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md concerns AutoML executions never performing work (terminal status/progression), not StopAutoMLJob's inability to resolve the job, and carries neither this operation nor these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up). Two unowned mismatch clusters, service sagemaker, operation StopAutoMLJob, fixture sagemaker-automl-job-stop-lifecycle:

Cause 1 — divergence_key service=sagemaker|StopAutoMLJob|status=200->400|keys=$,status, step task#6, affected_count 1.
  status: expected 200, got 400
  $: value_mismatch
    expected: {}
    actual:   {'__type': 'ResourceNotFound', 'Message': "Amazon SageMaker can't find an AutoML job called sim2real-probe-aml-e319d4fc."}

Cause 2 — divergence_key service=sagemaker|StopAutoMLJob|status=400->400|keys=$.__type,$.message, step task#10, affected_count 1.
  $.__type: value_mismatch (expected 'ValidationException', got 'ResourceNotFound')
  $.message: value_mismatch
    expected: "You can't stop the sim2real-probe-aml-e319d4fc AutoML job because it has already reached a terminal state."
    actual:   "Amazon SageMaker can't find an AutoML job called sim2real-probe-aml-e319d4fc."

Fixed vs variable parts of the expected message: fixed text "You can't stop the " + " AutoML job because it has already reached a terminal state."; variable part is the AutoML job name, copied from the request's AutoMLJobName. The literal name sim2real-probe-aml-e319d4fc is this run's generated value and is not a requirement.

Smithy citation (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): StopAutoMLJob — input StopAutoMLJobRequest{AutoMLJobName required, AutoMLJobName @length 1..32, pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,31}$}, output Unit (empty body), errors: ResourceNotFound (client, httpError 400, defaulted). ValidationException is the service-common error the recording shows for the terminal-state case.

## Steps to Reproduce
1. Boot the emulator and point a sagemaker client at it (region us-west-2).
2. Create an AutoML job with CreateAutoMLJobV2 (name <=32 chars, an S3 input channel, an output path and a RoleArn).
3. Confirm the emulator holds it: DescribeAutoMLJobV2(AutoMLJobName=<name>) returns 200.
4. Cause 1: call StopAutoMLJob(AutoMLJobName=<name>) while the job is not terminal. Observe HTTP 400 __type ResourceNotFound ("Amazon SageMaker can't find an AutoML job called <name>.") instead of HTTP 200 with an empty body {}.
5. Let the job reach a terminal status (Completed/Failed/Stopped), then call StopAutoMLJob(AutoMLJobName=<name>) again.
6. Cause 2: observe HTTP 400 __type ResourceNotFound again, instead of __type ValidationException with message "You can't stop the <name> AutoML job because it has already reached a terminal state.".
7. Or replay fixture sagemaker-automl-job-stop-lifecycle and inspect steps task#6 and task#10.
