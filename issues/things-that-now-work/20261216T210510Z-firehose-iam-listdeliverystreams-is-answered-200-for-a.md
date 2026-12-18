Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__iam.list-delivery-streams-under-a-resource-tag-condition-denied
Issue-Key: firehose__iam.list-delivery-streams-under-a-resource-tag-condition-denied|_refusal#21|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {got!r}")
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# firehose__iam: ListDeliveryStreams is answered 200 for a session whose only allow is resource-tag conditioned, instead of AccessDeniedException

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDeliveryStreams

## Description
Cause 1 of 1: ListDeliveryStreams ignores the caller's identity-based policy.
AWS: ListDeliveryStreams names no resource, so a tag-conditioned allow (one whose Condition matches a resource tag) cannot authorize it even when the same policy authorizes DescribeDeliveryStream on the tagged stream. AWS refuses the call with AccessDeniedException and the message "User: <caller-arn> is not authorized to perform: firehose:ListDeliveryStreams because no identity-based policy allows the firehose:ListDeliveryStreams action" — fixed text around two variable parts taken from the request: the calling session's ARN and the action name. Once the allow is replaced by an unconditional one, the identical call succeeds.
Emulator: the call is answered HTTP 200 with {'DeliveryStreamNames': ['<stream>'], 'HasMoreDeliveryStreams': False}, so the caller reads every delivery-stream name in the Region.
Why: a client verifying least privilege is told its tag-scoped policy grants list access; a policy that AWS would block passes here, and the differential between the conditioned and the unconditional allow disappears.
Fix: the ListDeliveryStreams handler's authorization gate — the action must be matched against the caller's identity-based policy with no resource to satisfy a tag condition.
Traces: firehose__iam.list-delivery-streams-under-a-resource-tag-condition-denied. The same gate is missing on the firehose-only replay of this scenario, filed under the firehose service heading; fixing one does not close the other's replay key.

## Evidence
firehose__iam.list-delivery-streams-under-a-resource-tag-condition-denied:
AssertionError: the request was expected to be refused but succeeded: {'DeliveryStreamNames': ['sim2real-xsvc-fhtag-...'], 'HasMoreDeliveryStreams': False, 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', ...}}}
Expected: ('AccessDeniedException', "User: <session-arn> is not authorized to perform: firehose:ListDeliveryStreams because no identity-based policy allows the firehose:ListDeliveryStreams action"). DescribeDeliveryStream on the tagged stream is correctly allowed by the same policy, so only the resource-less action is mis-authorized.

## Steps to Reproduce
1. Create a delivery stream and tag it.
2. Create a role/user whose only firehose allow is Condition'ed on that resource tag, and obtain session credentials for it.
3. As that session, call DescribeDeliveryStream on the tagged stream (allowed) and then ListDeliveryStreams(Limit=10).
4. The emulator answers 200 with the stream names; AWS refuses with AccessDeniedException naming firehose:ListDeliveryStreams.
