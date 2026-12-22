Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.jq-service-queue-rejects-compute-environment-order
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4

# batch: CreateJobQueue does not refuse a SAGEMAKER_TRAINING job queue configured with computeEnvironmentOrder, and the service-queue rejection scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJobQueue

## Description
Cause 1 of 1: a SAGEMAKER_TRAINING job queue that carries a computeEnvironmentOrder (and no serviceEnvironmentOrder) is not refused, and the check that probes that refusal produces no verdict at all — its process outlives the 60 s budget and is killed while still driving the scenario. Failing check id: batch.jq-service-queue-rejects-compute-environment-order.

AWS: Smithy com.amazonaws.batch#CreateJobQueue (POST /v1/createjobqueue, success 200) models jobQueueName and priority as required, and computeEnvironmentOrder (ComputeEnvironmentOrders), serviceEnvironmentOrder (ServiceEnvironmentOrders) and jobQueueType (JobQueueType enum) as independent optional members; the only modeled errors are ClientException (httpError 400) and ServerException (500). The model does not state the cross-check between jobQueueType and the kind of order supplied, so that rule is recorded behavior only: a CreateJobQueue whose jobQueueType is SAGEMAKER_TRAINING and whose only order is a computeEnvironmentOrder is REFUSED with HTTP 400, Error.Code ClientException and Error.Message "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: <request id>". Fixed text of that message: "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: "; its only variable part is the request id of the refused call itself, read from that response's own ResponseMetadata — never a literal id copied from one run. The refusal leaves no state: DescribeJobQueues for that name then returns an empty jobQueues list.

Emulator: the scenario reaches no verdict. The replay reports only "the check timed out: its process outlived its 60s budget and was killed" — no assertion in the check body was reached, so the positive control (a correctly shaped SAGEMAKER_TRAINING queue over serviceEnvironmentOrder settling VALID/INVALID) and the refusal itself are both ungraded. Hypothesis: the refusal is never produced, because nothing in the CreateJobQueue path cross-checks jobQueueType against the kind of order supplied — the only order-shape refusal implemented is the both-orders-present case — so the create answers 200 with jobQueueName/jobQueueArn, the check's refusal helper raises on the unexpected success, and the run is then killed at its cap inside the service-environment / service-queue / compute-environment settle-and-teardown sequence it must drive.

Why: a client or template that configures a SageMaker-Training queue over compute environments is told the configuration is fine, and a queue then exists in a state AWS never produces (SAGEMAKER_TRAINING with a computeEnvironmentOrder and no service environment), so no service job submitted against it can ever be validated. A client asserting on the refusal — ClientException plus that sentence, the only discriminator Batch gives — sees a 200 instead; and because the process is killed at its budget, the whole scenario (including whether a correctly shaped service queue settles at all) is left unconfirmed.

Fix: input validation in the CreateJobQueue handler — before any state is written, cross-check the requested jobQueueType against the kind of order supplied and refuse a SAGEMAKER_TRAINING queue carrying a computeEnvironmentOrder with ClientException/400 rendered through Batch's existing enveloped-sentence path, leaving no job-queue record behind; and the settlement path the scenario drives around it (service environment and job-queue status reaching VALID/INVALID, then disable→delete teardown) must converge promptly enough for the check to reach a verdict inside its budget.

Related open issues that name this same scenario but do NOT carry this check's replay key, so the failure resurfaced unowned in this sweep: 20261217T120127Z-batch-createjobqueue-still-accepts-a-sagemaker-training-job.md, 20261216T173305Z-batch-createjobqueue-accepts-a-sagemaker-training-job-queue.md and 20261209T125759Z-batch-service-job-and-job-queue-refusal-verdicts.md (which covers other CreateJobQueue/service-environment refusal faults). None of them covers this failure as filed; a fixer should close them together.

Traces: batch.jq-service-queue-rejects-compute-environment-order. Handler that lacks the rule: services/service-com-amazonaws-batch-awsbatchv20160810/src/ops/create_job_queue.rs lines 228–353 (only the both-orders case is refused, at lines 281–286; the queue is then stored at lines 336–355).

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) of this checkout: 311/357 passed; service heading `batch` 274/295 (21 failed). Failing check `[mismatch] batch.jq-service-queue-rejects-compute-environment-order` — "Error: the check timed out: its process outlived its 60s budget and was killed". The report marks this check neither ALREADY FILED nor OWNED.

Expected (recorded AWS), after the positive control proves a correctly shaped SAGEMAKER_TRAINING queue can be created through serviceEnvironmentOrder:
  CreateJobQueue{jobQueueName=<name>, jobQueueType=SAGEMAKER_TRAINING, state=ENABLED, priority=1, computeEnvironmentOrder=[{order:1, computeEnvironment:<CE arn>}]}
  -> HTTP 400, Error.Code = ClientException,
     Error.Message = "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: <the refused call's own request id>"
  -> DescribeJobQueues{jobQueues:[<name>]} returns an empty jobQueues list.

Actual (emulator): no verdict at all — the check's process is killed at the 60 s cap. No refusal is observed; the create is not rejected on this ground (nothing cross-checks jobQueueType against the supplied order kind), and the check's `_error()` helper ("expected a rejection, but the call succeeded and returned ...") is what the scenario trips on before being killed.

Model evidence: smithy_query(query="operation", operation="CreateJobQueue", model_path="services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json") — input members computeEnvironmentOrder (list ComputeEnvironmentOrders), serviceEnvironmentOrder (list ServiceEnvironmentOrders), jobQueueType (enum JobQueueType); errors ClientException (400) / ServerException (500); http POST /v1/createjobqueue, code 200.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateServiceEnvironment{serviceEnvironmentType=SAGEMAKER_TRAINING, state=ENABLED, capacityLimits=[{maxCapacity:4, capacityUnit:NUM_INSTANCES}]} and poll DescribeServiceEnvironments until status is VALID/INVALID.
3. CreateJobQueue{jobQueueType=SAGEMAKER_TRAINING, state=ENABLED, priority=1, serviceEnvironmentOrder=[{order:1, serviceEnvironment:<that SE arn>}]} (the positive control) and poll DescribeJobQueues until it settles VALID/INVALID.
4. CreateComputeEnvironment{type=UNMANAGED, state=ENABLED, serviceRole=<a batch.amazonaws.com role>} and poll until VALID/INVALID.
5. CreateJobQueue{jobQueueName=<new name>, jobQueueType=SAGEMAKER_TRAINING, state=ENABLED, priority=1, computeEnvironmentOrder=[{order:1, computeEnvironment:<that CE arn>}]}.
6. Observe HTTP 200 with jobQueueName/jobQueueArn instead of HTTP 400 ClientException "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: <request id>"; DescribeJobQueues for that name returns the queue instead of an empty list.
7. Re-replay batch.jq-service-queue-rejects-compute-environment-order and confirm it reaches a verdict inside its 60 s budget.
