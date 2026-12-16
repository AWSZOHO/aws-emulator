Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__sns.endpoint-connection-notification-with-an-event-outside-the-four-rejected
Issue-Key: ec2__sns.endpoint-connection-notification-with-an-event-outside-the-four-rejected|run#22|AssertionError|assert got == ("InvalidParameter", "Invalid connection event"), (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ec2__sns: an out-of-range VPC endpoint connection-notification event is refused with InvalidParameterValue instead of InvalidParameter 'Invalid connection event'

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyVpcEndpointConnectionNotification

## Description
Cause 1 of 1 — the connection-event validation uses the wrong error code and message.
AWS: ConnectionEvents accepts only Accept, Connect, Delete and Reject; a list naming anything else (here 'Modify') is refused with the error code InvalidParameter and the message 'Invalid connection event' (fixed text in full — AWS does not echo the offending value or the valid set in this refusal).
Emulator: refuses with code InvalidParameterValue and the message "Invalid value 'Modify' for connectionEvents. Valid values are 'Accept', 'Connect', 'Delete', 'Reject'" — a different code and a generic enumerated-value sentence.
Why: a client branching on the EC2 error code (InvalidParameter vs InvalidParameterValue are different, separately-retried codes) takes the wrong branch, and any matching on the message text fails.
Fix: the ConnectionEvents validation in the EC2 endpoint connection-notification handler. This is a separate defect from the already-filed unimplemented CreateVpcEndpointConnectionNotification stub: here the operation answers, it answers with the wrong code and message.
Traces: ec2__sns.endpoint-connection-notification-with-an-event-outside-the-four-rejected.

## Evidence
"an event list naming 'Modify' gave ('InvalidParameterValue', \"Invalid value 'Modify' for connectionEvents. Valid values are 'Accept', 'Connect', 'Delete', 'Reject'\")" — expected ('InvalidParameter', 'Invalid connection event').

## Steps to Reproduce
1. Create a VPC endpoint service and an SNS topic.
2. Create/modify a VPC endpoint connection notification with ConnectionEvents=['Modify'].
3. AWS refuses InvalidParameter 'Invalid connection event'; the emulator refuses InvalidParameterValue with an enumerated-value message.
