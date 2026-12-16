Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__cloudformation.deploy-extension-associations-on-application-and-environment-resolve-ids appconfig__cloudformation.extension-association-on-unknown-environment-of-stack-application-rejected
Issue-Key: appconfig__cloudformation.deploy-extension-associations-on-application-and-environment-resolve-ids|run#11|AssertionError|assert end == "CREATE_COMPLETE", f"stack ended {end!r}"
Issue-Key: appconfig__cloudformation.extension-association-on-unknown-environment-of-stack-application-rejected|run#9|AssertionError|assert end == "CREATE_COMPLETE", f"stack ended {end!r}"
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.cloudformation#CloudFormation
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig__cloudformation: a stack declaring AWS::AppConfig::ExtensionAssociation on an application and an environment ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE (1 cause)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause under `### appconfig__cloudformation`, beyond the three checks the report marks OWNED by 20261213T141520Z-appconfig-cloudformation-3-net-new-causes-updateexperimentrun-accepts.md.

Cause 1 of 1: a CloudFormation stack whose resources include AWS::AppConfig::ExtensionAssociation targeting the stack's own application and environment fails to create.
AWS: recorded behavior only — both recordings deploy a stack containing an AppConfig application, environment and one or more AWS::AppConfig::ExtensionAssociation resources and expect the stack to reach CREATE_COMPLETE, from which the checks go on to grade that the association's ResourceIdentifier resolved to the stack's application/environment ids (and, in the negative recording, how an association naming an environment that does not exist in the stack's application is refused).
Emulator: both stacks reach ROLLBACK_COMPLETE, so the resource is never created and neither the id resolution nor the negative refusal can be graded.
Why: AppConfig extension associations cannot be declared in CloudFormation at all — any template that wires an extension to an application or environment rolls the whole stack back, taking the other AppConfig resources with it.
Fix: the AWS::AppConfig::ExtensionAssociation resource handler in the CloudFormation resource registry (its create path and its ResourceIdentifier resolution for an application ARN and an '<app ARN>/environment/<env id>' ARN).
Traces: appconfig__cloudformation.deploy-extension-associations-on-application-and-environment-resolve-ids, appconfig__cloudformation.extension-association-on-unknown-environment-of-stack-application-rejected.

The resolved issues 20261130T090301Z-appconfig-cloudformation-an-aws-appconfig-extension-in-a.md and 20261207T075959Z-appconfig-cloudformation-cloudformation-stack-holding-an-aws-appconfig-extension-and.md covered earlier Extension/ExtensionAssociation stack failures; neither carries these two check ids, and the stack still rolls back.

## Evidence
Both checks fail on the same assertion after waiting for the stack to settle:
  deploy-extension-associations-on-application-and-environment-resolve-ids: "AssertionError: stack ended 'ROLLBACK_COMPLETE'" (expected 'CREATE_COMPLETE')
  extension-association-on-unknown-environment-of-stack-application-rejected: "AssertionError: stack ended 'ROLLBACK_COMPLETE'" (expected 'CREATE_COMPLETE' for the baseline stack whose association IS valid, before the unknown-environment association is graded)

No CREATE_FAILED reason is asserted by the checks, so the requirement here is the terminal stack status: a template whose every AppConfig resource is valid must reach CREATE_COMPLETE.

## Steps to Reproduce
1. Author a CloudFormation template with AWS::AppConfig::Application, AWS::AppConfig::Environment and AWS::AppConfig::ExtensionAssociation resources, the association's ResourceIdentifier being Fn::Sub/Fn::GetAtt of the stack's application ARN and of '<application ARN>/environment/<environment id>'.
2. CreateStack and wait for a terminal status — the stack reaches ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
3. Repeat with an association naming an environment id that does not belong to the stack's application — the baseline stack already rolls back, so the refusal cannot be observed.
