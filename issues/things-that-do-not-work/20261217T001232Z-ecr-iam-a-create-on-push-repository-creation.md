Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__iam.create-on-push-template-role-tags-and-locks-the-repository-it-creates ecr__iam.push-under-a-replication-only-template-prefix-rejected ecr__iam.creation-template-custom-role-arn-naming-a-user-rejected ecr__iam.update-creation-template-to-a-user-arn-rejected-keeps-the-role
Issue-Key: ecr__iam.create-on-push-template-role-tags-and-locks-the-repository-it-creates|_first_upload#17|Timeout|time.sleep(min(2 ** attempt, 20))
Issue-Key: ecr__iam.push-under-a-replication-only-template-prefix-rejected|_opened#15|Timeout|time.sleep(min(2 ** attempt, 20))
Issue-Key: ecr__iam.creation-template-custom-role-arn-naming-a-user-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ecr__iam.update-creation-template-to-a-user-arn-rejected-keeps-the-role|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ecr__iam: a CREATE_ON_PUSH repository creation template creates no repository on first push, and customRoleArn naming an IAM user is accepted instead of refused (2 net-new causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepositoryCreationTemplate

## Description
Two independent causes in the repository-creation-template path; both must be closed before this issue is submitted.

Cause 1 of 2: a push under a CREATE_ON_PUSH template's prefix does not create the repository.
AWS: with a repository creation template whose appliedFor contains CREATE_ON_PUSH and whose customRoleArn is a role ECR can assume, the first InitiateLayerUpload against a non-existent repository under that prefix creates the repository from the template — it carries the template's resourceTags and imageTagMutability, DescribeRepositories then finds it, and PutImage serves the image. Only a name under NO matching CREATE_ON_PUSH prefix is refused RepositoryNotFoundException with "The repository with name '<name>' does not exist in the registry with id '<registryId>'" (fixed text; name and registry id from the request/state) — a prefix whose template applies to REPLICATION alone behaves exactly that way.
Emulator: InitiateLayerUpload under a CREATE_ON_PUSH prefix answers RepositoryNotFoundException too, so the positive leg never gets a repository. The checks retry that refusal on the documented propagation backoff (up to ~91 s) and are killed at their 60 s cap, so neither the create-on-push leg nor the REPLICATION-only control leg is ever graded.
Why: create-on-push does not work at all, and the negative control is indistinguishable from the positive one: a client cannot tell "no template matches this prefix" from "templates are not implemented".
Fix: the InitiateLayerUpload handler (resolve an unknown repository name against stored CREATE_ON_PUSH templates, assume the template's customRoleArn, create the repository and stamp its tags/mutability) — the same component as the ecr-service issue filed from ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository.
Traces: ecr__iam.create-on-push-template-role-tags-and-locks-the-repository-it-creates, ecr__iam.push-under-a-replication-only-template-prefix-rejected.

Cause 2 of 2: customRoleArn naming an IAM user is accepted on create and on update.
AWS: Smithy — CreateRepositoryCreationTemplate/UpdateRepositoryCreationTemplate take customRoleArn (CustomRoleArn, @length 0..2048) and model InvalidParameterException (client, HTTP 400); ECR can only assume a ROLE, so an ARN naming an IAM user is refused with the fixed message 'Invalid role ARN supplied in request.' — the create stores no template, and the update leaves the existing role in place.
Emulator: both calls answer 200 and persist customRoleArn 'arn:aws:iam::<account>:user/<user>'; DescribeRepositoryCreationTemplates then reads back a user ARN as the template's role.
Why: a template is stored with a principal ECR can never assume, so every repository it would create fails later (or, here, silently never gets created), and an update that AWS rejects destroys the previously working role binding.
Fix: customRoleArn validation in the CreateRepositoryCreationTemplate and UpdateRepositoryCreationTemplate handlers (ARN resource-type must be role).
Traces: ecr__iam.creation-template-custom-role-arn-naming-a-user-rejected, ecr__iam.update-creation-template-to-a-user-arn-rejected-keeps-the-role.

## Evidence
Cause 1: both checks report 'Error: Check timed out after 60.0s'; their helper retries InitiateLayerUpload only while the answer is RepositoryNotFoundException (sleeping 1,2,4,8,16,20,20,20 s), so the budget is spent on that refusal for the name '<create-on-push-prefix>/service' and '<create-on-push-prefix>/app' and the following assertions ('the CREATE_ON_PUSH upload did not create its repository', the REPLICATION-only refusal, the template's IMMUTABLE/tags assertions) are never reached.
Cause 2: 'expected a refusal, but the call succeeded: {registryId: <account>, repositoryCreationTemplate: {prefix: <p>, appliedFor: [CREATE_ON_PUSH], customRoleArn: arn:aws:iam::<account>:user/<user>, ...}}' with HTTPStatusCode 200, on CreateRepositoryCreationTemplate and again on UpdateRepositoryCreationTemplate; expected ('InvalidParameterException', 'Invalid role ARN supplied in request.').

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Cause 1: CreateRole(trust: ecr.amazonaws.com) and PutRolePolicy allowing ecr:CreateRepository/ecr:TagResource; CreateRepositoryCreationTemplate(prefix=<p>, appliedFor=['CREATE_ON_PUSH'], customRoleArn=<role>, imageTagMutability='IMMUTABLE', resourceTags=[...]); InitiateLayerUpload(repositoryName='<p>/service') -> RepositoryNotFoundException instead of an uploadId plus a created, tagged, IMMUTABLE repository.
3. Cause 2: CreateUser, then CreateRepositoryCreationTemplate(prefix=<p>, appliedFor=['CREATE_ON_PUSH'], customRoleArn=<the user ARN>) -> 200 instead of InvalidParameterException 'Invalid role ARN supplied in request.'; repeat with UpdateRepositoryCreationTemplate against a template already bound to a valid role -> 200 and the user ARN replaces the role.
