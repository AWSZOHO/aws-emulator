Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ssm__stepfunctions.sam-state-machine-create-stack-without-auto-expand-rejected cloudformation__ssm__stepfunctions.sam-state-machine-inline-ref-and-substitution-resolve-in-definition
Issue-Key: cloudformation__ssm__stepfunctions.sam-state-machine-create-stack-without-auto-expand-rejected|run#18|AssertionError|assert result == param, f"deployed machine Result {result!r}, expected {param!r}"
Issue-Key: cloudformation__ssm__stepfunctions|CreateChangeSet|ValidationError
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sfn#AWSStepFunctions com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudformation__ssm__stepfunctions: SAM state-machine definitions keep unresolved Ref/substitution placeholders and a change set refuses the substitution dependency

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Cause 1 of 2: a Ref inside a serverless state-machine definition is never resolved.
AWS: recorded behavior only. After the SAM transform expands, the deployed state machine's definition holds the resolved value — a Ref to a template parameter/resource is replaced by that value (e.g. the SSM parameter name the stack created), not by the intrinsic itself.
Emulator: the deployed machine's definition still contains the raw intrinsic, {'Ref': 'Param'}, where the resolved string was expected.
Why: the state machine is deployed with a definition that cannot execute — every task that reads the substituted field gets a JSON object instead of the resource name — so a stack that deploys successfully produces a broken machine.
Fix: the intrinsic resolution applied to AWS::Serverless::StateMachine definition bodies (DefinitionSubstitutions / inline Definition) during transform expansion.
Traces: cloudformation__ssm__stepfunctions.sam-state-machine-create-stack-without-auto-expand-rejected.

Cause 2 of 2: a change set for an inline serverless state machine with substitutions is refused as an unresolved dependency.
AWS: recorded behavior only. CreateChangeSet for a template whose AWS::Serverless::StateMachine carries an inline Definition with DefinitionSubstitutions is accepted (the substitution key is not a resource reference), and the executed change set resolves the substitution in the deployed definition.
Emulator: CreateChangeSet is refused HTTP 400 ValidationError with message "Template format error: Unresolved resource dependencies [Value] in the Resources block of the template" — it treats the substitution key as a resource logical id.
Why: the template cannot be deployed at all; the caller is told its template is malformed when it is valid, so no SAM state machine using DefinitionSubstitutions can be used.
Fix: template validation / dependency resolution for AWS::Serverless::StateMachine DefinitionSubstitutions (exclude substitution keys from resource-dependency resolution).
Traces: cloudformation__ssm__stepfunctions.sam-state-machine-inline-ref-and-substitution-resolve-in-definition.

## Evidence
Cause 1 — AssertionError: deployed machine Result {'Ref': 'Param'}, expected 'sim2real-xsvc-samcap-<suffix>-param'.
Cause 2 — botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateChangeSet operation: Template format error: Unresolved resource dependencies [Value] in the Resources block of the template.

## Steps to Reproduce
1. Deploy a SAM template (Transform: AWS::Serverless-2016-10-31) with an AWS::Serverless::StateMachine whose inline definition Refs a template parameter/resource, using CAPABILITY_AUTO_EXPAND; then read the deployed definition with states.describe_state_machine.
2. CreateChangeSet for the same template where the state machine carries DefinitionSubstitutions keyed 'Value'. Re-run both checks in trace_ids.
