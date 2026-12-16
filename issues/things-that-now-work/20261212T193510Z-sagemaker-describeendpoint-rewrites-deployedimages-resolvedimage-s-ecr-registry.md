Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-runtime-response-stream-echo-payload-parts
Issue-Step: setup#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-runtime-response-stream-echo-payload-parts
Issue-Shape-Id: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Key: sagemaker|DescribeEndpoint|2xx->2xx|$.ProductionVariants[*].DeployedImages[*].ResolvedImage
Issue-Finder-Service: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Trace-Services: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Commit: 6fa73c976b2ddfd4099659bac5b9b6a50d571014

# sagemaker DescribeEndpoint rewrites DeployedImages.ResolvedImage's ECR registry host to the emulator's own address

> _Note: this issue was identified against the code base at commit `6fa73c976b2ddfd4099659bac5b9b6a50d571014`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEndpoint

## Description
Cause 1 of 1: DescribeEndpoint's ProductionVariants[].DeployedImages[].ResolvedImage is passed through the emulator's endpoint-host rewriting, so the ECR registry hostname in the resolved image path is replaced by the emulator's own listener address. ResolvedImage is a data value describing which image the variant is running, not an endpoint a client connects to, so it must never be host-rewritten.

AWS: Smithy com.amazonaws.sagemaker#DeployedImage documents the structure as "Gets the Amazon EC2 Container Registry path of the docker image of the model that is hosted in this ProductionVariant. If you used the registry/repository[:tag] form to specify the image path of the primary container when you created the model hosted in this ProductionVariant, the path resolves to a path of the form registry/repository[@digest]." Member ResolvedImage (target ContainerImage, @length 0..255, @pattern ^[\S]+$) is "The specific digest path of the image hosted in this ProductionVariant"; SpecifiedImage is "The image path you specified when you created the model." So for a model created with PrimaryContainer.Image = <registry>/<repository>:<tag>, DescribeEndpoint must report ResolvedImage with the SAME registry and repository component as specified — for ECR, <account-id>.dkr.ecr.<region>.amazonaws.com/<repository> — with the mutable tag replaced by '@sha256:<digest>' of the manifest actually pulled. Only the tag-vs-digest suffix changes; the registry host is taken verbatim from the request's container image, never from the serving endpoint. Status 200, no error involved.

Emulator: the registry host's AWS domain is replaced by the emulator's own host:port. Replay step setup#14 of fixture sagemaker-runtime-response-stream-echo-payload-parts returned HTTP 200 with $.ProductionVariants[0].DeployedImages[0].ResolvedImage = '<account-id>.dkr.ecr.<region>.localhost:<emulator-port>/<repository>@sha256:<digest>' where the recording has '<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest>'. The digest, the account-id/region/repository components and the port are this run's values and are not the requirement; the requirement is that the domain segment following 'dkr.ecr.<region>.' is the AWS ECR domain carried in the model's PrimaryContainer.Image, not the emulator's address. The replay diff classifies this 'host_not_own' — the emulator announced its own address inside a field that is not an endpoint.

Why: a client that audits or pins what a deployed endpoint is actually running reads ResolvedImage, compares its registry/repository prefix against SpecifiedImage, and feeds the <registry>/<repository>@<digest> value to `docker pull` or to ECR DescribeImages/BatchGetImage. Against the emulator the prefix comparison fails, the value names a registry that exists only inside the emulator, and strict parsers reject it, so digest pinning, deployment-provenance auditing and image-drift detection all break even though the call succeeded with 200.

Fix: the DescribeEndpoint handler's ProductionVariants -> DeployedImages projection (and whatever records image resolution when an endpoint is brought InService) must build ResolvedImage from the stored model's PrimaryContainer.Image by keeping its registry/repository component byte-for-byte and appending only '@sha256:<digest>'. Exclude this field from the response-serializer's endpoint/host-substitution pass: the internal mirror address belongs to the image-pull path, not to the API projection.

An open BEHAVIORAL issue, 20261212T115324Z-sagemaker-describeendpoint-s-deployedimages-resolvedimage-reports-the-emulator--r2.md, reports the same root cause from the behavioral corpus, but it carries no wire replay key, so this wire divergence is not covered by it and is filed with its fixture/step binding. The two should be fixed together.

Traces: sagemaker-runtime-response-stream-echo-payload-parts#setup#14.

## Evidence
Replay divergence (verdict: mismatch), service sagemaker, operation DescribeEndpoint, fixture sagemaker-runtime-response-stream-echo-payload-parts, step setup#14. Expected status 200, actual status 200 — the status and response shape are correct; one member's value diverges.

$.ProductionVariants[0].DeployedImages[0].ResolvedImage: host_not_own
  expected: '000000000000.dkr.ecr.us-west-2.amazonaws.com/sim2real-probe-smrt-repo-1dda5940@sha256:a159646e63f2deb3cc7293e3076c6975fac362b633346fb471b7763688246d9d'
  actual:   '000000000000.dkr.ecr.us-west-2.localhost:43251/sim2real-probe-smrt-repo-1dda5940@sha256:a159646e63f2deb3cc7293e3076c6975fac362b633346fb471b7763688246d9d'

Fixed vs variable parts: the fixed requirement is the shape <registry>/<repository>@sha256:<digest> whose registry host ends in 'dkr.ecr.<region>.amazonaws.com'. The account id, region, repository name, digest and the emulator port above are per-run values from the request and state, not requirements. The defect is the substitution of 'amazonaws.com' by 'localhost:<port>'.

Smithy citation: com.amazonaws.sagemaker#DeployedImage — ResolvedImage/SpecifiedImage target ContainerImage (@length 0..255, @pattern ^[\S]+$); shape doc: "the path resolves to a path of the form registry/repository[@digest]".

## Steps to Reproduce
1. Boot the emulator and point a sagemaker client at it (region us-west-2).
2. Create an ECR repository and push/stage an image so PrimaryContainer.Image can be given in ECR registry form: <account-id>.dkr.ecr.us-west-2.amazonaws.com/<repository>:<tag>.
3. CreateModel with that PrimaryContainer.Image, then CreateEndpointConfig with a single ProductionVariant referencing the model, then CreateEndpoint and wait for EndpointStatus = InService.
4. Call DescribeEndpoint and read ProductionVariants[0].DeployedImages[0].ResolvedImage.
5. Observe the registry host's 'amazonaws.com' domain has been replaced by the emulator's own 'localhost:<port>' address, so ResolvedImage no longer shares SpecifiedImage's registry/repository prefix. AWS returns the specified registry/repository with the pulled digest appended.
6. Equivalent assertion: ResolvedImage.startswith(SpecifiedImage.rsplit(':', 1)[0] + '@sha256:').
7. Or replay fixture sagemaker-runtime-response-stream-echo-payload-parts and inspect step setup#14.
