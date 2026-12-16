Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-image-version-alias-listing
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-image-version-alias-listing sagemaker-image-version-create-list-delete sagemaker-image-version-listing-order-and-pages sagemaker-image-version-update-metadata-and-aliases
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeImageVersion|2xx->2xx|$.ContainerImage
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: b013ff125d9e2a91719348cec0032a27b7378160

# sagemaker DescribeImageVersion serves a ContainerImage registry host the emulator does not own

> _Note: this issue was identified against the code base at commit `b013ff125d9e2a91719348cec0032a27b7378160`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImageVersion

## Description
Cause 1 of 1: DescribeImageVersion's ContainerImage member goes through the emulator's host-substitution pass instead of being projected verbatim from the image version's stored registry path, so the registry hostname the emulator announces in that field is not the one the recording requires and is not an address the emulator is reached on. The replay diff classifies the member 'host_not_own' on every DescribeImageVersion read of a created image version (9 steps across 5 fixtures), with status 200 on both sides: the status and the rest of the response shape are right, one member's host component is wrong.

AWS: Smithy com.amazonaws.sagemaker#DescribeImageVersionResponse$ContainerImage targets ImageContainerImage (@length 1..255) and is documented as "The registry path of the container image that contains this image version." ContainerImage is a data value naming where the version's container image lives — for an ECR-hosted image, <account-id>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest> — and AWS derives it from the BaseImage the version was created with (CreateImageVersion$BaseImage, ImageBaseImage, @length 1..255), keeping the registry and repository components byte-for-byte and resolving only the mutable tag to '@sha256:<digest>'. It is never derived from, or rewritten to, the address the SageMaker API itself is served on. Status 200, no error involved.

Emulator: the replay reports $.ContainerImage with verdict host_not_own on DescribeImageVersion — the emulator serves a registry host in that member that it does not own (the value is produced by the generic endpoint/host rewriting applied to responses rather than copied from the stored BaseImage registry path). Recorded expectation and served value for this run render as the same <account-id>.dkr.ecr.<region>.amazonaws.com/<repository>@sha256:<digest> string, so the divergence is exactly the host the emulator announces for that member, not the account id, region, repository name or digest — those are per-run values from the request and state and are not the requirement. The requirement is that the host segment of ContainerImage is the registry host carried in the version's BaseImage, and that the emulator does not substitute an address of its own (or any address it does not serve) into it.

Why: a client that pins or audits what an image version actually contains reads ContainerImage and feeds <registry>/<repository>@<digest> to `docker pull` or to ECR DescribeImages/BatchGetImage, and compares its registry/repository prefix against the BaseImage it supplied. Against the emulator that prefix comparison fails and the value names a registry the emulator does not serve, so digest pinning, provenance auditing and image-drift detection all break even though the call returned 200 — and a client that follows the announced host leaves the emulator entirely.

Fix: the sagemaker DescribeImageVersion handler's response projection (and the ListImageVersions/DescribeImageVersion shared projection of the stored image-version record) must build ContainerImage from the stored BaseImage registry path, preserving its registry/repository component and appending only the resolved '@sha256:<digest>'. Exclude ContainerImage from the response serializer's endpoint/host-substitution pass: the emulator's internal mirror address belongs to the image-pull path, not to this API projection. This is the same root cause class as the open issue 20261212T193510Z-sagemaker-describeendpoint-rewrites-deployedimages-resolvedimage-s-ecr-registry.md (DescribeEndpoint's DeployedImages[].ResolvedImage) and the behavioral 20261212T115324Z-sagemaker-describeendpoint-s-deployedimages-resolvedimage-reports-the-emulator--r2.md, but neither carries this operation or this replay key, so this divergence is not covered by them; they should be fixed together by exempting image-path members from host substitution service-wide.

Traces: sagemaker-image-version-alias-listing#task#14 (representative), plus the cluster's other members sagemaker-image-version-alias-listing#task#16, sagemaker-image-version-alias-listing#task#23, sagemaker-image-version-create-list-delete#task#16, sagemaker-image-version-listing-order-and-pages#task#14, sagemaker-image-version-listing-order-and-pages#task#16, sagemaker-image-version-update-metadata-and-aliases#task#14, sagemaker-image-version-update-metadata-and-aliases#task#16, sagemaker-image-version-update-metadata-and-aliases#task#19.

## Evidence
Replay divergence (verdict: mismatch), service sagemaker, operation DescribeImageVersion, fixture sagemaker-image-version-alias-listing, step task#14. Expected status 200, actual status 200 — status and response shape are correct; one member's host component diverges. divergence_key: service=sagemaker|DescribeImageVersion|status=200->200|keys=$.ContainerImage. affected_count: 9.

$.ContainerImage: host_not_own
  expected: '000000000000.dkr.ecr.us-west-2.amazonaws.com/sim2real-probe-smimg-e247091d-repo@sha256:50ea380a721df9d74e26d4796477f31a4bd5af33c98af29f36df8727d68da713'
  actual:   same rendering, flagged host_not_own — the emulator announced a registry host it does not own/serve for this member.

Fixed vs variable parts: the fixed requirement is the shape <registry-host>/<repository>@sha256:<digest> whose registry host is the one carried in the image version's BaseImage (for ECR, '<account-id>.dkr.ecr.<region>.amazonaws.com'). The account id (000000000000), region (us-west-2), repository name (sim2real-probe-smimg-e247091d-repo), digest and any emulator port are per-run values from the request and the emulator's state, not requirements. The defect is the substitution of the registry host by one the emulator does not own.

Smithy citation: com.amazonaws.sagemaker#DescribeImageVersion — output member ContainerImage targets ImageContainerImage (@length 1..255), doc "The registry path of the container image that contains this image version."; input BaseImage targets ImageBaseImage (@length 1..255). Modeled error: ResourceNotFound (400) — not involved here.

## Steps to Reproduce
1. Boot the emulator and point a sagemaker client at it (region us-west-2).
2. Create an ECR repository and stage an image so a base image path can be given in ECR registry form: <account-id>.dkr.ecr.us-west-2.amazonaws.com/<repository>:<tag>.
3. CreateImage with a name, then CreateImageVersion with BaseImage set to that ECR registry path; wait for ImageVersionStatus = CREATED.
4. Call DescribeImageVersion(ImageName=<name>, Version=1) and read ContainerImage.
5. Observe the registry host component of ContainerImage is not the host carried in BaseImage — the emulator announces a registry address it does not serve (the replay diff classifies this 'host_not_own'). AWS returns the BaseImage registry/repository prefix verbatim with '@sha256:<digest>' appended.
6. Equivalent assertion: ContainerImage.split('/')[0] == BaseImage.split('/')[0].
7. Or replay fixture sagemaker-image-version-alias-listing and inspect step task#14 (also task#16, task#23 and the same member in sagemaker-image-version-create-list-delete, sagemaker-image-version-listing-order-and-pages and sagemaker-image-version-update-metadata-and-aliases).
