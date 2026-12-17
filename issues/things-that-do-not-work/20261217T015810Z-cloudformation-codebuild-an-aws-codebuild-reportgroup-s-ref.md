Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-name-change-replaces-the-group cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-type-change-replaces-the-group cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-custom-named-type-change-rejected
Issue-Key: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-name-change-replaces-the-group|run#13|AssertionError|assert (out["GroupRef"], out["GroupArn"]) == (first_arn, first_arn), (
Issue-Key: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-type-change-replaces-the-group|_generated_name#10|AssertionError|assert m is not None, f"{arn!r} is not a report group ARN of this account and Region"
Issue-Key: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-custom-named-type-change-rejected|run#22|AssertionError|assert any(taken in r and "HandlerErrorCode: AlreadyExists" in r for r in reasons), (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# cloudformation__codebuild: an AWS::CodeBuild::ReportGroup's Ref is the group name, not its ARN, and a property change is answered with an emulator-authored NotImplemented reason instead of being replaced or refused as AlreadyExists

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new CloudFormation/CodeBuild resource causes. The open issues 20261109T181128Z-cloudformation-codebuild-resources-reportgroup-physical-id-is-the.md and 20261211T124625Z-cloudformation-codebuild-an-aws-codebuild-reportgroup-s-physicalresourceid.md own the replay keys of two sibling checks in this same service (which the report marks OWNED and which are skipped here); they do NOT carry the keys of the two checks below, so both causes are filed as net-new and must be closed on those checks.

2 causes.

Cause 1 of 2: a replaced AWS::CodeBuild::ReportGroup's Ref resolves to a name rather than the report-group ARN.
AWS: recorded behavior — for AWS::CodeBuild::ReportGroup, Ref returns the report group's ARN, which is the same value as Fn::GetAtt <Logical>.Arn; the ARN has the form arn:<partition>:codebuild:<region>:<account>:report-group/<name>. After a name change or a type change forces a replacement, the stack's Ref and GetAtt Arn outputs for that resource are both the NEW group's ARN.
Emulator: after a name change the stack's Ref output is the bare group name while GetAtt Arn is the ARN, so the two disagree; after a type change the Ref output is a CloudFormation-generated physical name of the form <stack>-<Logical>-<suffix>, which is not a report-group ARN of the account and Region at all and names no group CodeBuild can resolve.
Why: any template that passes Ref of a report group into another resource or an output — an IAM policy resource, a CodeBuild project's reportGroup reference, a cross-stack export — receives a string that is not an ARN, so the consumer is misconfigured or the dependent call is refused.
Fix: the AWS::CodeBuild::ReportGroup resource handler's physical-resource-id/Ref projection (and the replacement path that mints a new one).
Traces: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-name-change-replaces-the-group, cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-type-change-replaces-the-group.

Cause 2 of 2: changing a custom-named ReportGroup's Type is answered with an emulator-authored NotImplemented reason.
AWS: recorded behavior — AWS::CodeBuild::ReportGroup's Type is a create-only property, so changing it on a group with an explicit Name forces a replacement; because the replacement must create a group with the same name that still exists, CloudFormation reports the resource UPDATE_FAILED with ResourceStatusReason "Report Group already exists : <name>" (fixed text "Report Group already exists : " plus the group's name taken from the template's Name property) and HandlerErrorCode AlreadyExists, and the existing group is kept.
Emulator: the resource's failure reason is "NotImplemented: this emulator does not change the properties of an existing AWS::CodeBuild::ReportGroup in place; the resource was left as it is." — emulator-authored text that announces the emulator, carries no HandlerErrorCode, and names neither the service nor the colliding name. A fixed issue, 20261111T111216Z-cloudformation-codebuild-in-place-update-of-aws-codebuild-project-is.md, removed exactly this reason for AWS::CodeBuild::Project; the ReportGroup handler still emits it.
Why: a deployer that reads the failure reason to tell a name collision (retryable by renaming) from an unsupported change gets neither, and no HandlerErrorCode to branch on.
Fix: the AWS::CodeBuild::ReportGroup resource handler's update path — classify Type/Name as create-only, drive the replacement, and report the AlreadyExists collision with the service's reason text.
Traces: cloudformation__codebuild.deploy-cfn-codebuild-reportgroup-custom-named-type-change-rejected.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service cloudformation__codebuild — 3 surviving mismatches (the other 3 failures in this service are marked OWNED and skipped):
- deploy-cfn-codebuild-reportgroup-name-change-replaces-the-group: "AssertionError: Ref 'sim2real-xsvc-rgname-a-e60b0f1f38eb' and GetAtt Arn 'arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-xsvc-rgname-a-e60b0f1f38eb' must both be 'arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-xsvc-rgname-a-e60b0f1f38eb'" — Ref is the name.
- deploy-cfn-codebuild-reportgroup-type-change-replaces-the-group: "AssertionError: 'sim2real-xsvc-rgtype-d963126bc774-Group-6DDFB89FFA2A' is not a report group ARN of this account and Region".
- deploy-cfn-codebuild-reportgroup-custom-named-type-change-rejected: "AssertionError: the Group UPDATE_FAILED reason must hold 'Report Group already exists : sim2real-xsvc-rgnamed-a-fd983b2068ec' and HandlerErrorCode AlreadyExists; reasons were ['NotImplemented: this emulator does not change the properties of an existing AWS::CodeBuild::ReportGroup in place; the resource was left as it is.']".
Model evidence: smithy_query shape ReportGroup — arn is the group's identifier member (NonEmptyString) and name is ReportGroupName @length 2..128; the ARN form arn:<partition>:codebuild:<region>:<account>:report-group/<name> is what CodeBuild's own reads return, so Ref must carry it.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Deploy a stack with an AWS::CodeBuild::ReportGroup (Type TEST, no Name) and outputs Ref and Fn::GetAtt Arn; change the Name property and update — the Ref output comes back as the group name, not its ARN.
3. Deploy a ReportGroup and change its Type — the Ref output is a generated <stack>-<Logical>-<suffix> physical name that is not a report-group ARN.
4. Deploy a ReportGroup with an explicit Name, then change its Type — DescribeStackEvents shows the resource UPDATE_FAILED with the NotImplemented reason instead of 'Report Group already exists : <name>' / HandlerErrorCode AlreadyExists.
5. Re-replay the three check ids in trace_ids.
