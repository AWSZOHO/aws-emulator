Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation__sqs.cloudcontrol-create-vetoed-by-failing-lambda-hook-is-rejected cloudcontrol__cloudformation__sqs.fail-mode-update-hook-vetoes-cloudcontrol-queue-patch-rejected cloudcontrol__cloudformation__sqs.queue-policy-provisioned-by-stack-but-cloudcontrol-create-rejected
Issue-Key: cloudformation|DescribeType|TypeNotFoundException
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudcontrol__cloudformation__sqs: DescribeType cannot resolve a hook type provisioned by a stack, and does not know the AWS::SQS::QueuePolicy resource type

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeType

## Description
Two root causes, both surfacing as TypeNotFoundException from CloudFormation DescribeType.

Cause 1 of 2: a private HOOK type created by a stack is not registered in the type registry, so DescribeType cannot find it.
AWS: recorded behaviour only (DescribeType models TypeNotFoundException with message `The type '<TypeName>' cannot be found.` — fixed text with the requested type name as its only variable part). After a stack provisions a hook (Type=HOOK, TypeName such as `Simreal::Ccgate::<suffix>`), DescribeType(Type='HOOK', TypeName=<alias>) succeeds and returns the type's configuration; it is only after the hook's stack is deleted that DescribeType answers TypeNotFoundException with that message.
Emulator: DescribeType answers TypeNotFoundException `The type 'Simreal::Ccgate::H294aa0703e' cannot be found.` (and `The type 'Simreal::Ccpatch::H7df80edf7c' cannot be found.`) while the hook's stack is still alive, so the whole hook-veto scenario (a failing Lambda hook vetoing a Cloud Control create, and a fail-mode update hook vetoing a Cloud Control patch) can never be exercised.
Why: a client that registers a hook through CloudFormation cannot read it back, so it cannot verify the hook is active, and Cloud Control requests are never gated by it — a veto that AWS applies silently does not happen.
Fix: CloudFormation's type registry — a stack that provisions a hook must register the type so DescribeType resolves it, and TypeNotFoundException must be reserved for types that truly are absent.
Traces: cloudcontrol__cloudformation__sqs.cloudcontrol-create-vetoed-by-failing-lambda-hook-is-rejected, cloudcontrol__cloudformation__sqs.fail-mode-update-hook-vetoes-cloudcontrol-queue-patch-rejected.

Cause 2 of 2: the first-party resource type AWS::SQS::QueuePolicy is absent from the type registry.
AWS: recorded behaviour only. DescribeType(Type='RESOURCE', TypeName='AWS::SQS::QueuePolicy') resolves — it is a public AWS-provided resource type usable from both CloudFormation and Cloud Control.
Emulator: DescribeType answers TypeNotFoundException `The type 'AWS::SQS::QueuePolicy' cannot be found.`
Why: a client cannot discover the schema of a type it is allowed to provision, and tooling that reads the registry before issuing a Cloud Control call (as the AWS CLI and CDK do) fails before the call is made.
Fix: register AWS::SQS::QueuePolicy (and the other first-party types the emulator provisions) in CloudFormation's type registry so DescribeType resolves them.
Traces: cloudcontrol__cloudformation__sqs.queue-policy-provisioned-by-stack-but-cloudcontrol-create-rejected.

## Evidence
Cause 1 — expected: DescribeType(Type='HOOK', TypeName='Simreal::Ccgate::<suffix>') returns the live hook while its stack exists. Actual: botocore.errorfactory.TypeNotFoundException: An error occurred (TypeNotFoundException) when calling the DescribeType operation: The type 'Simreal::Ccgate::H294aa0703e' cannot be found. (same for 'Simreal::Ccpatch::H7df80edf7c').
Cause 2 — expected: DescribeType(Type='RESOURCE', TypeName='AWS::SQS::QueuePolicy') resolves. Actual: TypeNotFoundException: The type 'AWS::SQS::QueuePolicy' cannot be found.

## Steps to Reproduce
1. Deploy a stack that provisions a private HOOK type, then call cloudformation:DescribeType(Type='HOOK', TypeName=<the hook's alias>) — TypeNotFoundException while the stack is alive.
2. Call cloudformation:DescribeType(Type='RESOURCE', TypeName='AWS::SQS::QueuePolicy') — TypeNotFoundException.
