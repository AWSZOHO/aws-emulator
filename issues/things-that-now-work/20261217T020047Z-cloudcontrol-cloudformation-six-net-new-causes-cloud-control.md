Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation.cloudcontrol-delete-hands-hook-current-model-as-resource-properties cloudcontrol__cloudformation.lambda-hook-on-cloudcontrol-sees-no-previous-properties-on-create-and-prior-state-on-update cloudcontrol__cloudformation.cloudcontrol-guard-hook-alias-in-reserved-aws-namespace-rejected cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types cloudcontrol__cloudformation.cloudcontrol-failed-stack-update-keeps-applied-termination-protection cloudcontrol__cloudformation.cloudcontrol-unactivated-public-third-party-type-rejected-as-not-found cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled
Issue-Key: cloudcontrol__cloudformation.cloudcontrol-delete-hands-hook-current-model-as-resource-properties|_report#14|AssertionError|assert token, f"the request carries no hooks request token: {answer['ProgressEvent']!r}"
Issue-Key: cloudcontrol__cloudformation.lambda-hook-on-cloudcontrol-sees-no-previous-properties-on-create-and-prior-state-on-update|_summary#15|AssertionError|assert isinstance(token, str) and token, f"the request carries no hooks token: {answer!r}"
Issue-Key: cloudcontrol__cloudformation.cloudcontrol-guard-hook-alias-in-reserved-aws-namespace-rejected|_registered_arn#15|Timeout|time.sleep(2)
Issue-Key: cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update|_registered_arn#15|Timeout|time.sleep(2)
Issue-Key: cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id|_returned#16|AssertionError|assert code == "returned", f"GetResource {type_name} refused: {code!r} {detail!r}"
Issue-Key: cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id|_returned#16|AssertionError|assert code == "returned", f"GetResource {type_name} refused: {code!r} {detail!r}"
Issue-Key: cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types|_physical_id#23|AssertionError|assert re.fullmatch(pattern, pid), f"{logical_id} physical id {pid!r} !~ {pattern!r}"
Issue-Key: cloudcontrol__cloudformation|UpdateResource|ValidationException
Issue-Key: cloudcontrol__cloudformation.cloudcontrol-unactivated-public-third-party-type-rejected-as-not-found|_public_inactive#3|AssertionError|assert inactive, f"the registry lists no inactive public {_PREFIX} resource type: {listed!r}"
Issue-Key: cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled|_refusal#17|AssertionError|raise AssertionError(f"the call was expected to be refused, it answered {answer!r}")
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# cloudcontrol__cloudformation: six net-new causes — Cloud Control requests invoke no CloudFormation Hooks, stack-provisioned resources cannot be read back, and the registry/physical-id surface diverges

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
SIX net-new root causes where Cloud Control and CloudFormation meet. A fixer must close all six. Model citations are from services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json.

Cause 1 of 6: a Cloud Control request invokes no CloudFormation Hooks and carries no HooksRequestToken.
AWS: ProgressEvent carries HooksRequestToken, "the unique token representing the Hooks operation for the request" (Smithy: ProgressEvent.HooksRequestToken, target RequestToken, @length(1,128), @pattern ^[-A-Za-z0-9+/=]+$). Every CreateResource/UpdateResource/DeleteResource that an activated hook targets returns that token, reports the hook in ProgressEvent/HooksProgressEvent, and the same token resolves in cloudformation.ListHookResults(TargetType="CLOUD_CONTROL", TargetId=<token>) with one row per hook (Status HOOK_COMPLETE_SUCCEEDED / HOOK_COMPLETE_FAILED and a HookStatusReason).
Emulator: the ProgressEvent carries no HooksRequestToken member at all (verified on a CREATE of AWS::CloudFormation::Stack and of AWS::SSM::Parameter, both reaching OperationStatus SUCCESS), so no hook is invoked and no hook result can be correlated.
Why: hooks are the guardrail mechanism — a proscribed configuration that a hook must veto is provisioned instead, and compliance tooling that reads hook results for a Cloud Control request finds none and reports the request as unexamined.
Traces: cloudcontrol__cloudformation.cloudcontrol-delete-hands-hook-current-model-as-resource-properties, cloudcontrol__cloudformation.lambda-hook-on-cloudcontrol-sees-no-previous-properties-on-create-and-prior-state-on-update; the two guard-hook checks below exercise the same surface and do not complete within the harness's 60 s budget while waiting on it: cloudcontrol__cloudformation.cloudcontrol-guard-hook-alias-in-reserved-aws-namespace-rejected and cloudcontrol__cloudformation.cloudcontrol-guard-hook-sees-no-previous-template-on-stack-create-but-last-deployed-on-update.
Fix: the Cloud Control request pipeline (hook invocation and the HooksRequestToken/HooksProgressEvent members) and CloudFormation's hook-result store for TargetType CLOUD_CONTROL.

Cause 2 of 6: Cloud Control cannot read a resource a CloudFormation stack provisioned.
AWS: a resource created by a stack is the same resource Cloud Control reads: GetResource(TypeName=<type>, Identifier=<the stack's PhysicalResourceId>) answers HTTP 200 with the resource's model, for AWS::IAM::Role by role name and for AWS::EC2::VPC by vpc id alike.
Emulator: GetResource is refused with ResourceNotFoundException "<TypeName> Handler returned status FAILED: Resource of type '<TypeName>' with identifier '<physical id>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)" for resources the stack reports as CREATE_COMPLETE.
Why: Cloud Control and CloudFormation do not agree on what exists in the account. Any workflow that deploys with a template and then reads or patches individual resources through Cloud Control — the documented pattern — fails on every resource, and a caller cannot distinguish a deleted resource from one the emulator simply cannot see.
Traces: cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id, cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id.
Fix: the Cloud Control read handlers' state, which must resolve against the owning service's store (the same one the CFN provisioner writes) rather than a Cloud-Control-private one.

Cause 3 of 6: the physical resource id CloudFormation assigns to AWS::EC2::VPCEndpointService is a synthesised stack name, not a service id.
AWS: the physical id of an AWS::EC2::VPCEndpointService is the endpoint service id EC2 mints, of the form vpce-svc-<17 hex characters>.
Emulator: the physical id is the stack-style composite '<stack name>-<logical id>-<suffix>' (e.g. 'sim2real-ccget-48c7c76bc233-EndpointService-C961E1B4F245').
Why: the physical id is what callers hand to ec2:DescribeVpcEndpointServiceConfigurations and to Cloud Control; a name-shaped id matches nothing, so the resource cannot be addressed outside the stack that made it.
Traces: cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types.
Fix: the AWS::EC2::VPCEndpointService provisioner, which must take the physical id from the minted service id rather than the default generated-name path.

Cause 4 of 6: UpdateResource refuses a `replace` of AWS::CloudFormation::Stack's TemplateBody.
AWS: patching a Cloud-Control-managed stack's TemplateBody with a `replace` op is accepted and drives the stack update (the request stays IN_PROGRESS while CloudFormation applies it).
Emulator: ValidationException "Invalid patch update: writeOnlyProperties [/TemplateBody] can only be updated using 'add' operation".
Why: the only way to change a stack through Cloud Control is refused, so a caller cannot update a stack it created through Cloud Control — and the check that a failed stack update preserves an applied termination-protection setting never runs.
Traces: cloudcontrol__cloudformation.cloudcontrol-failed-stack-update-keeps-applied-termination-protection.
Fix: UpdateResource's write-only-property patch rules for AWS::CloudFormation::Stack.

Cause 5 of 6: the registry holds no inactive PUBLIC third-party types.
AWS: cloudformation:ListTypes(Visibility="PUBLIC") includes third-party types (e.g. the AWSQS:: namespace) that the account has not activated; Cloud Control refuses an unactivated public type as not found, which only means something if such a type is listable.
Emulator: the registry lists none — the check reports "the registry lists no inactive public AWSQS:: resource type: []".
Why: a caller cannot discover any activatable third-party type, so the whole activate-then-use path is untestable and an unactivated-type refusal can never be distinguished from an unknown-type one.
Traces: cloudcontrol__cloudformation.cloudcontrol-unactivated-public-third-party-type-rejected-as-not-found.
Fix: the type-registry seed for PUBLIC third-party types and their activation state.

Cause 6 of 6: CreateGeneratedTemplate accepts a resource type the registry does not know.
AWS: the IaC generator refuses a generated-template request naming an unregistered resource type (recorded behavior: the call is refused, nothing is created).
Emulator: HTTP 200 with {'GeneratedTemplateId': 'arn:aws:cloudformation:<region>:<account>:generatedtemplate/<uuid>'} — the generated template is created.
Why: a caller is told it can import resources of a type that does not exist; the generated template is then unusable, and the error surfaces much later, far from the request that caused it.
Traces: cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled.
Fix: CreateGeneratedTemplate's validation of each Resources[].ResourceType against the type registry.

Related open issue that does NOT cover these causes: 20261216T220230Z-cloudcontrol-cloudformation-sqs-describetype-cannot-resolve-a-hook concerns DescribeType failing to resolve a stack-provisioned hook type and AWS::SQS::QueuePolicy; it carries the replay keys of the checks the suite marked OWNED, not the six above.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1). Stack names, physical ids, request tokens and uuids below are per-run fill-ins of the template.

Cause 1 — cloudcontrol__cloudformation.cloudcontrol-delete-hands-hook-current-model-as-resource-properties: "the request carries no hooks request token: {'TypeName': 'AWS::CloudFormation::Stack', 'Identifier': 'arn:aws:cloudformation:...:stack/<name>/<uuid>', 'Operation': 'CREATE', 'OperationStatus': 'SUCCESS', 'ResourceModel': '{\"StackId\":...,\"StackStatus\":\"CREATE_COMPLETE\"...}'}" — ProgressEvent.HooksRequestToken absent. cloudcontrol__cloudformation.lambda-hook-on-cloudcontrol-sees-no-previous-properties-on-create-and-prior-state-on-update: "the request carries no hooks token" on an AWS::SSM::Parameter CREATE that reached SUCCESS. The two guard-hook checks report "Check timed out after 60.0s".

Cause 2 — cloudcontrol__cloudformation.deploy-account-types-getresource-by-stack-physical-id: "GetResource AWS::IAM::Role refused: 'ResourceNotFoundException' \"AWS::IAM::Role Handler returned status FAILED: Resource of type 'AWS::IAM::Role' with identifier '<role name>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)\"". cloudcontrol__cloudformation.deploy-ec2-network-types-getresource-by-stack-physical-id: the same for AWS::EC2::VPC with identifier 'vpc-0000000000000008f'.

Cause 3 — cloudcontrol__cloudformation.deploy-cloudcontrol-rejects-ecs-service-physical-id-reads-other-stack-types: "EndpointService physical id 'sim2real-ccget-48c7c76bc233-EndpointService-C961E1B4F245' !~ 'vpce-svc-[0-9a-f]{17}'".

Cause 4 — cloudcontrol__cloudformation.cloudcontrol-failed-stack-update-keeps-applied-termination-protection: ClientError (ValidationException) when calling UpdateResource: "Invalid patch update: writeOnlyProperties [/TemplateBody] can only be updated using 'add' operation".

Cause 5 — cloudcontrol__cloudformation.cloudcontrol-unactivated-public-third-party-type-rejected-as-not-found: "the registry lists no inactive public AWSQS:: resource type: []".

Cause 6 — cloudcontrol__cloudformation.iac-generator-unregistered-type-rejected-while-cloudcontrol-stack-is-modelled: "the call was expected to be refused, it answered {'GeneratedTemplateId': 'arn:aws:cloudformation:us-west-2:<account>:generatedtemplate/<uuid>', ... 'HTTPStatusCode': 200}".

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>), cf = boto3.client("cloudformation", endpoint_url=<emulator>).

Cause 1: register and activate a hook (AWS::CloudFormation::LambdaHook or GuardHook) targeting AWS::SSM::Parameter, then cc.create_resource(TypeName="AWS::SSM::Parameter", DesiredState=...) and poll to SUCCESS → the ProgressEvent must carry HooksRequestToken, and cf.list_hook_results(TargetType="CLOUD_CONTROL", TargetId=<that token>) must return one row for the hook; observed no HooksRequestToken member at all.
Cause 2: cf.create_stack with a template declaring an AWS::IAM::Role (and separately an AWS::EC2::VPC), wait for CREATE_COMPLETE, read the PhysicalResourceId from cf.describe_stack_resource, then cc.get_resource(TypeName="AWS::IAM::Role", Identifier=<that id>) → must be HTTP 200 with the role's model; observed ResourceNotFoundException.
Cause 3: deploy a stack with an AWS::EC2::VPCEndpointService and read its PhysicalResourceId → must match vpce-svc-[0-9a-f]{17}; observed '<stack>-<logical id>-<suffix>'.
Cause 4: create a stack through cc.create_resource(TypeName="AWS::CloudFormation::Stack", ...), then cc.update_resource(TypeName="AWS::CloudFormation::Stack", Identifier=<stack id>, PatchDocument='[{"op":"replace","path":"/TemplateBody","value":"<new template>"}]') → must be accepted; observed ValidationException about writeOnlyProperties.
Cause 5: cf.list_types(Visibility="PUBLIC") → must include unactivated third-party types such as the AWSQS:: namespace; observed none.
Cause 6: cf.create_generated_template(GeneratedTemplateName="<name>", Resources=[{"ResourceType": "<an unregistered type>", "ResourceIdentifier": {...}}]) → must be refused; observed HTTP 200 with a GeneratedTemplateId.
