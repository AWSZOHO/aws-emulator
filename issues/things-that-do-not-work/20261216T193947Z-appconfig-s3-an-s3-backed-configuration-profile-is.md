Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__s3.s3-profile-on-an-unversioned-bucket-rejected appconfig__s3.s3-profile-through-a-role-without-get-bucket-location-rejected appconfig__s3.s3-profile-through-a-role-without-get-object-rejected appconfig__s3.s3-deployment-through-a-role-without-get-object-version-rejected appconfig__s3.cmk-encrypted-s3-object-deployment-without-kms-key-identifier-rejected
Issue-Key: appconfig__s3.s3-profile-on-an-unversioned-bucket-rejected|run#23|AssertionError|assert refused == ("BadRequestException", _NO_VERSION_ID), (
Issue-Key: appconfig__s3.s3-profile-through-a-role-without-get-bucket-location-rejected|run#24|AssertionError|assert isinstance(refused, tuple), f"the role without GetBucketLocation was accepted: {refused!r}"
Issue-Key: appconfig__s3.s3-profile-through-a-role-without-get-object-rejected|run#28|AssertionError|assert isinstance(refused, tuple), f"the role without GetObject was accepted: {refused!r}"
Issue-Key: appconfig__s3.s3-deployment-through-a-role-without-get-object-version-rejected|run#32|AssertionError|assert isinstance(refused, tuple), f"the deployment without GetObjectVersion started: {refused!r}"
Issue-Key: appconfig__s3.cmk-encrypted-s3-object-deployment-without-kms-key-identifier-rejected|_refusal#42|AssertionError|raise AssertionError(f"the call was accepted: deployment {answer.get('DeploymentNumber')!r}")
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.s3#AmazonS3
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig__s3: an S3-backed configuration profile is never exercised against S3 — neither the retrieval role's grants nor the object's version id or CMK is checked (2 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationProfile, StartDeployment

## Description
Two net-new root causes under `### appconfig__s3`.

Cause 1 of 2: CreateConfigurationProfile accepts an `s3://` LocationUri without ever reaching the object through the RetrievalRoleArn.
AWS: recorded behavior only — AppConfig validates an S3-sourced profile at creation time by assuming the RetrievalRoleArn and reading the object, so the create is refused when the role lacks s3:GetBucketLocation, when it lacks s3:GetObject, and when the object carries no version id. The no-version-id refusal is 400 BadRequestException with the message "S3 Object must have a version ID.  Please enable Bucket versioning, then upload the object again" — entirely fixed text (note the two spaces after the first sentence), no variable part. The permission refusals are refusals of the create, not of a later call.
Emulator: all three creates return 201 with a configuration profile Id and no validation at all.
Why: a misconfigured retrieval role or an unversioned bucket is only discovered much later (or never) — the caller believes the profile is wired up, and the pre-flight validation AWS performs, which clients depend on to fail fast in CI, never happens.
Fix: CreateConfigurationProfile's validation for `s3://` locations — assume RetrievalRoleArn, resolve the bucket and object, require a version id, and surface the S3 refusal.
Traces: appconfig__s3.s3-profile-on-an-unversioned-bucket-rejected, appconfig__s3.s3-profile-through-a-role-without-get-bucket-location-rejected, appconfig__s3.s3-profile-through-a-role-without-get-object-rejected.

Cause 2 of 2: StartDeployment on an S3-backed profile never fetches the object version through the retrieval role.
AWS: recorded behavior only — the deployment reads the named object version through RetrievalRoleArn, so it is refused when that role has no s3:GetObjectVersion grant, and refused when the object is encrypted with a customer-managed CMK but the deployment names no KmsKeyIdentifier.
Emulator: both StartDeployment calls are accepted and return a DeploymentNumber (1 and 2 respectively).
Why: a deployment that AWS would refuse is recorded as delivered; clients rehearsing a least-privilege retrieval role or a CMK-encrypted source bucket get a false pass, and the environment reports a configuration it could not actually read.
Fix: StartDeployment's source-retrieval path for `s3://` profiles — perform the GetObjectVersion (and the CMK decrypt) under the retrieval role and surface the refusal.
Traces: appconfig__s3.s3-deployment-through-a-role-without-get-object-version-rejected, appconfig__s3.cmk-encrypted-s3-object-deployment-without-kms-key-identifier-rejected.

## Evidence
Cause 1:
  "AssertionError: a profile on an object without a version id gave '<profile id>'" — expected ('BadRequestException', 'S3 Object must have a version ID.  Please enable Bucket versioning, then upload the object again').
  "AssertionError: the role without GetBucketLocation was accepted: '<profile id>'"
  "AssertionError: the role without GetObject was accepted: '<profile id>'"

Cause 2:
  "AssertionError: the deployment without GetObjectVersion started: 1"
  "AssertionError: the call was accepted: deployment 2" (CMK-encrypted object, no KmsKeyIdentifier in the request)

Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): CreateConfigurationProfile input RetrievalRoleArn (@pattern ^arn:...:iam::\d{12}:role[/].*) and LocationUri (required, @length 1..2048), errors {BadRequestException 400, ResourceNotFoundException 404, ServiceQuotaExceededException 402}; StartDeployment errors {BadRequestException 400, ConflictException 409, ResourceNotFoundException 404}.

## Steps to Reproduce
1. Create an UNVERSIONED S3 bucket, put an object, and CreateConfigurationProfile with LocationUri='s3://<bucket>/<key>' plus a retrieval role — accepted 201 instead of the 'S3 Object must have a version ID.' refusal.
2. With a versioned bucket, use a retrieval role whose policy omits s3:GetBucketLocation — CreateConfigurationProfile accepted.
3. Same with a role that omits s3:GetObject — CreateConfigurationProfile accepted.
4. With a valid profile, strip s3:GetObjectVersion from the retrieval role and StartDeployment — accepted, returns a DeploymentNumber.
5. Encrypt the source object with a customer-managed CMK and StartDeployment with no KmsKeyIdentifier — accepted.
