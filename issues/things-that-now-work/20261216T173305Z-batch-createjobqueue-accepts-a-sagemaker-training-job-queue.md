Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.jq-service-queue-rejects-compute-environment-order
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: d0da2e2f3b841c46bc3322f00b0a16674373125c

# batch: CreateJobQueue accepts a SAGEMAKER_TRAINING job queue configured with computeEnvironmentOrder, so the service-queue rejection check reaches no verdict (1 cause)

> _Note: this issue was identified against the code base at commit `d0da2e2f3b841c46bc3322f00b0a16674373125c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJobQueue

## Description
Cause 1 of 1: a job queue created with jobQueueType=SAGEMAKER_TRAINING and a computeEnvironmentOrder is accepted instead of refused, and the check that probes this refusal never reaches a verdict (its process outlived the 60 s budget and was killed).

AWS: Smithy (com.amazonaws.batch#CreateJobQueue, model services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json): input carries both computeEnvironmentOrder (ComputeEnvironmentOrders) and serviceEnvironmentOrder (ServiceEnvironmentOrders) plus jobQueueType (JobQueueType: ECS | ECS_FARGATE | ECS_MANAGED_INSTANCES | EKS | SAGEMAKER_TRAINING); serviceEnvironmentOrder's own doc states "A job queue can't have both a serviceEnvironmentOrder and a computeEnvironmentOrder field", and jobQueueType's doc binds SAGEMAKER_TRAINING to service jobs that run on SageMaker Training while ECS/ECS_FARGATE/EKS are the container-compute types. Modeled error ClientException, httpError 400. Recorded behavior: CreateJobQueue with jobQueueType=SAGEMAKER_TRAINING whose only order is a computeEnvironmentOrder is REFUSED with HTTP 400, Error.Code ClientException and the message "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: <request id>". Fixed text: "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: "; the only variable part is the request id of the refused call itself, taken from that response's ResponseMetadata (never a literal id from one run). AWS also leaves NO queue behind: DescribeJobQueues for that name returns an empty jobQueues list afterwards.

Emulator: the create is not refused on this ground at all. The handler cross-checks nothing between jobQueueType and the kind of order supplied — it refuses only when BOTH orders are present, and otherwise stores the queue with the requested jobQueueType (see Traces for the file/line citation). The replayed check therefore gets a success where it expects a rejection, its helper raises, and the run then stalls in teardown past its budget, so the whole check is reported as "the check timed out: its process outlived its 60s budget and was killed" — the scenario reaches no verdict and no rejection is ever observed. (Open issue 20261209T125759Z-batch-service-job-and-job-queue-refusal-verdicts.md describes OTHER CreateJobQueue/service-environment refusal faults — the jobStateTimeLimitActions action cross-check and the DeleteServiceEnvironment/DescribeServiceEnvironments teardown refusals that make the stall worse — and owns its own replay keys; it does NOT cover the jobQueueType-vs-order cross-check described here.)

Why: a client or template that mistakenly configures a SageMaker-Training queue over compute environments is told the configuration is fine. The queue then exists in a state AWS never produces — a SAGEMAKER_TRAINING queue with a computeEnvironmentOrder and no service environment — so service-job submission against it cannot be validated, and any client that asserts on the refusal (code ClientException plus that sentence, the only discriminator Batch gives) sees a 200 instead.

Fix: CreateJobQueue input validation — before any state is written, cross-check the requested jobQueueType against the kind of order supplied, refuse a SAGEMAKER_TRAINING queue that carries a computeEnvironmentOrder (and no serviceEnvironmentOrder) with ClientException/400 and AWS's enveloped sentence, and leave no job-queue state behind. The existing envelope helper used for the "computeEnvironmentOrder is required." refusal is the right rendering path.

Traces: failing check batch.jq-service-queue-rejects-compute-environment-order. Handler to change: services/service-com-amazonaws-batch-awsbatchv20160810/src/ops/create_job_queue.rs — the order resolution and both-orders refusal at lines 255-294 and the jobQueueType derivation at lines 333-335 are where the missing cross-check belongs.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) of this checkout: 305/317 passed; batch 269/272 with check `batch.jq-service-queue-rejects-compute-environment-order` reported [mismatch] "the check timed out: its process outlived its 60s budget and was killed".

Expected (recorded AWS), after a positive control proves the account can create a correctly-shaped SAGEMAKER_TRAINING queue via serviceEnvironmentOrder:
  CreateJobQueue{jobQueueName=<name>, jobQueueType=SAGEMAKER_TRAINING, state=ENABLED, priority=1, computeEnvironmentOrder=[{order:1, computeEnvironment:<CE arn>}]}
  -> HTTP 400, x-amzn-errortype/Error.Code = ClientException,
     Error.Message = "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: <the refused call's request id>"
  -> DescribeJobQueues{jobQueues:[<name>]} then returns an empty jobQueues list.

Actual (emulator): no such refusal is produced — the handler's only order-shape refusal is the both-orders case ("A job queue can't have both a computeEnvironmentOrder and a serviceEnvironmentOrder") and the queue is created with status CREATING -> VALID carrying jobQueueType SAGEMAKER_TRAINING over the compute environment. The check's `_error()` helper raises on the unexpected success and the process is then killed at the 60 s budget while teardown retries, so the check produces no verdict at all.

Model evidence: CreateJobQueue errors = ClientException (400) / ServerException (500); members computeEnvironmentOrder, serviceEnvironmentOrder, jobQueueType as quoted above.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a SAGEMAKER_TRAINING service environment (CreateServiceEnvironment, capacityLimits NUM_INSTANCES) and a SAGEMAKER_TRAINING job queue over it with serviceEnvironmentOrder — the positive control; it must succeed and settle VALID.
3. Create an UNMANAGED, ENABLED compute environment and wait for it to reach VALID.
4. Call CreateJobQueue with jobQueueName=<new name>, jobQueueType=SAGEMAKER_TRAINING, state=ENABLED, priority=1 and computeEnvironmentOrder=[{order:1, computeEnvironment:<that CE's ARN>}].
5. Observe HTTP 200 with jobQueueArn/jobQueueName instead of HTTP 400 ClientException "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: <request id>"; DescribeJobQueues for that name then returns the queue rather than an empty list.
6. Re-replay check batch.jq-service-queue-rejects-compute-environment-order to confirm the fix.
