Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-container-assets-repository-refuses-to-overwrite-an-image-tag
Issue-Key: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-container-assets-repository-refuses-to-overwrite-an-image-tag|run#23|AssertionError|assert pull == [
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: e29980aa3e921eacf4066b26c47e69265400bc71

# cloudformation__ecr__iam__s3__ssm: the CDK bootstrap container-assets repository policy loses the `function:` resource-type segment from the Lambda pull statement's aws:sourceArn

> _Note: this issue was identified against the code base at commit `e29980aa3e921eacf4066b26c47e69265400bc71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRepositoryPolicy

## Description
Cause 1 of 1: a repository policy document created through CloudFormation (AWS::ECR::Repository RepositoryPolicyText, here from the CDK bootstrap template's ContainerAssetsRepository) is not served back verbatim — the Lambda image-retrieval statement's `aws:sourceArn` condition value is returned with its `function:` resource-type segment removed, widening the condition from 'any Lambda function in this account/region' to 'any Lambda resource in this account/region'.

AWS: ECR stores the repository policy as an opaque IAM policy document and returns it unchanged. Smithy (com-amazonaws-ecr): SetRepositoryPolicy.policyText -> RepositoryPolicyText @length 0..10240, required; GetRepositoryPolicy.policyText -> the same RepositoryPolicyText shape; the model declares no normalisation, canonicalisation or rewriting of the document, and GetRepositoryPolicy's only modelled refusals are InvalidParameterException / RepositoryNotFoundException / RepositoryPolicyNotFoundException. CloudFormation likewise passes RepositoryPolicyText through after Fn::Sub expansion. So the recorded behavior is: whatever statement text the template declares is exactly what GetRepositoryPolicy returns. The CDK bootstrap template declares the Lambda statement's condition as `arn:<partition>:lambda:<region>:<account>:function:*` (the fixed text is `arn:`, `:lambda:`, `:function:*`; the variable parts are the partition, region and account id taken from the request/caller) and the EMR Serverless statement's as `arn:<partition>:emr-serverless:<region>:<account>:/applications/*`.

Emulator: GetRepositoryPolicy on the bootstrap container-assets repository returns the two statements with the right Sids, Actions, Effects and Principals, but the LambdaECRImageRetrievalPolicy statement's Condition.StringLike['aws:sourceArn'] is served as `arn:aws:lambda:<region>:<account>:*` — the literal `function:` segment is gone. The sibling EmrServerlessImageRetrievalPolicy statement keeps its `:/applications/*` resource segment intact, so Fn::Sub expansion itself is fine; only the ARN whose resource is a bare `*` behind a resource-type loses that type. The check asserts the full statement list and fails with `AssertionError: repository policy statements are [{'Effect': 'Allow', 'Sid': 'LambdaECRImageRetrievalPolicy', 'Condition': {'StringLike': {'aws:sourceArn': 'arn:aws:lambda:us-west-2:000000000000:*'}}, ...}, ...]` (the region and account there are this environment's values, not part of the requirement).

Why: a client that reads back the repository policy to audit or to amend it sees a different authorization scope than it wrote. The returned condition matches every Lambda ARN form (layers, event source mappings, aliases) rather than only `function:*`, so (a) policy-diffing tools such as cdk diff / drift detection report a permanent, unfixable drift on the bootstrap stack, and (b) anything that re-submits the fetched document via SetRepositoryPolicy silently broadens the grant. Hypothesis: an ARN parse/reserialise step drops the resource-type component when the resource part is `*`.

Fix: the ECR repository-policy state/serializer path — the policy document must be stored and returned as the exact text supplied to SetRepositoryPolicy (and to the AWS::ECR::Repository handler after Fn::Sub expansion), with no ARN canonicalisation applied to values inside Condition blocks.

Traces: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-container-assets-repository-refuses-to-overwrite-an-image-tag (the check stops at this assertion, so the immutable-tag re-push and toolkit-role steps after it were never exercised in this run).

## Evidence
Expected (real AWS, from the bootstrap template):
  statement[0].Condition.StringLike['aws:sourceArn'] == "arn:<partition>:lambda:<region>:<account>:function:*"
  statement[1].Condition.StringLike['aws:sourceArn'] == "arn:<partition>:emr-serverless:<region>:<account>:/applications/*"

Actual (emulator GetRepositoryPolicy):
  statement[0].Condition.StringLike['aws:sourceArn'] == "arn:aws:lambda:us-west-2:000000000000:*"   <-- missing "function:"
  statement[1].Condition.StringLike['aws:sourceArn'] == "arn:aws:emr-serverless:us-west-2:000000000000:/applications/*"   <-- correct

Failure: AssertionError at check line 129, `assert pull == [...]`, message "repository policy statements are [...]". Everything else about the statements (Effect, Sid, Action list, Principal.Service) matches; only the one condition value diverges. Status codes are 200 on both GetRepositoryPolicy and the stack create — this is a value divergence, not a refusal.

## Steps to Reproduce
1. cdk bootstrap a toolkit stack with an explicit --qualifier (the template's ContainerAssetsRepository declares RepositoryPolicyText with the LambdaECRImageRetrievalPolicy and EmrServerlessImageRetrievalPolicy statements), or create an AWS::ECR::Repository whose RepositoryPolicyText contains a StringLike condition on aws:sourceArn of the form arn:<partition>:lambda:<region>:<account>:function:*.
2. Wait for CREATE_COMPLETE, then call ecr GetRepositoryPolicy on the repository's PhysicalResourceId.
3. Parse policyText and inspect Statement[?Sid=='LambdaECRImageRetrievalPolicy'].Condition.StringLike['aws:sourceArn'].
4. Observe the value is arn:<partition>:lambda:<region>:<account>:* — the `function:` resource-type segment the template declared has been dropped — while the emr-serverless statement's `/applications/*` resource segment survives.
