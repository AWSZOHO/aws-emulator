Issue-Source: trace-sweep-divergence
Issue-Trace: iam-catalog-get-policy
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-catalog-get-policy
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.DefaultVersionId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.PolicyId
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.UpdateDate
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.Description
Issue-Key: iam|GetPolicy|2xx->2xx|$.GetPolicyResponse.GetPolicyResult.Policy.CreateDate
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 1244fe985f7d63837d825613aaaa42273a4d28c2

# iam GetPolicy serves AWS-managed policy metadata that diverges from AWS (9 causes)

> _Note: this issue was identified against the code base at commit `1244fe985f7d63837d825613aaaa42273a4d28c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicy

## Description
GetPolicy answers 200 for AWS-managed policies (arn:aws:iam::aws:policy/...), but the Policy structure it serves is built from an emulator-local catalog whose per-policy facts do not match the ones AWS publishes: the stable PolicyId is minted locally instead of being AWS's, DefaultVersionId is behind the version AWS reports, CreateDate/UpdateDate carry different instants, and the Description element is omitted entirely for policies AWS describes. Nine clusters of the iam-catalog-get-policy fixture diverge; they are listed as nine causes because each is one managed policy whose catalog entry is wrong, and a fixer must correct every one of them (they are all read out of the same seeded catalog, but the wrong values are per-policy data, not one shared formula).

AWS (all nine causes): GetPolicy returns 200 with a Policy structure. Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508): GetPolicy input PolicyArn (arnType, required); output member Policy -> structure Policy with PolicyId (idType, 'The stable and unique string identifying the policy', length 16..128, pattern ^[\w]+$), DefaultVersionId (policyVersionIdType, 'The identifier for the version of the policy that is set as the default version'), Description (policyDescriptionType, 'A friendly description of the policy. This element is included in the response to the GetPolicy operation'), CreateDate and UpdateDate (dateType timestamps). The model does not enumerate the AWS-managed policy catalog itself, so for each policy's id, default version, dates and description text this is recorded behavior only: the recorded 200 responses are AWS's own values for those policies, and for an AWS-managed policy those values are global constants, identical in every account and every run — they are not per-run values. The general requirement is therefore: for an AWS-managed policy ARN, GetPolicy must report that policy's real PolicyId, its real DefaultVersionId (the highest version AWS has published and marked default), its real CreateDate/UpdateDate, and its Description whenever AWS publishes one.

Emulator (all nine causes): answers 200 with a Policy whose PolicyId is an emulator-minted identifier, whose DefaultVersionId names a lower version than AWS's, whose CreateDate/UpdateDate are different instants, and which omits Description for policies AWS describes.

Why (all nine causes): a client that records an AWS-managed policy by PolicyId (the element AWS documents as the policy's stable, unique identifier) stores an id that identifies nothing in AWS; a client that fetches the policy's effective document by passing the reported DefaultVersionId to GetPolicyVersion asks for a stale version and gets different permissions than AWS would return; a client that displays or audits the policy's description sees nothing; and drift detectors that compare CreateDate/UpdateDate against AWS see spurious changes.

Fix (all nine causes): the seeded AWS-managed policy catalog that the IAM state serves to the GetPolicy handler — the per-policy PolicyId, DefaultVersionId, CreateDate, UpdateDate and Description fields — plus the GetPolicy serializer's handling of Description (it must emit the element whenever the catalog entry has one).

Cause 1 of 9 (fixture iam-catalog-get-policy, step task#3; same cluster also at task#14): the policy whose AWS default version is v12 (its v12 document allows all actions except iam:*, organizations:* and account:*, plus a short allow-list of account/iam/organizations read actions). Expected PolicyId 'ANPAJYRXTHIB4FOVS3ZXS', DefaultVersionId 'v12', UpdateDate '2026-02-12T17:59:14Z'; emulator served PolicyId 'ANPALS5MQZWKT2JVPNHRD', DefaultVersionId 'v5', UpdateDate '2023-07-06T19:34:03Z'.

Cause 2 of 9 (step task#5; same cluster also at task#21): the S3 read-only managed policy (its document allows s3:Get*/s3:List*/s3:Describe* and the s3-object-lambda read actions). Expected PolicyId 'ANPAIZTJ4DXE7G6AGAE6M', UpdateDate '2023-08-10T21:31:39Z'; emulator served PolicyId 'ANPACR6MZQWJT4KVPLNHY', UpdateDate '2021-08-16T18:19:38Z'.

Cause 3 of 9 (step task#7; same cluster also at task#9): the EKS cluster policy. Expected PolicyId 'ANPAIBTLDQMIC6UOIGFWA', DefaultVersionId 'v10', UpdateDate '2026-02-12T17:58:15Z', and Description 'This policy provides Kubernetes the permissions it requires to manage resources on your behalf. Kubernetes requires Ec2:CreateTags permissions to place identifying information on EC2 resources including but not limited to Instances, Security Groups, and Elastic Network Interfaces.'; emulator served PolicyId 'ANPAHQ5WJZMPT2KVNLYRD', DefaultVersionId 'v5', UpdateDate '2023-02-16T20:20:03Z' and no Description element at all.

Cause 4 of 9 (step task#8): the EKS worker-node policy. Expected PolicyId 'ANPAIBVMOY52IPQ6HD3PO', UpdateDate '2023-11-27T00:06:13Z', Description 'This policy allows Amazon EKS worker nodes to connect to Amazon EKS Clusters.'; emulator served PolicyId 'ANPAVKZ4TJWQM7PNHLRBD', UpdateDate '2023-11-27T21:40:31Z' and no Description element.

Cause 5 of 9 (step task#11): expected PolicyId 'ANPAJ3ZGNWK2R5HW5BQFO', DefaultVersionId 'v8', CreateDate '2015-02-06T18:40:02Z', UpdateDate '2026-02-12T18:00:33Z'; emulator served PolicyId 'ANPAHP4ZQJMWT3KVNLYRB', DefaultVersionId 'v2', CreateDate '2015-02-06T18:40:40Z', UpdateDate '2023-11-10T21:17:20Z'.

Cause 6 of 9 (step task#12): the CloudWatch agent server policy. Expected PolicyId 'ANPAIGOPKN7KRDAKTLG4I', CreateDate '2018-03-07T01:06:44Z', UpdateDate '2026-11-03T13:57:08Z', Description 'Permissions required to use AmazonCloudWatchAgent on servers'; emulator served PolicyId 'ANPAGN2WJQZMT6KVPLHYR', CreateDate '2017-11-28T19:45:48Z', UpdateDate '2023-07-19T22:23:37Z' and no Description element.

Cause 7 of 9 (step task#13): expected PolicyId 'ANPAI65L554VRJ33ECQS6'; emulator served PolicyId 'ANPAFM5QZTKWJ2PVNHRLD'. Every other element of this Policy matches, so this cause is the catalog's id alone.

Cause 8 of 9 (step task#15; same cluster also at task#16, task#17, task#18, task#19): the SageMaker full-access policy. Expected PolicyId 'ANPAJZ5IWYMXO5QDB4QOG', DefaultVersionId 'v29', CreateDate '2017-11-29T13:07:59Z', UpdateDate '2026-02-12T17:58:32Z', Description 'Provides full access to Amazon SageMaker via the AWS Management Console and SDK. Also provides select access to related services (e.g., S3, ECR, CloudWatch Logs).'; emulator served PolicyId 'ANPA6TQZJWMKV3PNHLRYD', DefaultVersionId 'v8', CreateDate '2017-11-29T21:48:36Z', UpdateDate '2024-02-06T18:01:12Z' and no Description element.

Cause 9 of 9 (step task#22): the ECS task-execution-role policy. Expected PolicyId 'ANPAJG4T4G4PV56DE72PY' and Description 'Provides access to other AWS service resources that are required to run Amazon ECS tasks'; emulator served PolicyId 'ANPABL4QJZMWT3KVPNHLY' and no Description element.

Traces: iam-catalog-get-policy#task#3 (representative), #task#5, #task#7, #task#8, #task#11, #task#12, #task#13, #task#15, #task#22. A companion issue filed in this same sweep covers GetPolicyVersion on the same catalog (missing default versions answered 404, and wrong version documents/CreateDates); the DefaultVersionId divergences here and the missing versions there are two faces of the same stale catalog but are filed separately because they are different operations and different response contracts.

## Evidence
All nine clusters come from fixture iam-catalog-get-policy, operation GetPolicy, service iam. Expected status 200, actual status 200 in every one — the divergence is in the Policy body.

task#3 (also task#14): $.GetPolicyResponse.GetPolicyResult.Policy.PolicyId expected 'ANPAJYRXTHIB4FOVS3ZXS', got 'ANPALS5MQZWKT2JVPNHRD'; .DefaultVersionId expected 'v12', got 'v5'; .UpdateDate expected '2026-02-12T17:59:14Z', got '2023-07-06T19:34:03Z'.
task#5 (also task#21): .PolicyId expected 'ANPAIZTJ4DXE7G6AGAE6M', got 'ANPACR6MZQWJT4KVPLNHY'; .UpdateDate expected '2023-08-10T21:31:39Z', got '2021-08-16T18:19:38Z'.
task#7 (also task#9): .PolicyId expected 'ANPAIBTLDQMIC6UOIGFWA', got 'ANPAHQ5WJZMPT2KVNLYRD'; .DefaultVersionId expected 'v10', got 'v5'; .UpdateDate expected '2026-02-12T17:58:15Z', got '2023-02-16T20:20:03Z'; .Description missing (expected 'This policy provides Kubernetes the permissions it requires to manage resources on your behalf. Kubernetes requires Ec2:CreateTags permissions to place identifying information on EC2 resources including but not limited to Instances, Security Groups, and Elastic Network Interfaces.', got None).
task#8: .PolicyId expected 'ANPAIBVMOY52IPQ6HD3PO', got 'ANPAVKZ4TJWQM7PNHLRBD'; .UpdateDate expected '2023-11-27T00:06:13Z', got '2023-11-27T21:40:31Z'; .Description missing (expected 'This policy allows Amazon EKS worker nodes to connect to Amazon EKS Clusters.', got None).
task#11: .PolicyId expected 'ANPAJ3ZGNWK2R5HW5BQFO', got 'ANPAHP4ZQJMWT3KVNLYRB'; .DefaultVersionId expected 'v8', got 'v2'; .CreateDate expected '2015-02-06T18:40:02Z', got '2015-02-06T18:40:40Z'; .UpdateDate expected '2026-02-12T18:00:33Z', got '2023-11-10T21:17:20Z'.
task#12: .PolicyId expected 'ANPAIGOPKN7KRDAKTLG4I', got 'ANPAGN2WJQZMT6KVPLHYR'; .CreateDate expected '2018-03-07T01:06:44Z', got '2017-11-28T19:45:48Z'; .UpdateDate expected '2026-11-03T13:57:08Z', got '2023-07-19T22:23:37Z'; .Description missing (expected 'Permissions required to use AmazonCloudWatchAgent on servers', got None).
task#13: .PolicyId expected 'ANPAI65L554VRJ33ECQS6', got 'ANPAFM5QZTKWJ2PVNHRLD'.
task#15 (also task#16-#19): .PolicyId expected 'ANPAJZ5IWYMXO5QDB4QOG', got 'ANPA6TQZJWMKV3PNHLRYD'; .DefaultVersionId expected 'v29', got 'v8'; .CreateDate expected '2017-11-29T13:07:59Z', got '2017-11-29T21:48:36Z'; .UpdateDate expected '2026-02-12T17:58:32Z', got '2024-02-06T18:01:12Z'; .Description missing (expected 'Provides full access to Amazon SageMaker via the AWS Management Console and SDK. Also provides select access to related services (e.g., S3, ECR, CloudWatch Logs).', got None).
task#22: .PolicyId expected 'ANPAJG4T4G4PV56DE72PY', got 'ANPABL4QJZMWT3KVPNHLY'; .Description missing (expected 'Provides access to other AWS service resources that are required to run Amazon ECS tasks', got None).

None of these are per-run values: an AWS-managed policy's PolicyId, DefaultVersionId, CreateDate, UpdateDate and Description are global constants of the AWS catalog, identical in every account, and the emulator's ids are not even shaped as placeholders (they are 21-character ANPA... strings that look like permutations of AWS's). Request ids and other per-run fields in these responses matched and are not part of this finding.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from that checkout.
2. Replay wire fixture iam-catalog-get-policy.
3. Let it reach steps task#3, task#5, task#7, task#8, task#11, task#12, task#13, task#15 and task#22 — each issues iam GetPolicy for one arn:aws:iam::aws:policy/... managed policy ARN.
4. Compare each 200 response's $.GetPolicyResponse.GetPolicyResult.Policy against the recorded AWS response: PolicyId, DefaultVersionId, CreateDate and UpdateDate differ, and for task#7, task#8, task#12, task#15 and task#22 the Description element is absent from the emulator's response entirely.
