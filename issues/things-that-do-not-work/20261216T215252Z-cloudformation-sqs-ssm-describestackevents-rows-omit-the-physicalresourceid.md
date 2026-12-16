Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sqs__ssm.cfn-getatt-unknown-queue-attribute-in-a-parameter-value-rejected
Issue-Key: cloudformation__sqs__ssm.cfn-getatt-unknown-queue-attribute-in-a-parameter-value-rejected|_rows#26|KeyError|return [("<stack>" if e["PhysicalResourceId"] == stack_id else e["LogicalResourceId"],
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudformation__sqs__ssm: DescribeStackEvents rows omit the PhysicalResourceId member

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackEvents

## Description
Cause 1 of 1: a stack event is returned without PhysicalResourceId.
AWS: recorded behavior only (Smithy: StackEvent). Every row DescribeStackEvents returns carries the PhysicalResourceId member — for the stack's own rows it is the stack id, and for a resource that has no physical id yet it is the empty string; the member is always present, which is how a caller tells a stack-level row from a resource-level row.
Emulator: at least one event row is serialized with the member absent, so indexing event['PhysicalResourceId'] raises KeyError while classifying the rows of a stack whose Fn::GetAtt names an unknown SQS queue attribute.
Why: any consumer that reads PhysicalResourceId on every event — the usual way to separate stack rows from resource rows and to find the created resource — crashes instead of reading a value; in the recorded path this hides the Fn::GetAtt refusal the check was grading.
Fix: the DescribeStackEvents serializer / stack-event state (always emit PhysicalResourceId, empty string when the resource has none).
Traces: cloudformation__sqs__ssm.cfn-getatt-unknown-queue-attribute-in-a-parameter-value-rejected.

## Evidence
Error: File "check_cloudformation__sqs__ssm_cfn_getatt_unknown_queue_attribute_in_a_parameter_value_rejected.py", line 219, in run ... KeyError: 'PhysicalResourceId' — raised while mapping DescribeStackEvents rows with ('<stack>' if e['PhysicalResourceId'] == stack_id else e['LogicalResourceId'], e['ResourceStatus'], e.get('ResourceStatusReason')).

## Steps to Reproduce
CreateStack with an AWS::SQS::Queue and an AWS::SSM::Parameter whose Value is an Fn::GetAtt naming a queue attribute that does not exist in the resource schema, then page DescribeStackEvents and read PhysicalResourceId on every row. Re-run the check in trace_ids.
