Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__sqs.stage-fifo-send-without-group-id-rejected-as-400-nothing-enqueued
Issue-Key: apigateway__sqs.stage-fifo-send-without-group-id-rejected-as-400-nothing-enqueued|run#32|AssertionError|assert err == want, f"the stage's 400 carried {err!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.sqs#AmazonSQS
Issue-Commit: f422e3ac0ce2b5159927949f0452b1b044761853

# apigateway__sqs: a FIFO SendMessage with no MessageGroupId relayed through a REST stage AWS integration answers 400 with a body that is not SQS's <ErrorResponse> query document (no Type/Code/Message)

> _Note: this issue was identified against the code base at commit `f422e3ac0ce2b5159927949f0452b1b044761853`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessage

## Description
Cause 1 of 1: the body SQS serves for a query-protocol (form-encoded `Action=SendMessage`) refusal relayed through an API Gateway REST `AWS` service integration is not an SQS `<ErrorResponse>` XML document, so the stage's (correct) 400 carries no Type/Code/Message a client can read. Failing check ids for this cause: apigateway__sqs.stage-fifo-send-without-group-id-rejected-as-400-nothing-enqueued.

AWS: a REST stage with an `AWS` integration whose uri is `arn:aws:apigateway:<region>:sqs:path/<account>/<queue>` posts a form-encoded `Action=SendMessage&MessageBody=...` body (Content-Type application/x-www-form-urlencoded) to SQS's query-compatible front door and passes SQS's answer through unchanged. For that query-protocol surface, a send to a FIFO queue that omits MessageGroupId is refused with HTTP 400 and the SQS query error document, whose root element is `ErrorResponse` and which carries Type=`Sender`, Code=`MissingParameter`, Message=`The request must contain the parameter MessageGroupId.`; the accepted twin answers 200 with a `SendMessageResponse` document carrying MessageId and MD5OfMessageBody. Smithy: the SQS service (com-amazonaws-sqs-amazonsqs, version 2012-11-05) is protocols=[awsJson1_0] with protocol_modifiers=[awsQueryCompatible] — the `Action=` form-encoded surface is that query-compatibility surface; SendMessage.MessageGroupId is an optional String in the model and `MissingParameter` is NOT one of SendMessage's modelled errors (those are InvalidAddress, InvalidMessageContents, InvalidSecurity, the KMS.* family, QueueDoesNotExist, RequestThrottled, UnsupportedOperation), so this status, code and sentence are recorded behavior only. In that message, `MissingParameter` and `The request must contain the parameter ` are fixed text and the trailing member name (`MessageGroupId`) is the parameter the request omitted; the element names Type/Code/Message and the `ErrorResponse` root are the requirement, while request ids, queue names, api ids and message ids are per-request values.

Emulator: the stage answers the right status — `assert status == 400` passes after the ungrouped send — and then the body fails to parse as an SQS error document: the check's `_sqs_error(body)` (which XML-parses the body and requires the root local name to be `ErrorResponse`) returns None, so the assertion reads `the stage's 400 carried None, expected ('Sender', 'MissingParameter', 'The request must contain the parameter MessageGroupId.')`. A None means the body either is not well-formed XML at all or has a root element other than `ErrorResponse`; the 400 therefore carries no Type, Code or Message. Hypothesis: the same code path is currently serving the JSON envelope `{"Error": {"Code": "MissingParameter", "Message": ..., "Type": "Sender"}, "RequestId": ...}` for every query-compat request, because the still-open issue 20261215T160744Z-apigateway-sqs-sqs-answers-an-api-gateway-aws.md asks for exactly that on this path and its four checks now pass while this XML-expecting one fails. That open issue does NOT cover this check (it names only the four JSON-expecting ones and it asks for the opposite body format), and the repeatedly resolved issues 20261127T143715Z-apigateway-sqs-api-gateway-stage-proxying-sqs-sendmessage-answers-400.md, 20261206T023544Z-apigateway-sqs-a-fifo-sendmessage-without-messagegroupid-relayed.md, 20261211T005810Z-apigateway-sqs-a-rest-stage-s-aws-integration--r2.md (ErrorResponse XML) alternating with 20261130T210253Z-apigateway-sqs-a-rest-stage-s-aws-integration.md and 20261208T131315Z-apigateway-sqs-a-rest-aws-sendmessage-integration-passes.md (JSON) show the format has been flipped globally back and forth instead of being negotiated per request. Both families are recorded AWS behavior, so one global format cannot satisfy them: the format has to be chosen from the request (the output format the query-compat front door is asked for), not hard-coded.

Why: an SQS service-proxy API exists so a client consumes SQS's refusal directly. With a 400 whose body is not the `ErrorResponse` document, a caller cannot tell MissingParameter from any other 400 — it has no Code to branch on, no Message to surface and no Type to classify Sender vs Receiver — and every stage mapping template or XML-parsing consumer built on SQS's query answer breaks. Worse, flipping the format globally to satisfy the JSON consumers silently breaks the XML consumers (and vice versa), so neither client population can rely on the proxy.

Fix: the SQS query-compatible front door's response serializer and its output-format negotiation (the component that renders a refusal raised by the SendMessage handler's MessageGroupId validation onto the `Action=`-form-encoded surface) — it must render the SQS `<ErrorResponse><Error><Type>/<Code>/<Message></Error><RequestId></ErrorResponse>` document for a query-protocol request that asks for the query format, while keeping the JSON envelope for one that asks for JSON, rather than serving a single hard-coded format for all of them. Not the apigateway integration layer: it already forwards SQS's status and selects the `400` integration response correctly.

Traces: apigateway__sqs.stage-fifo-send-without-group-id-rejected-as-400-nothing-enqueued.

## Evidence
Behavioral suite: '### apigateway__sqs' 13/14 (93%), 1 failed. This is the only failing check in the whole run not marked 'ALREADY FILED' or 'OWNED by' (178 of the 179 listed failures are already owned).

  [mismatch] apigateway__sqs.stage-fifo-send-without-group-id-rejected-as-400-nothing-enqueued
    File "check_apigateway__sqs_stage_fifo_send_without_group_id_rejected_as_400_nothing_enqueued.py", line 189, in run
      assert err == want, f"the stage's 400 carried {err!r}, expected {want!r}"
    AssertionError: the stage's 400 carried None, expected ('Sender', 'MissingParameter', 'The request must contain the parameter MessageGroupId.')

Expected (AWS): HTTP 400 with an XML document whose root local name is 'ErrorResponse' and whose Type/Code/Message elements are 'Sender' / 'MissingParameter' / 'The request must contain the parameter MessageGroupId.'.
Actual (emulator): HTTP 400 — correct, the preceding `assert status == 400, f"ungrouped send answered {status} {body[:300]!r}, expected 400"` passed — with a body from which the check's XML parse + 'ErrorResponse' root check yields None, i.e. no Type, Code or Message is carried.

The check's helper is explicit about what it accepts:
  def _sqs_error(text): root = ET.fromstring(text); if _strip(root.tag) != "ErrorResponse": return None; fields = {_strip(e.tag): (e.text or "") for e in root.iter()}; return fields.get("Type"), fields.get("Code"), fields.get("Message")

Requirement vs per-run values: the 'ErrorResponse' root, the Type/Code/Message elements, the code 'MissingParameter' and the sentence 'The request must contain the parameter MessageGroupId.' (fixed text 'The request must contain the parameter ' + the omitted member name) are the requirement. The queue name (sim2real-fifogrp-*.fifo), api id, role name, request id, MessageId and MD5 are per-run values and are not.

Conflicting open issue: 20261215T160744Z-apigateway-sqs-sqs-answers-an-api-gateway-aws.md requires the JSON envelope {"Error": {"Code","Message","Type"}, "RequestId"} on the same integration path and lists four different checks; it does not carry this check's replay key and asks for the opposite format, so it does not cover this failure. Resolved predecessors alternate between the two formats (XML: 20261127T143715Z-..., 20261206T023544Z-..., 20261211T005810Z-...; JSON: 20261130T210253Z-..., 20261208T131315Z-...), evidencing a global format flip rather than per-request negotiation.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite(); see '### apigateway__sqs' -> [mismatch] apigateway__sqs.stage-fifo-send-without-group-id-rejected-as-400-nothing-enqueued.
2. CreateQueue '<name>.fifo' with Attributes {FifoQueue: true, ContentBasedDeduplication: true}; read QueueArn via GetQueueAttributes.
3. iam.CreateRole trusted by apigateway.amazonaws.com for sts:AssumeRole, and PutRolePolicy allowing sqs:SendMessage on that queue arn.
4. apigateway.CreateRestApi (endpointConfiguration REGIONAL); CreateResource pathPart 'orders'; PutMethod POST with authorizationType=AWS_IAM and requestParameters {'method.request.header.x-order-group': false}.
5. PutIntegration type=AWS, integrationHttpMethod=POST, credentials=<role arn>, uri=arn:aws:apigateway:<region>:sqs:path/<account>/<queue>.fifo, passthroughBehavior=NEVER, requestParameters {'integration.request.header.Content-Type': "'application/x-www-form-urlencoded'"}, requestTemplates {'text/plain': "#set($g = $input.params('x-order-group'))Action=SendMessage&MessageBody=$util.urlEncode($input.body)#if($g != \"\")&MessageGroupId=$util.urlEncode($g)#end"}.
6. PutMethodResponse for '200' and '400'; PutIntegrationResponse for '200' (no selectionPattern) and for '400' with selectionPattern '400'; CreateDeployment stageName 'v1'.
7. SigV4-sign (service 'execute-api') a POST of text/plain to <stage url>/orders WITHOUT the x-order-group header, so the rendered body omits MessageGroupId.
8. Observe: status is 400 (correct), but XML-parsing the body and requiring root 'ErrorResponse' yields nothing. Expected a 400 whose body is <ErrorResponse> with Type 'Sender', Code 'MissingParameter' and Message 'The request must contain the parameter MessageGroupId.'.
9. Control: repeat the POST WITH x-order-group: g1 — it must answer 200 with a SendMessageResponse document, and the queue must then hold only that one grouped message.
