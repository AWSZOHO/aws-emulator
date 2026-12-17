Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__gamelift__iam__s3.deploy-gamelift-build-round-trip-and-delete
Issue-Key: cloudformation__gamelift__iam__s3.deploy-gamelift-build-round-trip-and-delete|run#31|AssertionError|assert build["BuildArn"] == build_arn, (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.gamelift#GameLift com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3
Issue-Commit: c153d52be0701f37dea9e86d262767ed71d27e8d

# cloudformation__gamelift__iam__s3: Fn::GetAtt BuildArn on AWS::GameLift::Build returns an ARN whose resource id is not the build's BuildId

> _Note: this issue was identified against the code base at commit `c153d52be0701f37dea9e86d262767ed71d27e8d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack (AWS::GameLift::Build — Fn::GetAtt "BuildArn")

## Description
Cause 1 of 1: CloudFormation's AWS::GameLift::Build resource provider computes the resource's `BuildArn` attribute from an identifier it mints itself, independently of the BuildId the GameLift build was actually created with, so the stack's `Fn::GetAtt ["Build", "BuildArn"]` value names a build that does not exist.

AWS: the GameLift `Build` structure documents the invariant explicitly — `Build.BuildArn` is "The Amazon Resource Name (ARN) that is assigned to a Amazon GameLift Servers build resource and uniquely identifies it. [...] Format is `arn:aws:gamelift:<region>::build/build-a1234567-b8c9-0d1e-2fa3-b45c6d7e8912`. In a GameLift build ARN, the resource ID matches the *BuildId* value." (Smithy: com.amazonaws.gamelift#Build, member BuildArn @pattern `^arn:.*:build\/build-\S+$`; member BuildId @pattern `^build-\S+$`). The CloudFormation resource AWS::GameLift::Build returns `Ref` = BuildId and `Fn::GetAtt BuildArn` = that same build's ARN, so on real AWS the ARN's trailing resource id is byte-for-byte the `Ref` value and equals the `BuildArn` that DescribeBuild reports for that BuildId. The template reference for AWS::GameLift::Build states BuildArn is the ARN assigned to the build the stack created.

Emulator: the stack reaches CREATE_COMPLETE, `Ref Build` yields a BuildId that GameLift really does list under the declared Name (that leg of the check passes), but the stack output taken from `Fn::GetAtt ["Build", "BuildArn"]` carries a DIFFERENT, second identifier. In the replay the output was `arn:aws:gamelift:us-west-2:<account>:build/build-ed5f3de1-a1a6-4154-8bb5-4597683758af` while DescribeBuild on the Ref'd BuildId reported `arn:aws:gamelift:us-west-2:<account>:build/build-d44dcb87-4f75-0b4d-d472-b0936d2f5e83`. The partition, service, region and account segments agree; only the `build/build-<id>` resource segment diverges, which shows the ARN is assembled from a freshly generated id rather than from the created build's BuildId. (Those two id values are this run's generated ids and are not themselves a requirement — the requirement is that the ARN's resource id is the SAME value the stack's `Ref`/DescribeBuild reports.)

Why: every consumer of the stack output is pointed at a build that does not exist. `Fn::GetAtt BuildArn` is the canonical way to hand a build to an IAM policy Resource, a resource tag, a cross-stack Export/Fn::ImportValue, or a fleet definition in a dependent stack. A policy scoped to the GetAtt ARN authorizes nothing (it names a non-existent build), a tagging or Describe call against the exported ARN fails as not-found, and any template that correlates `Ref` with `GetAtt BuildArn` — the normal pattern, since AWS guarantees one contains the other — sees two unrelated resources. The divergence is silent: the stack reports CREATE_COMPLETE and the output is a syntactically well-formed ARN.

Fix: the CloudFormation resource provider for AWS::GameLift::Build — its attribute resolution must derive `BuildArn` from the BuildId returned by the underlying GameLift CreateBuild (i.e. format `arn:<partition>:gamelift:<region>:<account>:build/<BuildId>` using the same BuildId it returns for `Ref`, or echo the `BuildArn` CreateBuild/DescribeBuild returns for that build) instead of minting an independent identifier. Equivalently, if the provider stores a physical id separate from the GameLift build id, the two must be the same value.

Traces: cloudformation__gamelift__iam__s3.deploy-gamelift-build-round-trip-and-delete — the check deploys a template whose Outputs are `BuildId: {Ref: Build}` and `BuildArn: {Fn::GetAtt: [Build, BuildArn]}`, then asserts `DescribeBuild(BuildId=<Ref>).Build.BuildArn == <GetAtt output>`; the Ref/ListBuilds and IAM-role legs pass and only the BuildArn comparison fails, isolating the defect to the attribute, not to build creation.

## Evidence
Failing check: cloudformation__gamelift__iam__s3.deploy-gamelift-build-round-trip-and-delete [mismatch]

Assertion (check line 314):
  assert build["BuildArn"] == build_arn
  AssertionError: expected BuildArn 'arn:aws:gamelift:us-west-2:000000000000:build/build-ed5f3de1-a1a6-4154-8bb5-4597683758af', GameLift reports 'arn:aws:gamelift:us-west-2:000000000000:build/build-d44dcb87-4f75-0b4d-d472-b0936d2f5e83'

Expected (AWS): the stack output `Fn::GetAtt ["Build", "BuildArn"]` and `DescribeBuild(BuildId = Ref Build).Build.BuildArn` are the SAME string, and its resource segment is `build/<BuildId>` for exactly the BuildId that `Ref Build` returned. Smithy com.amazonaws.gamelift#Build.BuildArn: "In a GameLift build ARN, the resource ID matches the BuildId value", @pattern ^arn:.*:build\/build-\S+$.

Actual (emulator): two different ids for one build — the GetAtt attribute carries `build-ed5f3de1-...` while the build itself (the one `Ref` names and `ListBuilds` returns for the declared Name) is `build-d44dcb87-...`. Fixed text of the requirement is the ARN template `arn:<partition>:gamelift:<region>:<account>:build/<BuildId>`; the variable part is `<BuildId>`, which must be taken from the created build's own id (the `Ref` value) and not generated a second time. The two hex ids quoted above are this run's generated values, not part of the requirement.

Preceding legs that PASS, narrowing the cause: stack status CREATE_COMPLETE; `Ref Build` == the single BuildId ListBuilds reports for the template's Name; IAM role Arn, trust policy and inline policy all match; Build Status READY. Only the ARN attribute diverges.

## Steps to Reproduce
1. Create an S3 bucket in the run's region and put a zip at key `build.zip`.
2. CreateStack with Capabilities=[CAPABILITY_NAMED_IAM] and a template containing:
   - `BuildRole` (AWS::IAM::Role) trusting gamelift.amazonaws.com with s3:GetObject/GetObjectVersion on the object,
   - `Build` (AWS::GameLift::Build) with Name, OperatingSystem=AMAZON_LINUX_2023, ServerSdkVersion=5.0.0 and StorageLocation {Bucket, Key: build.zip, RoleArn: Fn::GetAtt [BuildRole, Arn]},
   - Outputs `BuildId: {Ref: Build}` and `BuildArn: {Fn::GetAtt: [Build, BuildArn]}`.
3. Wait for CREATE_COMPLETE and read the stack Outputs.
4. Call gamelift DescribeBuild(BuildId = the `BuildId` output) and compare `Build.BuildArn` with the `BuildArn` output.
5. Observe they differ in the `build/build-<id>` resource segment: the GetAtt ARN embeds an identifier that is not the build's BuildId. On AWS they are identical, and the ARN's resource id equals the `Ref` value.

Replay: run_behavioral_suite and re-run check `cloudformation__gamelift__iam__s3.deploy-gamelift-build-round-trip-and-delete`.
