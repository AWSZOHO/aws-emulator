Issue-Source: trace-sweep-divergence
Issue-Trace: tuning-job-lists-its-training-jobs
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: tuning-job-lists-its-training-jobs sagemaker-serverless-endpoint-listed sagemaker-serverless-endpoint-update-to-second-config sagemaker-train-host-and-invoke-xgboost-model
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.AlgorithmSpecification.EnableSageMakerMetricsTimeSeries
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.EnableInterContainerTrafficEncryption
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.EnableManagedSpotTraining
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.EnableNetworkIsolation
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.FinalMetricDataList[*]
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.HyperParameters._tuning_objective_metric
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.InputDataConfig[*].CompressionType
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.InputDataConfig[*].RecordWrapperType
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.OutputDataConfig.CompressionType
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.OutputDataConfig.KmsKeyId
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.SecondaryStatusTransitions[*]
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.WarmPoolStatus
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.WarmPoolStatus.Status
Issue-Key: sagemaker|DescribeEndpoint|2xx->2xx|$.ProductionVariants[*].DeployedImages[*].ResolvedImage
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 9b96871596662865eaed576e10decae326292b35

# sagemaker describe projections diverge: tuning-launched training-job members omitted, endpoint ResolvedImage names an unserved registry

> _Note: this issue was identified against the code base at commit `9b96871596662865eaed576e10decae326292b35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTrainingJob

## Description
Two describe-response projections in sagemaker omit or misreport members AWS returns. Both are status-200 responses whose shape is wrong, so a client sees success and then reads nothing (or something unreachable) where AWS gives it a value.

Cause 1 of 2: DescribeTrainingJob on a training job launched by a hyperparameter tuning job never converges to AWS's response shape — a whole family of modeled members is absent.
AWS: Smithy com.amazonaws.sagemaker#DescribeTrainingJobResponse models AlgorithmSpecification (AlgorithmSpecification$EnableSageMakerMetricsTimeSeries), EnableNetworkIsolation / EnableInterContainerTrafficEncryption / EnableManagedSpotTraining (all Boolean), InputDataConfig (list of Channel, each with CompressionType and RecordWrapperType), OutputDataConfig (with CompressionType and KmsKeyId), SecondaryStatusTransitions (list of SecondaryStatusTransition, doc: "A history of all of the secondary statuses that the training job has transitioned through."), FinalMetricDataList (list of MetricData, @length 0..40, doc: "A collection of MetricData objects that specify the names, values, and dates and times that the training algorithm emitted to Amazon CloudWatch."), WarmPoolStatus (doc: "The status of the warm pool associated with the training job.") and HyperParameters (map). For a tuning-launched training job AWS returns the job with those members populated — including the tuning-injected hyperparameter _tuning_objective_metric, the channel-level CompressionType/RecordWrapperType defaults, the Enable* booleans, the full SecondaryStatusTransitions history, FinalMetricDataList once metrics are emitted, and WarmPoolStatus.Status — and reaches that terminal shape within the recording's polling window. Status 200, no error involved.
Emulator: the replay polls DescribeTrainingJob for 180s and the response never matches: the diff reports '$: poll capped at 180s' plus missing/wrong $.AlgorithmSpecification.EnableSageMakerMetricsTimeSeries, $.EnableInterContainerTrafficEncryption, $.EnableManagedSpotTraining, $.EnableNetworkIsolation, $.FinalMetricDataList[0], $.HyperParameters._tuning_objective_metric, $.InputDataConfig[0].CompressionType, $.InputDataConfig[0].RecordWrapperType, $.InputDataConfig[1].CompressionType, $.InputDataConfig[1].RecordWrapperType, $.OutputDataConfig.CompressionType, $.OutputDataConfig.KmsKeyId, $.SecondaryStatusTransitions[0], [1], [3], [4], $.WarmPoolStatus and $.WarmPoolStatus.Status. Status is 200 on both sides, so this is purely a response-projection/state gap, not a routing or auth failure.
Why: tuning workflows read exactly these members. A client picks the best trial by reading FinalMetricDataList, audits the trial's objective via HyperParameters._tuning_objective_metric, waits on SecondaryStatusTransitions/WarmPoolStatus to decide when the instance pool is reusable, and reproduces a trial by replaying InputDataConfig/OutputDataConfig verbatim (including CompressionType, RecordWrapperType and the output KmsKeyId). Against the emulator each of those reads returns None, so best-trial selection, metric-based promotion and config round-tripping all break silently, and any poll that waits for the terminal shape hangs until it times out.
Fix: the DescribeTrainingJob handler's response projection must emit these members for a tuning-launched job — the Enable* booleans and the channel/output defaults from the stored training-job record (defaulting rather than omitting), _tuning_objective_metric from the tuning job's objective when the job was launched by one, and SecondaryStatusTransitions/FinalMetricDataList/WarmPoolStatus from the job's recorded state progression. The underlying state must also advance the tuning-launched job through its secondary statuses so the terminal shape is reachable.
Traces: tuning-job-lists-its-training-jobs#task#11.

Cause 2 of 2: DescribeEndpoint's ProductionVariants[].DeployedImages[].ResolvedImage announces a container-registry host the emulator does not serve.
AWS: Smithy com.amazonaws.sagemaker#DeployedImage models SpecifiedImage ("The image path you specified when you created the model"), ResolvedImage ("The specific digest path of the image hosted in this ProductionVariant") and ResolutionTime, both image members targeting ContainerImage (@length 0..255, pattern ^[\\S]+$). AWS resolves ResolvedImage from the model's SpecifiedImage, preserving its registry and repository components byte-for-byte and replacing only the mutable tag with '@sha256:<digest>'. The host component is therefore whatever registry the client named when it created the model; it is never an address the SageMaker API substitutes.
Emulator: the replay classifies $.ProductionVariants[0].DeployedImages[0].ResolvedImage as 'host_not_own' on every DescribeEndpoint of a hosted endpoint — the emulator announces a registry host it does not own or serve in that member rather than projecting the registry/repository prefix of the model's stored SpecifiedImage. Status 200 on both sides; 3 steps across 3 fixtures.
Why: a client reads ResolvedImage to pin or audit what is actually serving traffic — it feeds <registry>/<repository>@<digest> to `docker pull` or to ECR BatchGetImage/DescribeImages and compares the prefix against the image it deployed. Against the emulator that comparison fails and the announced host is not reachable through the emulator at all, so digest pinning, provenance auditing and image-drift detection break, and a client that follows the announced host leaves the emulator.
Fix: the DescribeEndpoint handler's ProductionVariants/DeployedImages projection must build ResolvedImage from the stored model container's SpecifiedImage, keeping its registry/repository component and appending only the resolved '@sha256:<digest>'; exempt image-path members from the response serializer's host-substitution pass so no address the emulator does not serve is announced. This is the same fault class as the open 20261216T011254Z-sagemaker-describeimageversion-serves-a-containerimage-registry-host-the.md (DescribeImageVersion$ContainerImage) and the behavioral 20261212T115324Z-sagemaker-describeendpoint-s-deployedimages-resolvedimage-reports-the-emulator--r2.md, but the replay marks this cluster unowned — neither carries this fixture/step pair — so it is not covered by them and should be fixed with them by exempting image paths service-wide.
Traces: sagemaker-serverless-endpoint-listed#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, score 88.4%). Two unowned mismatch clusters, service sagemaker:

Cause 1 — divergence_key service=sagemaker|DescribeTrainingJob|status=200->200|keys=$,$.AlgorithmSpecification.EnableSageMakerMetricsTimeSeries,$.EnableInterContainerTrafficEncryption,$.EnableManagedSpotTraining,$.EnableNetworkIsolation,$.FinalMetricDataList[0],$.HyperParameters._tuning_objective_metric,$.InputDataConfig[0].CompressionType,$.InputDataConfig[0].RecordWrapperType,$.InputDataConfig[1].CompressionType,$.InputDataConfig[1].RecordWrapperType,$.OutputDataConfig.CompressionType,$.OutputDataConfig.KmsKeyId,$.SecondaryStatusTransitions[0],$.SecondaryStatusTransitions[1],$.SecondaryStatusTransitions[3],$.SecondaryStatusTransitions[4],$.WarmPoolStatus,$.WarmPoolStatus.Status — fixture tuning-job-lists-its-training-jobs, step task#11, expected_status 200, actual_status 200, affected_count 1.
  detail: '$: poll capped at 180s' — the expected response carries AlgorithmSpecification.MetricDefinitions, the Enable* booleans, populated InputDataConfig/OutputDataConfig channels, SecondaryStatusTransitions, FinalMetricDataList and WarmPoolStatus; the emulator's response never reaches that shape within the window and the listed members are absent.
  Requirement: presence and population of the listed modeled members on a 200 DescribeTrainingJob for a tuning-launched job. Per-run values (job names, timestamps, metric values, digests, the generated objective value) are not requirements.

Cause 2 — divergence_key service=sagemaker|DescribeEndpoint|status=200->200|keys=$.ProductionVariants[0].DeployedImages[0].ResolvedImage — fixture sagemaker-serverless-endpoint-listed, step task#10, expected_status 200, actual_status 200, affected_count 3.
  $.ProductionVariants[0].DeployedImages[0].ResolvedImage: host_not_own
    expected: '<shaped-not-asserted>' (presence/shape asserted, value not)
    actual:   '246618743249.dkr.ecr.us-west-2.amazonaws.com/sagemaker-xgboost@sha256:33e9f25acfd0ac81e93a08918ea1d25b5344d0f05f05afecbcae4817e2d360dc' — flagged host_not_own: the emulator announced a registry host it does not own/serve.
  Affected: sagemaker-serverless-endpoint-listed#task#10, sagemaker-serverless-endpoint-update-to-second-config#task#14, sagemaker-train-host-and-invoke-xgboost-model#task#11.
  Fixed vs variable: the requirement is the form <registry-host>/<repository>@sha256:<digest> whose registry host is the one carried in the model's SpecifiedImage. The account id, region, repository name and digest shown are per-run values from the request and state, not requirements; the defect is the announced host.

Smithy citations (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): DescribeTrainingJobResponse members AlgorithmSpecification, EnableNetworkIsolation/EnableInterContainerTrafficEncryption/EnableManagedSpotTraining (Boolean), InputDataConfig (list of Channel, @length 1..20), OutputDataConfig, SecondaryStatusTransitions, FinalMetricDataList (@length 0..40), WarmPoolStatus, HyperParameters (map @length 0..100). DeployedImage members SpecifiedImage/ResolvedImage (ContainerImage @length 0..255, pattern ^[\\S]+$), ResolutionTime.

## Steps to Reproduce
Cause 1 (DescribeTrainingJob):
1. Boot the emulator and point a sagemaker client at it (region us-west-2).
2. CreateHyperParameterTuningJob with a built-in algorithm (e.g. xgboost), two input channels (train/validation), an OutputDataConfig S3 path and integer/continuous parameter ranges.
3. Wait for the tuning job to launch a training job, then ListTrainingJobsForHyperParameterTuningJob and take a TrainingJobName.
4. Poll DescribeTrainingJob(TrainingJobName=<that job>) until the job is terminal.
5. Observe the response never carries AlgorithmSpecification.EnableSageMakerMetricsTimeSeries, EnableNetworkIsolation, EnableInterContainerTrafficEncryption, EnableManagedSpotTraining, HyperParameters['_tuning_objective_metric'], InputDataConfig[*].CompressionType / RecordWrapperType, OutputDataConfig.CompressionType / KmsKeyId, SecondaryStatusTransitions, FinalMetricDataList or WarmPoolStatus (polling caps out at 180s against the recorded shape), although status is 200.

Cause 2 (DescribeEndpoint):
6. CreateModel with a PrimaryContainer Image in ECR registry form <account>.dkr.ecr.us-west-2.amazonaws.com/<repository>:<tag>, then CreateEndpointConfig and CreateEndpoint; wait for EndpointStatus InService.
7. Call DescribeEndpoint(EndpointName=<name>) and read ProductionVariants[0].DeployedImages[0].ResolvedImage.
8. Observe its registry host is not the host of the model's SpecifiedImage and names a registry the emulator does not serve (replay verdict host_not_own). Equivalent assertion: ResolvedImage.split('/')[0] == SpecifiedImage.split('/')[0].
9. Or replay fixtures tuning-job-lists-its-training-jobs (step task#11) and sagemaker-serverless-endpoint-listed (step task#10, also sagemaker-serverless-endpoint-update-to-second-config#task#14 and sagemaker-train-host-and-invoke-xgboost-model#task#11).
