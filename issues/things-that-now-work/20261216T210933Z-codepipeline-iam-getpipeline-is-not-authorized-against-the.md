Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__iam.policy-scoped-to-metadata-arn-admits-only-that-pipeline-rejected
Issue-Key: codepipeline__iam.policy-scoped-to-metadata-arn-admits-only-that-pipeline-rejected|_refusal#28|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# codepipeline__iam: GetPipeline is not authorized against the pipeline resource — a role whose policy names only another pipeline's ARN reads the pipeline instead of being denied

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipeline

## Description
Cause 1 of 1 — codepipeline:GetPipeline is served without evaluating the caller's identity policy against the pipeline resource.
AWS: codepipeline:GetPipeline supports resource-level permissions on the pipeline ARN (arn:aws:codepipeline:<region>:<account>:<pipelineName>, the same ARN GetPipeline returns in metadata.pipelineArn). A role whose identity policy allows GetPipeline only on pipeline A's ARN reads A, but reading sibling pipeline B is refused HTTP 400 AccessDeniedException with "User: <caller arn> is not authorized to perform: codepipeline:GetPipeline on resource: <pipeline B ARN> because no identity-based policy allows the codepipeline:GetPipeline action" — fixed text with the assumed-role session ARN from the signing credentials and the target pipeline's ARN; the refused read changes nothing. A twin role whose policy also names B's metadata ARN reads B successfully.
Emulator: the scoped role's GetPipeline on the sibling returns HTTP 200 with the full pipeline and metadata, so the policy scoping is never applied.
Why: IAM is not enforced for this read — any caller that can reach the endpoint can read every pipeline definition in the account (role ARNs, artifact buckets, action configuration), and a least-privilege control passes vacuously.
Fix: the authorization layer for the codepipeline read handlers — resource ARN construction for the pipeline plus identity-policy evaluation and AccessDeniedException rendering.
Traces: codepipeline__iam.policy-scoped-to-metadata-arn-admits-only-that-pipeline-rejected

## Evidence
AssertionError: the call was expected to be refused but returned {'pipeline': {'name': 'sim2real-xsvc-cpmeta-b-...', 'roleArn': ..., 'artifactStore': {...}, 'stages': [...]}, 'metadata': {'pipelineArn': 'arn:aws:codepipeline:us-west-2:000000000000:sim2real-xsvc-cpmeta-b-...'}, 'ResponseMetadata': {'HTTPStatusCode': 200}}.
Expected: AccessDeniedException whose message starts 'User: arn:aws:sts::', contains ' is not authorized to perform: codepipeline:GetPipeline on resource: ' and ends ' because no identity-based policy allows the codepipeline:GetPipeline action'.

## Steps to Reproduce
1. Create two pipelines A and B in the same account.
2. Create a role whose identity policy allows codepipeline:GetPipeline only on A's metadata ARN, and assume it.
3. Call GetPipeline(name=A) — succeeds (correct), then GetPipeline(name=B) — also succeeds with HTTP 200 instead of AccessDeniedException.
