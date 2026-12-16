Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns__sqs__ssm.opsitem-with-a-malformed-notification-arn-rejected
Issue-Key: sns__sqs__ssm.opsitem-with-a-malformed-notification-arn-rejected|run#8|AssertionError|assert (code, head) == ("OpsItemInvalidParameterException",
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: 1f5ab4e59a8989d7dbac808e1536533b7e40f3d3

# sns__sqs__ssm: CreateOpsItem refuses a malformed Notifications ARN with the generic OpsItemInvalidParameterException documentation text instead of "The SNS ARN entered for Notifications is not valid."

> _Note: this issue was identified against the code base at commit `1f5ab4e59a8989d7dbac808e1536533b7e40f3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateOpsItem

## Description
Cause 1 of 1: the message carried by the OpsItemInvalidParameterException that CreateOpsItem raises for a Notifications entry that is not an SNS topic ARN is the exception's generic description, not the per-parameter message AWS returns.

AWS: CreateOpsItem validates each Notifications[].Arn as an Amazon SNS topic ARN (Smithy: CreateOpsItem.Notifications -> OpsItemNotifications of OpsItemNotification{Arn: String}, documented as "The Amazon Resource Name (ARN) of an Amazon Simple Notification Service (Amazon SNS) topic ..."), and refuses a value that is not one with error OpsItemInvalidParameterException (Smithy: client error, httpError 400, members ParameterNames + Message) and HTTP 400. The recorded message is the fixed sentence "The SNS ARN entered for Notifications is not valid." — it has NO variable part; 'Notifications' is the name of the request member under validation and is fixed for this error class. The SDK appends its own parenthesised "(Service: AmazonSSM; Status Code: 400; Error Code: ...; Request ID: ...)" trailer, whose request id is per-request and is not part of the message.

Emulator: the status (400) and the error code (OpsItemInvalidParameterException) are correct, but the message is "A specified parameter argument isn't valid. Verify the available arguments and try again." — which is verbatim the Smithy documentation string of the OpsItemInvalidParameterException shape, i.e. a generic fallback used for every invalid-argument refusal rather than the message for this specific rejection.

Why: a client cannot tell WHICH argument was rejected. Every OpsItem parameter refusal is indistinguishable, so callers (and operators reading logs) that branch on, or surface, the message to pinpoint a bad notification ARN get no signal, and a retry/repair path keyed on that wording never fires.

Fix: the Notifications ARN validation in the ssm service's CreateOpsItem (OpsCenter) handler must raise OpsItemInvalidParameterException with its own message text (and name the member in ParameterNames) instead of falling back to the shape's documentation string for all invalid-parameter refusals.

Traces: sns__sqs__ssm.opsitem-with-a-malformed-notification-arn-rejected.

## Evidence
Request: CreateOpsItem(Title=<unique>, Source="sim2real", Description="malformed notification ARN", Notifications=[{Arn: "sns:us-west-2:000000000000:<topic>"}]) — the topic's real ARN with the 'arn:aws:sns:' prefix replaced by 'sns:'.
Expected: HTTP 400, Error.Code 'OpsItemInvalidParameterException', Error.Message head (before the SDK's " (Service: ..." trailer) exactly "The SNS ARN entered for Notifications is not valid."
Actual: HTTP 400, Error.Code 'OpsItemInvalidParameterException', Error.Message "A specified parameter argument isn't valid. Verify the available arguments and try again. (Service: AmazonSSM; Status Code: 400; Error Code: OpsItemInvalidParameterException; Request ID: ...; Proxy: null)" — the generic shape documentation text.

## Steps to Reproduce
1. CreateTopic in SNS and keep its ARN.
2. Call ssm:CreateOpsItem with a required Title/Source/Description and Notifications=[{"Arn": <that ARN with 'arn:aws:sns:' replaced by 'sns:'>}].
3. Read Error.Code and Error.Message from the ClientError: the code is OpsItemInvalidParameterException but the message is the generic "A specified parameter argument isn't valid. ..." rather than "The SNS ARN entered for Notifications is not valid."
