Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__sagemaker.create-model-refuses-tag-the-repository-does-not-hold ecr__sagemaker.create-model-refuses-image-outside-role-ecr-scope ecr__sagemaker.create-model-refused-when-repository-policy-denies-the-role
Issue-Key: ecr__sagemaker.create-model-refuses-tag-the-repository-does-not-hold|_refusal#23|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ecr__sagemaker.create-model-refuses-image-outside-role-ecr-scope|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ecr__sagemaker.create-model-refused-when-repository-policy-denies-the-role|run#26|Timeout|time.sleep(min(2 ** attempt, 15))
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 13c2401b214af345850673f5aff6c95fe05295cb

# CreateModel never resolves or authorizes PrimaryContainer.Image against ECR (2 net-new causes)

> _Note: this issue was identified against the code base at commit `13c2401b214af345850673f5aff6c95fe05295cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateModel

## Description
CreateModel in the emulator stores whatever string is handed to it in PrimaryContainer.Image. Real SageMaker resolves that image in ECR at create time and checks that the ExecutionRoleArn is actually allowed to pull it, refusing the create (and creating nothing) when either test fails. Two distinct causes, both proven by checks in this suite.

Cause 1 of 2: an image tag the ECR repository does not hold is accepted.
AWS: CreateModel resolves <account>.dkr.ecr.<region>.amazonaws.com/<repo>:<tag> in ECR. A tag that repository does not hold is refused with HTTP 400, error code ValidationException and the message `Requested image <image> not found.` — fixed text `Requested image ` ... ` not found.` with the image URI taken verbatim from PrimaryContainer.Image in the request. Smithy: CreateModel.PrimaryContainer -> ContainerDefinition.Image; the model declares only ResourceLimitExceeded for this operation, so the refusal class here is recorded behavior only (the recording shows ValidationException/400). After the refusal no model exists: DescribeModel on that name answers ValidationException with `Could not find model "<ModelName>".`. Once the tag is pushed, the identical CreateModel succeeds and DescribeModel reports that image.
Emulator: the create returns HTTP 200 with a ModelArn (recorded: `{'ModelArn': 'arn:aws:sagemaker:...:model/<name>'}`), so the check's `_refusal` helper raises `AssertionError: expected a refusal, but the call succeeded`.
Why: a client that uses CreateModel as the gate on a mistyped or never-pushed image tag gets a model that will only fail much later at endpoint creation/deployment time, and negative tests of image resolution pass vacuously against the emulator.
Fix: the CreateModel handler's validation — resolve PrimaryContainer.Image (and each Containers[].Image) against the emulator's ECR repository/tag state before any model state is written.
Traces: ecr__sagemaker.create-model-refuses-tag-the-repository-does-not-hold.

Cause 2 of 2: an image the execution role may not pull is accepted.
AWS: CreateModel also evaluates whether ExecutionRoleArn may pull the resolved image — both the role's own identity policy (ecr:BatchCheckLayerAvailability, ecr:GetDownloadUrlForLayer, ecr:BatchGetImage on the repository ARN) and the ECR repository policy. When the image sits in a repository outside the role's grant, or the repository policy carries an explicit Deny for that role principal, the call is refused with HTTP 400, error code ValidationException and the message `Role <roleArn> cannot pull <image>. Ensure that the role exists and the image was granted pull permission.` — fixed text `Role ` ... ` cannot pull ` ... `. Ensure that the role exists and the image was granted pull permission.`, with the role ARN taken from ExecutionRoleArn and the image URI from PrimaryContainer.Image. Nothing is created: DescribeModel answers ValidationException `Could not find model "<ModelName>".`. Once the role's policy names the repository (or the Deny is removed), the identical request is accepted. Smithy: CreateModel.ExecutionRoleArn pattern ^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$; the authorization rule itself is recorded behavior only.
Emulator: the create returns HTTP 200 with a ModelArn in both the out-of-scope case and the explicit-Deny case. In the explicit-Deny check the emulator's repeated acceptance drives the check's ten-attempt propagation loop (it deletes and re-creates the model between tries) until the check exhausts its 60 s budget — reported as `Check timed out after 60.0s`, caused by the same missing authorization test rather than by slowness.
Why: the whole SageMaker/ECR permission chain is unenforced, so a caller cannot use CreateModel to discover that a model's execution role lacks pull permission; the failure surfaces only when the endpoint never comes up, and permission-boundary regression tests silently pass.
Fix: the CreateModel handler's validation — after resolving the image, evaluate the execution role's identity policy and the ECR repository policy for the pull actions, and refuse before writing model state.
Traces: ecr__sagemaker.create-model-refuses-image-outside-role-ecr-scope, ecr__sagemaker.create-model-refused-when-repository-policy-denies-the-role.

## Evidence
Cause 1 — ecr__sagemaker.create-model-refuses-tag-the-repository-does-not-hold:
  expected: ('ValidationException', 'Requested image <image> not found.')
  actual:   AssertionError: expected a refusal, but the call succeeded: {'ModelArn': 'arn:aws:sagemaker:us-west-2:000000000000:model/sim2real-xsvc-miss-45c24b563a55', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

Cause 2 — ecr__sagemaker.create-model-refuses-image-outside-role-ecr-scope:
  expected: ('ValidationException', 'Role <roleArn> cannot pull <image>. Ensure that the role exists and the image was granted pull permission.')
  actual:   AssertionError: expected a refusal, but the call succeeded: {'ModelArn': 'arn:aws:sagemaker:us-west-2:000000000000:model/sim2real-xsvc-out-3170db494dd2', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

Cause 2 — ecr__sagemaker.create-model-refused-when-repository-policy-denies-the-role:
  expected: the same ValidationException once GetRepositoryPolicy shows the Deny statement in force
  actual:   CreateModel kept answering 200; the check's bounded retry loop ran out and the replay reports 'Check timed out after 60.0s'

(ARNs, model names and image digests above are per-run values from one recording; only the status, the error code and the message templates are the requirement.)

## Steps to Reproduce
1. ecr:CreateRepository, push a one-layer image tagged v1 with PutImage; note <image> = <acct>.dkr.ecr.<region>.amazonaws.com/<repo>:v1.
2. iam:CreateRole trusting sagemaker.amazonaws.com; PutRolePolicy allowing ecr:BatchCheckLayerAvailability / ecr:GetDownloadUrlForLayer / ecr:BatchGetImage on that repository's ARN only.
3. Cause 1: sagemaker:CreateModel with PrimaryContainer.Image = <acct>.dkr.ecr.<region>.amazonaws.com/<repo>:candidate (a tag never pushed). Expect ValidationException 'Requested image ... not found.'; the emulator answers 200 with a ModelArn.
4. Cause 2a: create a second repository the role policy does NOT name, push an image to it, and CreateModel with that image. Expect ValidationException 'Role ... cannot pull ... Ensure that the role exists and the image was granted pull permission.'; the emulator answers 200.
5. Cause 2b: ecr:SetRepositoryPolicy on the first repository with an explicit Deny of the pull actions for the role principal, confirm it via GetRepositoryPolicy, then CreateModel with <image>. Expect the same ValidationException; the emulator keeps answering 200.
6. In every refusal case, DescribeModel on the refused name must answer ValidationException 'Could not find model "<name>".'
