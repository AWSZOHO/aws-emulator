Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.jq-service-queue-rejects-compute-environment-order
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: e75257449e26dfe32951eaf19960a479edf058d5

# batch: CreateJobQueue still accepts a SAGEMAKER_TRAINING job queue configured with computeEnvironmentOrder, so the service-queue rejection check reaches no verdict

> _Note: this issue was identified against the code base at commit `e75257449e26dfe32951eaf19960a479edf058d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJobQueue

## Description
Cause 1 of 1: a SAGEMAKER_TRAINING job queue that carries a computeEnvironmentOrder (and no serviceEnvironmentOrder) is not refused, and the check probing that refusal produces no verdict at all — its process outlives the 60 s budget and is killed.

AWS: Smithy com.amazonaws.batch#CreateJobQueue (POST /v1/createjobqueue, success 200) takes jobQueueName, priority, optional state, jobQueueType (JobQueueType enum: ECS | ECS_FARGATE | ECS_MANAGED_INSTANCES | EKS | SAGEMAKER_TRAINING) and BOTH computeEnvironmentOrder (ComputeEnvironmentOrders) and serviceEnvironmentOrder (ServiceEnvironmentOrders) as independent optional lists; modeled errors are exactly ClientException (httpError 400) and ServerException (500). The model does not state the cross-check itself, so the rule is recorded behavior only: a CreateJobQueue whose jobQueueType is SAGEMAKER_TRAINING and whose only order is a computeEnvironmentOrder is REFUSED with HTTP 400, Error.Code ClientException and Error.Message "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: <request id>". Fixed text of that message: "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: "; its only variable part is the request id of the refused call itself, taken from that response's own metadata — never a literal id copied from one run. AWS leaves no state behind: DescribeJobQueues for that name then returns an empty jobQueues list.

Emulator: the create is not refused on this ground. Nothing cross-checks jobQueueType against the kind of order supplied (the only order-shape refusal is the both-orders case), so the queue is created and a 200 with jobQueueName/jobQueueArn is returned. The check's refusal helper raises on the unexpected success, the run then stalls in the service-environment/service-queue/compute-environment teardown it must drive, and the whole check is reported as "the check timed out: its process outlived its 60s budget and was killed" — no part of the scenario is graded.

Why: a client or template that configures a SageMaker-Training queue over compute environments is told the configuration is fine, and the queue then exists in a state AWS never produces (SAGEMAKER_TRAINING with a computeEnvironmentOrder and no service environment), so service-job submission against it can never be validated. Any client asserting on the refusal — code ClientException plus that sentence, the only discriminator Batch gives — sees 200 instead, and because the scenario is killed at its budget even the positive control (a correctly shaped serviceEnvironmentOrder queue settling VALID) is left unconfirmed.

Fix: input validation in the CreateJobQueue handler — before any state is written, cross-check the requested jobQueueType against the kind of order supplied and refuse a SAGEMAKER_TRAINING queue carrying a computeEnvironmentOrder with ClientException/400 rendered through Batch's existing enveloped-sentence path, leaving no job-queue state behind. The settlement path the check drives around it (service environment and service/compute job-queue status reaching VALID/INVALID and the disable→delete teardown) must also converge promptly enough for the scenario to reach a verdict.

Related open issue that names this same scenario but did NOT carry this check's replay key, so the failure resurfaced unowned in this sweep: 20261216T173305Z-batch-createjobqueue-accepts-a-sagemaker-training-job-queue.md (and 20261209T125759Z-batch-service-job-and-job-queue-refusal-verdicts.md, which covers other CreateJobQueue/service-environment refusal faults). Neither covers this failure as filed; a fixer should close them together.

Traces: batch.jq-service-queue-rejects-compute-environment-order.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) of this checkout: 310/357 passed; service heading `batch` 274/295. Failing check `[mismatch] batch.jq-service-queue-rejects-compute-environment-order` — "the check timed out: its process outlived its 60s budget and was killed". The report marks this check neither ALREADY FILED nor OWNED.

Expected (recorded AWS), after the positive control proves the account can create a correctly shaped SAGEMAKER_TRAINING queue through serviceEnvironmentOrder:
  CreateJobQueue{jobQueueName=<name>, jobQueueType=SAGEMAKER_TRAINING, state=ENABLED, priority=1, computeEnvironmentOrder=[{order:1, computeEnvironment:<CE arn>}]}
  -> HTTP 400, Error.Code = ClientException,
     Error.Message = "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: <the refused call's request id>"
  -> DescribeJobQueues{jobQueues:[<name>]} returns an empty jobQueues list.

Actual (emulator): no such refusal; the check's `_error()` helper ("expected a rejection, but the call succeeded and returned ...") raises and the process is killed at the 60 s cap, so the check returns no verdict.

Model evidence: smithy_query(operation=CreateJobQueue) — input members computeEnvironmentOrder, serviceEnvironmentOrder and jobQueueType as quoted; errors ClientException (400) / ServerException (500); http POST /v1/createjobqueue, success 200.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateServiceEnvironment (serviceEnvironmentType=SAGEMAKER_TRAINING, capacityLimits NUM_INSTANCES) and wait for it to settle VALID/INVALID; create a SAGEMAKER_TRAINING job queue over it with serviceEnvironmentOrder (the positive control) and wait for it to settle.
3. Create an UNMANAGED, ENABLED compute environment and wait for VALID.
4. CreateJobQueue{jobQueueName=<new name>, jobQueueType=SAGEMAKER_TRAINING, state=ENABLED, priority=1, computeEnvironmentOrder=[{order:1, computeEnvironment:<that CE's ARN>}]}.
5. Observe HTTP 200 with jobQueueName/jobQueueArn instead of HTTP 400 ClientException "Error executing request, Exception : Job queues of type SAGEMAKER_TRAINING must have serviceEnvironmentOrder., RequestId: <request id>"; DescribeJobQueues for that name returns the queue instead of an empty list.
6. Re-replay batch.jq-service-queue-rejects-compute-environment-order and confirm it now reaches a verdict inside its budget.
