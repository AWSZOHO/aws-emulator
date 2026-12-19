Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-serverless-endpoint-listed
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-serverless-endpoint-listed sagemaker-serverless-endpoint-update-to-second-config sagemaker-train-host-and-invoke-xgboost-model training-job-delete-after-stop tuning-job-lists-its-training-jobs
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeEndpoint|2xx->2xx|$.ProductionVariants[*].DeployedImages[*].ResolvedImage
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.SecondaryStatusTransitions[*]
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# SageMaker DescribeTrainingJob and DescribeEndpoint project wrong secondary-status messages and a foreign ECR host

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpoint

## Description
Three independent divergences in what the SageMaker describe projections report for a job/endpoint the emulator itself created. Each cause must be closed separately.

Cause 1 of 3: DescribeEndpoint reports a DeployedImages[].ResolvedImage on a host the emulator does not serve.
AWS: ProductionVariants[].DeployedImages[].ResolvedImage is "the specific digest path of the image hosted in this ProductionVariant" (Smithy: DeployedImage.ResolvedImage, member doc) — i.e. the digest-pinned form of the registry path the variant actually pulls from, under the registry that is serving the image in that account and region.
Emulator: it echoes a digest path under a third-party AWS ECR host that is not the emulator's own data address — recorded as <aws-account>.dkr.ecr.<region>.amazonaws.com/sagemaker-xgboost@sha256:<digest>, flagged by the replay as host_not_own. The emulator does not serve that host; it serves its own registry endpoint.
Why: the emulator is announcing an address other than the one it is reached on. A client that takes ResolvedImage and pulls it, or that asserts the deployed image lives in the registry it pushed to, is sent out of the emulated environment entirely and either fails to resolve the host or silently reaches real AWS. ResolvedImage is the member clients read to pin exactly what is running.
Fix: the DescribeEndpoint projection / the variant's deployed-image resolution in the SageMaker crate (services/service-com-amazonaws-sagemaker-sagemaker/src/ops/describe_endpoint.rs) — resolve the image against the registry the emulator actually serves and emit the digest path under that host. The host and digest in the recording are per-environment values; the requirement is that the host be the emulator's own registry and the path be digest-pinned.
Traces: sagemaker-serverless-endpoint-listed#task#10 (cluster also covers sagemaker-serverless-endpoint-update-to-second-config#task#14 and sagemaker-train-host-and-invoke-xgboost-model#task#11).

Cause 2 of 3: DescribeTrainingJob's FIRST SecondaryStatusTransitions entry carries the wrong StatusMessage for secondary status Starting.
AWS: SecondaryStatusTransition.StatusMessage is drawn from a documented, ordered set per secondary status. Smithy: SecondaryStatusTransition.StatusMessage documentation lists, for Starting, in order — "Starting the training job.", "Launching requested ML instances.", "Insufficient capacity error from EC2 while launching instances, retrying!", "Launched instance was unhealthy, replacing it!", "Preparing the instances for training." The first Starting transition a job records therefore carries "Starting the training job"; "Preparing the instances for training" is a LATER message within the same Starting status. The fixed text is the message itself; the variable parts of the entry are Status and the StartTime/EndTime timestamps.
Emulator: the first transition is emitted as {"Status": "Starting", "StatusMessage": "Preparing the instances for training", ...} — the last Starting message instead of the first, so the "Starting the training job" transition is never emitted at all.
Why: a client that renders or logs a training job's progress shows the job as already preparing instances the instant it is submitted, and any consumer keyed on the ordered Starting sequence sees a transition list that skips its first element.
Fix: the training-job state machine's secondary-status transition recording and the DescribeTrainingJob projection (services/service-com-amazonaws-sagemaker-sagemaker/src/ops/describe_training_job.rs) — emit "Starting the training job" as the first Starting transition.
Traces: training-job-delete-after-stop#task#8.

Cause 3 of 3: DescribeTrainingJob's terminal Completed transition carries the wrong StatusMessage for a job whose resources were released on keep-alive expiry.
AWS: recorded behavior only for this particular message (the Smithy doc for SecondaryStatusTransition.StatusMessage enumerates the Starting and Training messages and notes the set is open). The recording shows the terminal transition as {"Status": "Completed", "StatusMessage": "Resource released due to keep alive period expiry"} — the message AWS uses when the job's held (warm-pool / keep-alive) resources are released, which is what actually ends the transition list. Fixed text is the message; the variable parts are the StartTime/EndTime timestamps.
Emulator: it emits {"Status": "Completed", "StatusMessage": "Training job completed", ...} for that same final transition.
Why: the transition list no longer records WHY the job's resources went away, so a client tracking warm-pool/keep-alive reuse cannot tell a keep-alive expiry from an ordinary completion and will mis-attribute instance teardown. Hypothesis: the emulator has a single hard-coded terminal message and no keep-alive release step in its transition sequence.
Fix: the training-job state machine's terminal transition (services/service-com-amazonaws-sagemaker-sagemaker/src/ops/describe_training_job.rs and the job lifecycle in the crate's state) — record the keep-alive release as the final Completed transition with its own message.
Traces: tuning-job-lists-its-training-jobs#task#11.

All three answer HTTP 200 with a correctly shaped body; the divergence is in the projected values. Timestamps, digests, account ids and generated job/endpoint names in the recording are per-run values and are not the requirement.

## Evidence
Cause 1 — sagemaker-serverless-endpoint-listed#task#10, DescribeEndpoint, 200 -> 200:
  key: $.ProductionVariants[0].DeployedImages[0].ResolvedImage
  verdict: host_not_own — expected a digest path on the emulator's own registry host, got '246618743249.dkr.ecr.us-west-2.amazonaws.com/sagemaker-xgboost@sha256:33e9f25acfd0ac81e93a08918ea1d25b5344d0f05f05afecbcae4817e2d360dc' (host/account/digest are per-run; the defect is that the host is not one the emulator serves)
  same cluster: sagemaker-serverless-endpoint-update-to-second-config#task#14, sagemaker-train-host-and-invoke-xgboost-model#task#11

Cause 2 — training-job-delete-after-stop#task#8, DescribeTrainingJob, 200 -> 200:
  key: $.SecondaryStatusTransitions[0]
  expected: {'Status': 'Starting', 'StatusMessage': 'Starting the training job', 'StartTime': <ts>, 'EndTime': <ts>}
  actual:   {'Status': 'Starting', 'StatusMessage': 'Preparing the instances for training', 'StartTime': 1797712269.177, 'EndTime': 1797712269.281}

Cause 3 — tuning-job-lists-its-training-jobs#task#11, DescribeTrainingJob, 200 -> 200:
  key: $.SecondaryStatusTransitions[4]
  expected: {'Status': 'Completed', 'StatusMessage': 'Resource released due to keep alive period expiry', 'StartTime': <ts>, 'EndTime': <ts>}
  actual:   {'Status': 'Completed', 'StatusMessage': 'Training job completed', 'StartTime': 1797712153.511, 'EndTime': 1797712153.511}

## Steps to Reproduce
Cause 1: replay sagemaker-serverless-endpoint-listed. By hand: sagemaker:CreateModel with a container image pushed to the emulator's own registry, sagemaker:CreateEndpointConfig, sagemaker:CreateEndpoint, wait for InService, then sagemaker:DescribeEndpoint(EndpointName=...). Read ProductionVariants[0].DeployedImages[0].ResolvedImage — it names an *.dkr.ecr.<region>.amazonaws.com host the emulator does not serve instead of the emulator's own registry host. Reproduces identically on sagemaker-serverless-endpoint-update-to-second-config#task#14 and sagemaker-train-host-and-invoke-xgboost-model#task#11.

Cause 2: replay training-job-delete-after-stop. By hand: sagemaker:CreateTrainingJob(...), then sagemaker:DescribeTrainingJob(TrainingJobName=...) and read SecondaryStatusTransitions[0].StatusMessage — expect 'Starting the training job'; the emulator reports 'Preparing the instances for training'.

Cause 3: replay tuning-job-lists-its-training-jobs. By hand: run a training job through to completion (the tuning-job path in the fixture), then sagemaker:DescribeTrainingJob and read the last SecondaryStatusTransitions entry — expect Status 'Completed' with StatusMessage 'Resource released due to keep alive period expiry'; the emulator reports 'Training job completed'.
