Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sagemaker.deploy-sagemaker-cfn-config-resources-read-back-then-gone
Issue-Key: cloudformation__sagemaker.deploy-sagemaker-cfn-config-resources-read-back-then-gone|stack_outputs#22|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sagemaker#SageMaker
Issue-Commit: 7e822343557bebcb4d5954bcd521bd4e68226dfd

# cloudformation__sagemaker: DescribeStacks returns stack Outputs with an OutputKey and NO OutputValue for a CREATE_COMPLETE stack of AWS::SageMaker::* resources, so Ref/GetAtt outputs resolve to nothing

> _Note: this issue was identified against the code base at commit `7e822343557bebcb4d5954bcd521bd4e68226dfd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
ONE net-new root cause on service cloudformation__sagemaker, grounded in the failing check cloudformation__sagemaker.deploy-sagemaker-cfn-config-resources-read-back-then-gone.

This is NOT the failure that check carried in the open issue 20261221T044404Z-cloudformation-sagemaker-6-net-new-causes-seven-aws.md: there (its cause 6) the stack ended ROLLBACK_COMPLETE because AWS::SageMaker::StudioLifecycleConfig went CREATE_FAILED. The stack now settles CREATE_COMPLETE and the check fails one call later, inside DescribeStacks' Outputs, on a key that issue's replay key does not cover.

Cause 1 of 1: a stack whose template declares six prerequisite-free SageMaker resource types (AWS::SageMaker::ModelPackageGroup, ::Hub, ::ModelCard, ::AppImageConfig, ::StudioLifecycleConfig, ::CodeRepository) and fourteen Outputs built from {"Ref": <logical id>} and {"Fn::GetAtt": [<logical id>, <attribute>]} reaches CREATE_COMPLETE, but at least one of those Outputs comes back from DescribeStacks as an entry carrying OutputKey and no OutputValue at all.
AWS: recorded behavior only for the values (the CloudFormation model marks Output$OutputValue optional). CloudFormation evaluates every declared output of a stack it reports CREATE_COMPLETE: each Outputs entry of a successfully created stack carries both OutputKey and OutputValue, and each value equals the resource attribute it names — Ref of ModelPackageGroup/Hub/CodeRepository is that resource's ARN, Ref of ModelCard/AppImageConfig/StudioLifecycleConfig is its name, and the GetAtt attributes used here (ModelPackageGroupArn, ModelPackageGroupStatus, HubArn, HubStatus, ModelCardArn, AppImageConfigArn, StudioLifecycleConfigArn, CodeRepositoryArn) equal what the matching SageMaker describe-by-name reports for the same resource. An output CloudFormation cannot evaluate is not reported without a value — the stack does not reach CREATE_COMPLETE with an unresolvable output.
Emulator: DescribeStacks reports the stack CREATE_COMPLETE and returns an Outputs list in which at least one entry has no OutputValue member, so a client indexing output values by key raises on that entry (KeyError: 'OutputValue'). This is a deliberate representation in the CloudFormation state: StoredOutput.value is Option<String> and is None 'for a declared output whose value this emulator cannot evaluate', and output_views projects that None as an absent OutputValue. The underlying defect is therefore the Ref/GetAtt resolution for these AWS::SageMaker::* resource types: at least one of the fourteen references the template declares resolves to nothing, and the stack is still completed.
Why: a client reading a stack's outputs — the documented way to hand a provisioned resource's ARN or name to the next step — gets an entry with no value and no error. Every consumer breaks the same way: indexing by OutputKey raises, a template importing the output through Fn::ImportValue/Fn::GetStackOutput reads nothing, and the stack still claims success, so the failure surfaces far from its cause instead of as a CREATE_FAILED the operator can see.
Fix: the CloudFormation resource handlers for AWS::SageMaker::ModelPackageGroup, ::Hub, ::ModelCard, ::AppImageConfig, ::StudioLifecycleConfig and ::CodeRepository — their Ref (primary identifier) and GetAtt attribute projections must supply every attribute the template may name, so the stack's output evaluation resolves each one; and the stack-completion path should not report CREATE_COMPLETE with an output it could not evaluate. The 'absent OutputValue' representation itself is the symptom, not the place to patch.
Traces: cloudformation__sagemaker.deploy-sagemaker-cfn-config-resources-read-back-then-gone, failing in its stack_outputs() helper immediately after the CREATE_COMPLETE assertion. Code citations: services/service-com-amazonaws-cloudformation-cloudformation/src/state.rs lines 1952-1965 (StoredOutput.value: Option<String>, 'None for a declared output whose value this emulator cannot evaluate') and lines 4097-4114 (output_views projects that None as an absent OutputValue).

## Evidence
Check cloudformation__sagemaker.deploy-sagemaker-cfn-config-resources-read-back-then-gone, verdict error:
  File "check_cloudformation__sagemaker_deploy_sagemaker_cfn_config_resources_read_back_then_gone.py", line 290, in run
    outputs = stack_outputs(cfn, stack_id)
  File "…", line 128, in stack_outputs
    return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
  KeyError: 'OutputValue'

The stack had already satisfied the preceding assertion (status == 'CREATE_COMPLETE'), so the divergence is in the reported Outputs, not in the provisioning outcome.

The template's fourteen outputs, each of which AWS returns with an OutputValue for this stack (the check then compares each to an independent SageMaker describe of the same resource):
  ModelGroupRef = Ref ModelGroup; ModelGroupArn = GetAtt ModelGroup.ModelPackageGroupArn; ModelGroupStatus = GetAtt ModelGroup.ModelPackageGroupStatus ('Completed')
  HubRef = Ref Hub; HubArn = GetAtt Hub.HubArn; HubStatus = GetAtt Hub.HubStatus ('InService')
  CardRef = Ref Card (the ModelCardName); CardArn = GetAtt Card.ModelCardArn
  AppImageConfigRef = Ref AppImageConfig (the name); AppImageConfigArn = GetAtt AppImageConfig.AppImageConfigArn
  StudioLifecycleConfigRef = Ref StudioLifecycleConfig (the name); StudioLifecycleConfigArn = GetAtt StudioLifecycleConfig.StudioLifecycleConfigArn
  CodeRepositoryRef = Ref CodeRepository (the ARN); CodeRepositoryArn = GetAtt CodeRepository.CodeRepositoryArn
At least one of these fourteen is reported with no OutputValue; the emulator's own code path (StoredOutput.value = None -> OutputValue omitted) is reached only for an output it could not evaluate, so the fixer should check all fourteen references of all six types rather than only the first one the client trips on. Resource names, the region and the account id in any one run are generated per run and are not requirements.

## Steps to Reproduce
1. git_clone(), boot the emulator, point a botocore cloudformation client and a sagemaker client at its data listener.
2. create_stack with a template declaring, with no prerequisites, AWS::SageMaker::ModelPackageGroup (ModelPackageGroupName, ModelPackageGroupDescription), ::Hub (HubName, HubDescription, HubDisplayName), ::ModelCard (ModelCardName, Content.ModelOverview.ModelDescription, ModelCardStatus 'Draft'), ::AppImageConfig (AppImageConfigName, KernelGatewayImageConfig.KernelSpecs[0].Name), ::StudioLifecycleConfig (StudioLifecycleConfigName, StudioLifecycleConfigAppType 'JupyterServer', base64 StudioLifecycleConfigContent) and ::CodeRepository (CodeRepositoryName, GitConfig.RepositoryUrl), each with a template tag, plus the fourteen Outputs listed in the evidence.
3. Poll describe_stacks(StackName=<stack id>) until CREATE_COMPLETE.
4. Read Stacks[0]['Outputs'] and assert every entry has both 'OutputKey' and 'OutputValue' — the emulator returns at least one entry with no 'OutputValue'. Print the entries to see which keys are missing a value.
5. Compare each value to the matching describe (describe_model_package_group, describe_hub, describe_model_card, describe_app_image_config, describe_studio_lifecycle_config, describe_code_repository) for ARNs, names and statuses.
6. Re-replay cloudformation__sagemaker.deploy-sagemaker-cfn-config-resources-read-back-then-gone to confirm the fix.
