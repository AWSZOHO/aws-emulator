Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.sagemaker-endpoint-prediction-is-deterministic-and-ordered-in-its-input
Issue-Key: sagemaker.sagemaker-endpoint-prediction-is-deterministic-and-ordered-in-its-input|run#58|AssertionError|assert deployed["ResolvedImage"].startswith(image_uri.rsplit(":", 1)[0] + "@sha256:"), (
Issue-Finder-Service: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Commit: 1c496f036bcc544b4a004e2d69d85938710c0cba

# sagemaker: DescribeEndpoint's DeployedImages.ResolvedImage reports the emulator's internal registry path instead of the specified registry/repository with the pulled digest

> _Note: this issue was identified against the code base at commit `1c496f036bcc544b4a004e2d69d85938710c0cba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpoint

## Description
Cause 1 of 1: DescribeEndpoint resolves the container image to an emulator-internal registry address, so ResolvedImage no longer names the same registry/repository as SpecifiedImage.

AWS: Smithy (com.amazonaws.sagemaker#DeployedImage) documents the structure as "Gets the Amazon EC2 Container Registry path of the docker image of the model that is hosted in this ProductionVariant. If you used the registry/repository[:tag] form to specify the image path of the primary container when you created the model hosted in this ProductionVariant, the path resolves to a path of the form registry/repository[@digest]." ResolvedImage is documented as "The specific digest path of the image hosted in this ProductionVariant" (target ContainerImage, @length 0..255, @pattern ^[\S]+$). So for a model created with PrimaryContainer.Image = <registry>/<repository>:<tag>, DescribeEndpoint must report SpecifiedImage = that exact string and ResolvedImage = <registry>/<repository>@sha256:<digest> — the SAME registry and repository as specified, with the mutable tag replaced by the immutable digest of the manifest actually pulled. The registry/repository prefix is taken from the request's container image; only the tag-vs-digest suffix changes.

Emulator: ResolvedImage is rewritten to the emulator's own image-serving endpoint and a bare repository name. For a variant created with SpecifiedImage '<xgboost-ecr-account>.dkr.ecr.<region>.amazonaws.com/xgboost:1', DescribeEndpoint returned ResolvedImage '<emulator-registry-host:port>/xgboost@sha256:<digest>' (the recorded run showed host:port form, i.e. the local mirror address, not the ECR registry of the specified image). SpecifiedImage itself was echoed correctly; only the resolved path diverges, so the two values disagree about which registry/repository is being served.

Why: a client that pins or audits the image a deployed endpoint is actually running reads ResolvedImage and expects an ECR path it can resolve, compare against its own SpecifiedImage prefix, or feed to `docker pull` / ECR DescribeImages. Against the emulator that comparison fails and the value points at an address that exists only inside the emulator, so deployment-provenance checks, drift detection and digest-pinning logic all break, and tooling that parses <registry>/<repository>@<digest> may reject the value outright.

Fix: the DescribeEndpoint handler's ProductionVariants -> DeployedImages projection (and whatever records image resolution when an endpoint is brought InService) must derive ResolvedImage by keeping the registry/repository component of the model's PrimaryContainer.Image verbatim and appending only '@sha256:<digest>', instead of substituting the internal pull address it used to fetch the image. The internal mirror address belongs to the pull path, not to the API projection.

Traces: sagemaker.sagemaker-endpoint-prediction-is-deterministic-and-ordered-in-its-input (asserts ResolvedImage.startswith(SpecifiedImage-without-tag + '@sha256:')).

## Evidence
Failing check: sagemaker.sagemaker-endpoint-prediction-is-deterministic-and-ordered-in-its-input [mismatch]

AssertionError: the endpoint must record the immutable DIGEST it actually pulled, not just the mutable tag it was given: '127.0.0.1:38413/xgboost@sha256:0c8f830ac408e6dee08445fb60392e9c3f05f790a4b3c07ec22327c08f75bcbf' for specified '433757028032.dkr.ecr.us-west-2.amazonaws.com/xgboost:1'

Expected (AWS): DescribeEndpoint -> ProductionVariants[0].DeployedImages[0] = {
  SpecifiedImage: '<registry>/<repository>:<tag>' (as given to CreateModel),
  ResolvedImage:  '<registry>/<repository>@sha256:<64-hex digest>'  # same registry/repository, tag replaced by digest
  ResolutionTime: <timestamp at which the image was resolved>
}

Actual (emulator): ResolvedImage = '<emulator-internal-registry-host:port>/<repository>@sha256:<digest>' — the registry/repository component of SpecifiedImage is discarded and replaced by the emulator's local image-serving address. (The host:port and digest shown above are this run's values and are not themselves the requirement; the requirement is that the registry/repository prefix equals SpecifiedImage's.)

Smithy citation: com.amazonaws.sagemaker#DeployedImage — members SpecifiedImage/ResolvedImage (ContainerImage, @length max 255, @pattern ^[\S]+$); shape doc: "the path resolves to a path of the form registry/repository[@digest]".

## Steps to Reproduce
1. Boot the emulator and point a sagemaker client at it in region us-west-2.
2. Stage a model artifact in S3 and CreateModel with PrimaryContainer.Image = '<xgboost-ecr-account>.dkr.ecr.us-west-2.amazonaws.com/xgboost:1' and ModelDataUrl pointing at that artifact.
3. CreateEndpointConfig with a single ProductionVariant (serverless: MemorySizeInMB 2048, MaxConcurrency 1) referencing that model, then CreateEndpoint and wait for EndpointStatus = InService.
4. Call DescribeEndpoint and read ProductionVariants[0].DeployedImages[0].
5. Observe SpecifiedImage is echoed correctly, but ResolvedImage does not start with SpecifiedImage.rsplit(':',1)[0] + '@sha256:' — it starts with the emulator's internal registry host:port instead. AWS returns the specified registry/repository with the pulled digest.

Equivalent one-liner assertion: assert ResolvedImage.startswith(SpecifiedImage.rsplit(':', 1)[0] + '@sha256:')
