Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.inference-recommender-default-job-refused-for-model-never-created
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.inference-recommender-default-job-refused-for-model-never-created|run#25|AssertionError|assert code == "ResourceNotFound", f"the refused job name listed its steps as {code!r}: {message!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 4dee638e2dc42aa74770a96cd35d77cca441e1cc

# Implement sagemaker ListInferenceRecommendationsJobSteps: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `4dee638e2dc42aa74770a96cd35d77cca441e1cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInferenceRecommendationsJobSteps

## Description
`ListInferenceRecommendationsJobSteps` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_inference_recommendations_job_steps.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListInferenceRecommendationsJobSteps` call, so each one unblocks only when `ListInferenceRecommendationsJobSteps` works: `sagemaker.inference-recommender-default-job-refused-for-model-never-created`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_inference_recommendations_job_steps.rs`. Replaying the corpus, the emulator refused the `ListInferenceRecommendationsJobSteps` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_sagemaker_inference_recommender_default_job_refused_for_model_never_created.py", line 137, in run
    assert code == "ResourceNotFound", f"the refused job name listed its steps as {code!r}: {message!r}"
           ^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: the refused job name listed its steps as 'NotImplemented': 'operation ListInferenceRecommendationsJobSteps is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the sagemaker emulator
Call ListInferenceRecommendationsJobSteps and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
