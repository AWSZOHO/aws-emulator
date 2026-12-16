Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sqs.deploy-redrive-policy-naming-a-missing-dead-letter-queue-rejected cloudformation__sqs.deploy-source-queue-refused-by-a-deny-all-dead-letter-queue-rejected cloudformation__sqs.deploy-stack-creates-a-queue-through-a-role-whose-source-ip-deny-rejects-the-same-direct-call
Issue-Key: cloudformation__sqs.deploy-redrive-policy-naming-a-missing-dead-letter-queue-rejected|run#26|AssertionError|assert got == want, f"handler reason {got!r}, expected {want!r}"
Issue-Key: cloudformation__sqs.deploy-source-queue-refused-by-a-deny-all-dead-letter-queue-rejected|run#27|AssertionError|assert got == want, f"handler reason {got!r}, expected {want!r}"
Issue-Key: cloudformation__sqs.deploy-stack-creates-a-queue-through-a-role-whose-source-ip-deny-rejects-the-same-direct-call|run#30|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudformation__sqs: SQS handler failures are classified InvalidRequest instead of GeneralServiceException, the echoed RedrivePolicy is re-rendered, and a stack run under a role is judged by the caller's source IP

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three root causes in CloudFormation's AWS::SQS::Queue provisioning path.

Cause 1 of 3: a resource failure caused by the downstream service's 400 is reported with the wrong error code.
AWS: recorded behaviour only (the ResourceStatusReason/handler error type of a failed resource). When the SQS CreateQueue call behind AWS::SQS::Queue is refused by SQS itself, the CloudFormation resource failure carries handler error type `GeneralServiceException` — the classification CloudFormation uses for a downstream service error — with the reason text being SQS's own message wrapped as `(Service: Sqs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)`.
Emulator: the same two failures are classified `InvalidRequest`. Observed for a RedrivePolicy naming a missing dead-letter queue and for a source queue refused by a deny-all RedriveAllowPolicy on the dead-letter queue; in the second case the reason text itself matches exactly and only the code is wrong, which isolates the classification as the defect.
Why: a client that branches on the handler error type (retryable downstream failure vs. its own malformed request) takes the wrong branch, and rollback tooling reports a caller error for a service-side refusal.
Fix: the AWS::SQS::Queue resource handler's error mapping in CloudFormation — map a downstream SQS 400 to GeneralServiceException.
Traces: cloudformation__sqs.deploy-redrive-policy-naming-a-missing-dead-letter-queue-rejected, cloudformation__sqs.deploy-source-queue-refused-by-a-deny-all-dead-letter-queue-rejected.

Cause 2 of 3: the RedrivePolicy echoed in the failure reason is re-serialised instead of being quoted as SQS received it.
AWS: recorded behaviour only. SQS's message for an unknown dead-letter target is `Value <the RedrivePolicy value as submitted> for parameter RedrivePolicy is invalid. Reason: Dead letter target does not exist.` — the fixed text is the `Value ... for parameter RedrivePolicy is invalid. Reason: Dead letter target does not exist.` frame; the variable part is the policy document exactly as the template submitted it, with maxReceiveCount as the string it was given (`{"maxReceiveCount":"3","deadLetterTargetArn":"arn:aws:sqs:<region>:<account>:<name>"}`).
Emulator: the echoed document is re-rendered with the members reordered and maxReceiveCount coerced to a number: `{"deadLetterTargetArn":"arn:aws:sqs:<region>:<account>:<name>","maxReceiveCount":3}`.
Why: the message no longer shows the client what it actually sent, so a client (or a human) diffing the echoed value against its template sees a document it never wrote.
Fix: the SQS CreateQueue/SetQueueAttributes validation path — echo the submitted attribute value verbatim in the InvalidParameterValue message rather than a re-serialised form.
Traces: cloudformation__sqs.deploy-redrive-policy-naming-a-missing-dead-letter-queue-rejected.

Cause 3 of 3: a stack deployed with a CloudFormation service role is authorized against the client's source IP rather than the role's own call.
AWS: recorded behaviour only. When a stack is created with RoleARN naming a role whose policy denies calls from the test client's source address, CloudFormation makes the resource calls itself under that role, so the source-IP deny that rejects the same direct CreateQueue does not apply: the stack reaches CREATE_COMPLETE and the queue exists.
Emulator: the stack ended `ROLLBACK_COMPLETE` with resource events [('Queue','CREATE_FAILED'), ('Queue','DELETE_COMPLETE'), ('<stack>','ROLLBACK_COMPLETE')] — the deny was applied to the stack's own resource call.
Why: any template deployed through a role carrying an aws:SourceIp condition fails for a client whose address the condition denies, even though AWS deploys it successfully; this silently breaks the standard 'restrict humans, allow the service role' pattern.
Fix: the CloudFormation stack execution path's request context — resource calls made under RoleARN must carry the service's own request context (principal and source address), not the originating client's.
Traces: cloudformation__sqs.deploy-stack-creates-a-queue-through-a-role-whose-source-ip-deny-rejects-the-same-direct-call.

## Evidence
Cause 1/2 — expected: ('Value {"maxReceiveCount":"3","deadLetterTargetArn":"arn:aws:sqs:us-west-2:<account>:<name>"} for parameter RedrivePolicy is invalid. Reason: Dead letter target does not exist. (Service: Sqs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'GeneralServiceException'). Actual: ('Value {"deadLetterTargetArn":"arn:aws:sqs:us-west-2:<account>:<name>","maxReceiveCount":3} for parameter RedrivePolicy is invalid. Reason: Dead letter target does not exist. ...', 'InvalidRequest'). For the RedriveAllowPolicy case the reason matched exactly and only the code differed ('InvalidRequest' vs 'GeneralServiceException').
Cause 3 — expected: stack status CREATE_COMPLETE. Actual: AssertionError: stack under the role ended 'ROLLBACK_COMPLETE': [('Queue', 'CREATE_FAILED'), ('Queue', 'DELETE_COMPLETE'), ('sim2real-xsvc-srcip-<id>-stack', 'ROLLBACK_COMPLETE')].

## Steps to Reproduce
1. CreateStack with an AWS::SQS::Queue whose RedrivePolicy names a non-existent dead-letter queue; read the failed resource's status reason and handler error type: code is InvalidRequest (expected GeneralServiceException) and the echoed RedrivePolicy is reordered with a numeric maxReceiveCount.
2. CreateStack with a source queue whose dead-letter queue carries a deny-all RedriveAllowPolicy: reason text matches but the code is again InvalidRequest.
3. Create a role whose policy denies calls from the client's source IP, confirm a direct sqs:CreateQueue from that address is denied, then CreateStack(RoleARN=<that role>) with the same queue: the stack rolls back instead of reaching CREATE_COMPLETE.
