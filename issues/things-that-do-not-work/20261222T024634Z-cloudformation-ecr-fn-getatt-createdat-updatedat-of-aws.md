Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr.deploy-ecr-repository-creation-template-provisioned
Issue-Key: cloudformation__ecr.deploy-ecr-repository-creation-template-provisioned|run#16|AssertionError|assert outputs["CreatedAt"] == _iso_millis(described["createdAt"]), (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: ce106bb55456b0c72a5a64790e412387dd156bf3

# cloudformation__ecr: Fn::GetAtt CreatedAt/UpdatedAt of AWS::ECR::RepositoryCreationTemplate is published in stack Outputs with the millisecond field's trailing zeros stripped ('.98Z' instead of '.980Z')

> _Note: this issue was identified against the code base at commit `ce106bb55456b0c72a5a64790e412387dd156bf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Cause 1 of 1: CloudFormation renders a timestamp resource attribute into a stack Output with a variable-width fractional-second field, dropping trailing zeros, instead of AWS's fixed three-digit millisecond field.

AWS: a stack whose Outputs take {"Fn::GetAtt": ["Tmpl", "CreatedAt"]} / ["Tmpl", "UpdatedAt"] on an AWS::ECR::RepositoryCreationTemplate publishes the value ECR itself reports for that template (DescribeRepositoryCreationTemplates -> repositoryCreationTemplates[].createdAt / .updatedAt), rendered as ISO-8601 UTC with EXACTLY three fractional digits and a 'Z' suffix: <YYYY>-<MM>-<DD>T<hh>:<mm>:<ss>.<mmm>Z. The millisecond field is always three digits, zero-padded — a time whose millisecond component is 980 renders '.980Z', never '.98Z'. The CloudFormation resource attribute is not described by a Smithy model (CFN resource schemas are not in the ECR Smithy model), so this is recorded behavior only: the recording shows ECR's own createdAt and the stack Output agreeing digit-for-digit, with the three-digit fraction. Fixed text here is the format itself; the date, time and millisecond digits are values taken from the emulator's own state for the template it created.

Emulator: DescribeStacks returns the Output for the GetAtt with the fractional field truncated to its significant digits. The replayed check read Output CreatedAt '2026-12-22T02:42:41.98Z' while ECR's own DescribeRepositoryCreationTemplates reported the same instant as '2026-12-22T02:42:41.980Z' — i.e. the trailing zero of the millisecond field was stripped. (The specific date/time is a per-run value; the requirement that is violated is the three-digit zero-padded fraction.)

Why: a client that correlates a stack Output against the owning service's own API — or parses the Output with a strict %Y-%m-%dT%H:%M:%S.%fZ / three-digit-millis parser, as CDK and most SDK consumers do — gets an inequality or a parse failure for every timestamp whose millisecond component is a multiple of 10. The same instant is reported with two different spellings by two operations of the same emulator, so any equality or ordering comparison built on the stack Output is unreliable, and roughly one value in ten is affected at random.

Fix: the CloudFormation stack-Output serialization of timestamp-typed resource attributes — the GetAtt attribute resolver / Output value formatter for the AWS::ECR::RepositoryCreationTemplate resource provider (and any shared timestamp-to-string helper it uses) must emit a fixed three-digit, zero-padded millisecond field rather than a trimmed fraction. The same class of defect is already filed for other services' resource providers (see open issues 20261214T015058Z-cloudformation-cloudfront-a-fn-getatt-timestamp-attribute-is.md and 20261218T084720Z-cloudformation-cloudfront-fn-getatt-on-aws-cloudfront-publickey.md); neither covers the ECR resource provider under this service token, so a shared formatter fix should be verified here too.

Traces: cloudformation__ecr.deploy-ecr-repository-creation-template-provisioned (assertion "GetAtt CreatedAt '2026-12-22T02:42:41.98Z' must match ECR's own '2026-12-22T02:42:41.980Z'").

## Evidence
Failing check: cloudformation__ecr.deploy-ecr-repository-creation-template-provisioned [mismatch]

  AssertionError: GetAtt CreatedAt '2026-12-22T02:42:41.98Z' must match ECR's own '2026-12-22T02:42:41.980Z'

Expected (AWS): the stack Output built from {"Fn::GetAtt": ["Tmpl", "CreatedAt"]} equals the owning service's timestamp rendered with a fixed three-digit millisecond field, i.e. strftime('%Y-%m-%dT%H:%M:%S.') + f"{microsecond // 1000:03d}Z" applied to ECR's DescribeRepositoryCreationTemplates createdAt.
Actual (emulator): the Output's fractional-second field has its trailing zero(s) removed ('...41.98Z'), so it is not equal to ECR's own rendering of the same instant ('...41.980Z'). The stack itself reached CREATE_COMPLETE and the template's Prefix/AppliedFor and Ref were correct; only the timestamp rendering diverged. UpdatedAt is produced by the same code path and is expected to diverge identically.

## Steps to Reproduce
1. CreateStack with a template declaring one resource:
   Resources.Tmpl = {"Type": "AWS::ECR::RepositoryCreationTemplate", "Properties": {"Prefix": "<unique-prefix>", "AppliedFor": ["PULL_THROUGH_CACHE"]}}
   Outputs.CreatedAt = {"Value": {"Fn::GetAtt": ["Tmpl", "CreatedAt"]}}
   Outputs.UpdatedAt = {"Value": {"Fn::GetAtt": ["Tmpl", "UpdatedAt"]}}
2. Wait for CREATE_COMPLETE, then DescribeStacks and read the Outputs.
3. Call ecr:DescribeRepositoryCreationTemplates(prefixes=["<unique-prefix>"]) and format its createdAt as ISO-8601 with a zero-padded three-digit millisecond field.
4. Compare: when the millisecond component ends in 0 (about one creation in ten; force it by retrying), the stack Output is short by the trailing zero(s) — e.g. '...41.98Z' vs '...41.980Z'.
