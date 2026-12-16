Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sns__sqs.generated-template-for-queue-and-topic-omits-read-only-properties cloudformation__sns__sqs.generated-template-keyed-by-a-non-identifier-property-rejected
Issue-Key: cloudformation__sns__sqs.generated-template-for-queue-and-topic-omits-read-only-properties|run#17|AssertionError|assert _TEMPLATE_ID.match(created["GeneratedTemplateId"]), (
Issue-Key: cloudformation__sns__sqs.generated-template-keyed-by-a-non-identifier-property-rejected|_refusal#14|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudformation__sns__sqs: 2 net-new causes — GeneratedTemplateId lower-cases the generatedTemplate ARN resource type, and CreateGeneratedTemplate accepts a non-identifier property as a resource key

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGeneratedTemplate

## Description
Two independent causes in the generated-template surface.

Cause 1 of 2 — the GeneratedTemplateId ARN resource segment is lower-cased.
AWS: CreateGeneratedTemplate returns GeneratedTemplateId as an ARN of the form arn:aws<partition>:cloudformation:<region>:<account>:generatedTemplate/<uuid> — the resource type segment is 'generatedTemplate' with a capital T; region, account and uuid come from the request and the service.
Emulator: returns 'arn:aws:cloudformation:<region>:<account>:generatedtemplate/<uuid>' — all lower case.
Why: any client that parses, matches or re-serialises the ARN (IAM resource matching, ARN splitters that compare the resource type, CloudFormation console deep links) fails to recognise the resource, and the id cannot be round-tripped into a policy written against the real ARN.
Fix: the ARN construction for generated templates in the CloudFormation CreateGeneratedTemplate handler/serializer.
Traces: cloudformation__sns__sqs.generated-template-for-queue-and-topic-omits-read-only-properties.

Cause 2 of 2 — a resource keyed by a non-identifier property is accepted.
AWS: each ResourceIdentifier must be keyed by the resource type's primary identifier. For AWS::SQS::Queue that is QueueUrl; keying it by QueueName is refused with ValidationError and a message starting 'Primary identifier provided for resource {QueueName=' and ending '} is not valid' (that template is fixed text and echoes the submitted key and value), and no generated template is created — DescribeGeneratedTemplate for that name then answers not-found.
Emulator: the call returns HTTP 200 with a GeneratedTemplateId, so an invalid template is created.
Why: a client validating its resource-identifier mapping sees the bad key accepted and only discovers it against AWS; the emulator also leaves a template whose resource cannot be resolved.
Fix: primary-identifier validation of ResourceIdentifier entries in the CreateGeneratedTemplate handler.
Traces: cloudformation__sns__sqs.generated-template-keyed-by-a-non-identifier-property-rejected.

## Evidence
Cause 1: "GeneratedTemplateId has the wrong shape: 'arn:aws:cloudformation:us-west-2:000000000000:generatedtemplate/a959e04f-955b-7e31-48ec-8fbafbf2026f'" against the required ^arn:aws[a-z-]*:cloudformation:[a-z0-9-]+:\d{12}:generatedTemplate/[0-9a-f-]{36}$.
Cause 2: "the call was expected to be refused but succeeded: {'GeneratedTemplateId': 'arn:aws:cloudformation:us-west-2:000000000000:generatedtemplate/3ef1d9f4-...', ... 'HTTPStatusCode': 200}"; expected ValidationError 'Primary identifier provided for resource {QueueName=<name>} is not valid'.

## Steps to Reproduce
1. CreateGeneratedTemplate(GeneratedTemplateName=n, Resources=[{'ResourceType':'AWS::SQS::Queue','ResourceIdentifier':{'QueueUrl':url}},{'ResourceType':'AWS::SNS::Topic','ResourceIdentifier':{'TopicArn':arn}}]) and inspect GeneratedTemplateId — the ARN says 'generatedtemplate/'.
2. CreateGeneratedTemplate with the queue keyed by {'QueueName': name} instead of QueueUrl — accepted with 200 instead of refused ValidationError.
