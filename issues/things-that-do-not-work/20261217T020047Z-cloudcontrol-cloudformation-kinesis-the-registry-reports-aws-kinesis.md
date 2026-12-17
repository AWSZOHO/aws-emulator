Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation__kinesis.stream-consumer-update-rejected-while-stream-tag-patch-applies
Issue-Key: cloudcontrol__cloudformation__kinesis.stream-consumer-update-rejected-while-stream-tag-patch-applies|run#5|AssertionError|assert consumer_info["ProvisioningType"] == "IMMUTABLE", (
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# cloudcontrol__cloudformation__kinesis: the registry reports AWS::Kinesis::StreamConsumer as FULLY_MUTABLE, so its UpdateResource is not refused as unsupported

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeType

## Description
ONE net-new root cause.

Cause 1 of 1: AWS::Kinesis::StreamConsumer is registered with the wrong provisioning type.
AWS: cloudformation:DescribeType(Type="RESOURCE", TypeName="AWS::Kinesis::StreamConsumer") reports ProvisioningType IMMUTABLE — the type has no update handler, which is why Cloud Control refuses UpdateResource on it with UnsupportedActionException (Smithy: com.amazonaws.cloudcontrol#UnsupportedActionException, errorKind client, @httpError 405; the recorded wire status for this service is 400) and Message "Resource type AWS::Kinesis::StreamConsumer does not support UPDATE action" — fixed text apart from the TypeName copied from the request — while the FULLY_MUTABLE AWS::Kinesis::Stream accepts the same tag patch.
Emulator: the registry reports the consumer type as 'FULLY_MUTABLE'.
Why: ProvisioningType is how callers (and Cloud Control's own action gate) decide whether a resource can be patched in place or must be replaced. Reported as FULLY_MUTABLE, an immutable resource appears patchable, so a caller issues an update that AWS would refuse outright and deployment planners choose an in-place change where a replacement is required.
Fix: the type-registry entry for AWS::Kinesis::StreamConsumer (its ProvisioningType and handler set), which the UpdateResource action gate must then honour.
Traces: cloudcontrol__cloudformation__kinesis.stream-consumer-update-rejected-while-stream-tag-patch-applies.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1).

cloudcontrol__cloudformation__kinesis.stream-consumer-update-rejected-while-stream-tag-patch-applies: AssertionError "the registry reports AWS::Kinesis::StreamConsumer as 'FULLY_MUTABLE', expected IMMUTABLE". The check goes on to require cc.update_resource on the consumer ARN to answer ('UnsupportedActionException', 'Resource type AWS::Kinesis::StreamConsumer does not support UPDATE action') while leaving Kinesis untouched, and the same tag patch on the parent stream to apply.

## Steps to Reproduce
Boot the emulator; cf = boto3.client("cloudformation", endpoint_url=<emulator>), cc = boto3.client("cloudcontrol", endpoint_url=<emulator>).

1. cf.describe_type(Type="RESOURCE", TypeName="AWS::Kinesis::StreamConsumer")["ProvisioningType"] → must be "IMMUTABLE"; observed "FULLY_MUTABLE".
2. Create a Kinesis stream and a stream consumer through Cloud Control, then cc.update_resource(TypeName="AWS::Kinesis::StreamConsumer", Identifier=<consumer ARN>, PatchDocument='[{"op":"add","path":"/Tags","value":[{"Key":"k","Value":"v"}]}]') → must be UnsupportedActionException "Resource type AWS::Kinesis::StreamConsumer does not support UPDATE action" and Kinesis must show no change.
