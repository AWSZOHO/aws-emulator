Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-hyperparameter-tuning-job-lifecycle
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-hyperparameter-tuning-job-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DeleteHyperParameterTuningJob|2xx->4xx|$
Issue-Key: sagemaker|DeleteHyperParameterTuningJob|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 40fe90adf792742b13cc49928526afc48e5597b6

# sagemaker DeleteHyperParameterTuningJob refuses 400 ResourceNotFound where AWS answers 200 with an empty body

> _Note: this issue was identified against the code base at commit `40fe90adf792742b13cc49928526afc48e5597b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteHyperParameterTuningJob

## Description
Cause 1 of 1: DeleteHyperParameterTuningJob answers a 400 client refusal for a tuning-job name the emulator's store does not resolve, where AWS completes the delete with an empty 200 body.

AWS: DeleteHyperParameterTuningJob "deletes only the tuning job entry that was created in SageMaker when you called the CreateHyperParameterTuningJob API" (Smithy: DeleteHyperParameterTuningJob documentation). The modeled surface is Smithy: DeleteHyperParameterTuningJob input DeleteHyperParameterTuningJobRequest {HyperParameterTuningJobName @required, @length 1..32, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,31}$}, output smithy.api#Unit, errors: [] — this operation declares NO error at all, unlike DescribeHyperParameterTuningJob and StopHyperParameterTuningJob beside it, which both declare ResourceNotFound (httpError 400). Recorded behavior confirms the modeled shape: the step's recorded response is HTTP 200 with the empty JSON body {} for the DeleteHyperParameterTuningJob call on that step's tuning-job name. So the delete of a tuning-job name is answered 200/{} on this path, and the service states no not-found fact for it.

Emulator: the step is answered HTTP 400 with body {"__type": "ResourceNotFound", "Message": "Amazon SageMaker can't find a tuning job called <HyperParameterTuningJobName>. Type another name."} — fixed text "Amazon SageMaker can't find a tuning job called " + the name exactly as the request spelled it + ". Type another name.", the name being the only variable part (the recording's run used sim2real-probe-hpojob-9e95c6b0; that value is a per-run fixture name, not part of the requirement). The handler deliberately widens a non-modeled error onto this operation: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/delete_hyper_parameter_tuning_job.rs declares #[smithy_macros::operation_error("com.amazonaws.sagemaker#DeleteHyperParameterTuningJob", extra_errors = ["ResourceNotFound"])] and returns that error whenever store.tuning_jobs.remove(entity_key(name)) yields None.

Hypothesis: either the widening is simply wrong for this operation (AWS's delete of a tuning-job entry it cannot resolve is answered 200 with no body, so there is no not-found status to report), or the entry the fixture created earlier in the same lifecycle is no longer in state.tuning_jobs by the time the delete runs. Both land in the same place: the delete must answer 200 with an empty body on this path, as the model (no errors, Unit output) and the recording both state.

Why: a client that deletes a tuning job — a teardown step, a retried delete, or any cleanup that runs after the entry is already gone — gets a hard 400 ResourceNotFound from the emulator where AWS returns success. SDK calls raise a modeled exception that AWS never raises for this operation (no error is even modeled, so strict clients see an undeclared error shape), so lifecycle and cleanup paths abort instead of completing, and the tuning-job lifecycle cannot be driven to its end against the emulator.

Fix: the DeleteHyperParameterTuningJob handler and its error channel — drop the ResourceNotFound widening from this operation's error enum and have the handler answer the modeled empty Unit output (SUCCESS_STATUS 200) when the store holds no entry under the folded name; if the entry is instead being lost between create and delete, the tuning-job slice of the service state is the second place to check.

Traces: sagemaker-hyperparameter-tuning-job-lifecycle#task#3 (DeleteHyperParameterTuningJob, expected 200 {}, got 400 ResourceNotFound).

No open issue carries this replay key: the replay report lists this cluster with an empty owned_by and an empty stub_path. The neighbouring open sagemaker issues 20261210T034307Z-sagemaker-describe-list-stop-and-delete-refusals-use.md (refusal WORDING on describe/list/stop/delete) and 20261210T034307Z-sagemaker-stop-and-delete-transitions-leave-the-resource.md (stop/delete transitions) do not cover it: this is not a wording or transition difference but a status-class divergence — a refusal on an operation AWS answers 200 for.

## Evidence
Fixture sagemaker-hyperparameter-tuning-job-lifecycle, step task#3, operation DeleteHyperParameterTuningJob (service sagemaker).

Expected (recorded AWS): status 200, body {}.
Actual (emulator): status 400, body {"__type": "ResourceNotFound", "Message": "Amazon SageMaker can't find a tuning job called sim2real-probe-hpojob-9e95c6b0. Type another name."}.
Replay verdict: mismatch — divergence_key service=sagemaker|DeleteHyperParameterTuningJob|status=200->400|keys=$,status; detail: "status: expected 200, got 400" and "$: value_mismatch (expected {}, got {'__type': 'ResourceNotFound', 'Message': ...})".

Model evidence: Smithy DeleteHyperParameterTuningJob — output smithy.api#Unit, errors: [] (no modeled error); ResourceNotFound is modeled only on DescribeHyperParameterTuningJob and StopHyperParameterTuningJob.
Code evidence: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/delete_hyper_parameter_tuning_job.rs lines 112-119 (extra_errors = ["ResourceNotFound"]) and lines 185-204 (returns ResourceNotFound when store.tuning_jobs.remove(entity_key(name)) is None).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture sagemaker-hyperparameter-tuning-job-lifecycle and let it run to step task#3.
3. Equivalently by hand: POST SageMaker.DeleteHyperParameterTuningJob with {"HyperParameterTuningJobName": "<a tuning-job name the store does not resolve, e.g. one already deleted>"}.
4. Observe HTTP 400 with __type ResourceNotFound and the message "Amazon SageMaker can't find a tuning job called <name>. Type another name."; AWS answers HTTP 200 with an empty body {}.
