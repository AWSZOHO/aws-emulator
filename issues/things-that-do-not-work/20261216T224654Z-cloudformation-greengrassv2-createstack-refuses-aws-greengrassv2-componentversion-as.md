Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__greengrassv2.deploy-component-version-inline-recipe-same-version-update-rejected
Issue-Key: cloudformation__greengrassv2|CreateStack|ValidationError
Issue-Finder-Service: com.amazonaws.greengrassv2#GreengrassV2
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.greengrassv2#GreengrassV2
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# cloudformation__greengrassv2: CreateStack refuses AWS::GreengrassV2::ComponentVersion as an unrecognized resource type, so an inline-recipe component version can never be deployed or its same-version update refused (1 cause)

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation does not register the AWS::GreengrassV2::ComponentVersion resource type, so every template that declares one is refused at CreateStack before any resource is provisioned.

AWS: Smithy com.amazonaws.cloudformation#CreateStack models ValidationError (client error, HTTP 400) and its TemplateBody member carries no restriction on which resource types may appear; AWS resolves the type name against its registry of supported resource types. AWS::GreengrassV2::ComponentVersion is a supported CloudFormation resource type, so a template declaring one with an InlineRecipe is ACCEPTED: CreateStack returns a StackId, the stack settles CREATE_COMPLETE, the component version exists in Greengrass, and a stack UPDATE that re-declares the SAME ComponentVersion (same component name and version) is what the check then grades — AWS refuses that update and the stack rolls back, because a component version that already exists cannot be published twice. The "Template format error: Unrecognized resource types: [...]" message is the message AWS reserves for a type name that is genuinely not in its registry; its fixed text is "Template format error: Unrecognized resource types: " and the bracketed list is the set of unresolved type names taken from the request's template.
Emulator: CreateStack refuses the template outright. Observed, verbatim: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::GreengrassV2::ComponentVersion]` — HTTP 400 ValidationError where AWS answers 200 with a StackId. The check therefore never reaches its subject at all, which is the same-version re-publish refusal on UPDATE.
Why: a client cannot manage Greengrass components as infrastructure-as-code against this emulator. Any CDK/CloudFormation estate that publishes a component version fails at the very first API call with a template-format error, which a client reads as "my template is malformed" rather than "this emulator does not implement the type"; and because the stack is never created, none of the downstream behaviour (component state reaching DEPLOYABLE, the duplicate-version update refusal, the rollback, the delete) can be exercised or trusted.
Fix: the CloudFormation resource-type registry and a provisioning handler for AWS::GreengrassV2::ComponentVersion — register the type so templates parse, provision it by calling the greengrassv2 CreateComponentVersion path (InlineRecipe), expose its component-version ARN as the physical resource id, and refuse an update that re-publishes an already-existing component name/version so the stack enters UPDATE_ROLLBACK_COMPLETE as AWS does.
Note: the open issue 20261109T122953Z-cloudformation-greengrassv2-iot-createstack-refuses-aws-greengrassv2-componentversion.md reports the same unregistered types under the DIFFERENT report heading `### cloudformation__greengrassv2__iot` and owns only that heading's two checks; the check filed here is listed under `### cloudformation__greengrassv2` and is marked neither ALREADY FILED nor OWNED, so it is filed separately. A fix that registers AWS::GreengrassV2::ComponentVersion will very likely close both.
Traces: cloudformation__greengrassv2.deploy-component-version-inline-recipe-same-version-update-rejected.

## Evidence
Suite: 79/132 passed (59.8%). Per-service: cloudformation__greengrassv2 0/1 (0%), 1 failed.

[error] cloudformation__greengrassv2.deploy-component-version-inline-recipe-same-version-update-rejected
  Error detail, verbatim (tail): `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::GreengrassV2::ComponentVersion]`
  Expected: CreateStack on a template declaring an AWS::GreengrassV2::ComponentVersion with an InlineRecipe -> HTTP 200 with a StackId; DescribeStacks settles CREATE_COMPLETE; the component version is listed by greengrassv2 ListComponentVersions; a subsequent UpdateStack re-declaring the same component name and version is refused and the stack rolls back.
  Actual: HTTP 400 ValidationError at the first call; no stack and no component version are ever created, so nothing after step 1 is exercised. The generated stack/component names are per-run values; the requirement is that the resource type resolves at all.

## Steps to Reproduce
1. Boot the emulator.
2. cloudformation CreateStack with a template whose Resources contain one AWS::GreengrassV2::ComponentVersion with an InlineRecipe (RecipeFormatVersion 2020-01-25, a ComponentName, a ComponentVersion and one linux manifest).
3. Observe HTTP 400 ValidationError "Template format error: Unrecognized resource types: [AWS::GreengrassV2::ComponentVersion]" instead of a 200 with a StackId.
4. After the fix: wait for CREATE_COMPLETE, confirm greengrassv2 ListComponentVersions names the version, then UpdateStack re-declaring the same component name/version and confirm the update is refused and the stack rolls back.
5. Re-replay cloudformation__greengrassv2.deploy-component-version-inline-recipe-same-version-update-rejected.
