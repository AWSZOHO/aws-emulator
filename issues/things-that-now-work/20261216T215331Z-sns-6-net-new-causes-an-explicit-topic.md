Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns.topic-policy-deny-on-publish-binds-the-topic-owner-until-lifted-rejected sns.beginning-archive-time-marks-the-moment-archiving-was-enabled sns.archive-policy-on-a-standard-topic-rejected sns.publish-to-a-topic-and-a-phone-number-refused-and-never-delivered sns.subscription-delivery-policy-backoff-function-outside-the-four-models-rejected sns.tag-resource-on-a-subscription-arn-rejected-while-its-topic-takes-the-same-tag
Issue-Shape-Id: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Key: sns.topic-policy-deny-on-publish-binds-the-topic-owner-until-lifted-rejected|run#23|AssertionError|assert got is not None, "the owner's Publish was never refused after the Deny was set"
Issue-Key: sns.beginning-archive-time-marks-the-moment-archiving-was-enabled|run#15|AssertionError|assert _archive_view(sns, arn) == (None, None), (
Issue-Key: sns.archive-policy-on-a-standard-topic-rejected|run#11|AssertionError|assert got == ("InvalidParameter",
Issue-Key: sns.publish-to-a-topic-and-a-phone-number-refused-and-never-delivered|run#16|AssertionError|assert message == expected, f"refusal message was {message!r}, expected {expected!r}"
Issue-Key: sns.subscription-delivery-policy-backoff-function-outside-the-four-models-rejected|run#10|AssertionError|assert got == ("InvalidParameter", _REFUSAL.format("quadratic")), (
Issue-Key: sns.tag-resource-on-a-subscription-arn-rejected-while-its-topic-takes-the-same-tag|run#14|AssertionError|assert got == ("InvalidParameter", _NOT_TAGGABLE), (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# sns: 6 net-new causes — an explicit topic-policy Deny never binds the owner's Publish, ArchivePolicy clearing leaves '{}' with no BeginningArchiveTime, and four refusal messages are worded by the emulator

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Publish

## Description
Six independent causes on the SNS topic surface: one authorization bypass, one attribute-state defect, and four refusals whose code is right but whose message is not AWS's.

Cause 1 of 6 — an explicit Deny on SNS:Publish in the topic policy does not bind the topic owner.
AWS: a resource-based policy statement with Effect Deny on SNS:Publish for the topic owner refuses the owner's own Publish with AuthorizationError (Smithy: AuthorizationErrorException -> awsQueryError AuthorizationError, HTTP 403) and the message 'User: <caller ARN> is not authorized to perform: SNS:Publish on resource: <topic ARN> with an explicit deny in a resource-based policy' — the three quoted fragments are fixed text, the caller and topic ARNs come from the request and state. The refused message is never delivered; lifting the Deny makes the same Publish succeed again.
Emulator: every Publish by the owner is accepted (the check retries for ten attempts and is never refused), and the message is delivered.
Why: a client testing an explicit-deny guardrail sees publishes succeed that AWS blocks — the negative path of its access-control design is unverifiable and silently inverted.
Fix: resource-policy evaluation in the SNS Publish handler (explicit Deny must beat owner-implicit allow).
Traces: sns.topic-policy-deny-on-publish-binds-the-topic-owner-until-lifted-rejected.

Cause 2 of 6 — clearing an ArchivePolicy with {} leaves the attribute set and BeginningArchiveTime is never reported.
AWS: a FIFO topic reports ArchivePolicy and BeginningArchiveTime only while archiving. Enabling the policy makes GetTopicAttributes report BeginningArchiveTime as the instant the policy was enabled (an ISO-8601 UTC stamp, unchanged by a retention change); SetTopicAttributes(AttributeName=ArchivePolicy, AttributeValue='{}') turns archiving off, after which GetTopicAttributes reports NEITHER ArchivePolicy NOR BeginningArchiveTime, and re-enabling starts a new, later BeginningArchiveTime.
Emulator: after the clearing call GetTopicAttributes still reports ArchivePolicy '{}' and reports no BeginningArchiveTime at any point in the lifecycle.
Why: a client cannot tell archiving from not-archiving, cannot read when archiving started (so replay windows cannot be computed), and a topic that AWS would let it delete stays 'archiving' in the emulator.
Fix: ArchivePolicy handling and the derived BeginningArchiveTime in the SNS topic state and GetTopicAttributes serializer.
Traces: sns.beginning-archive-time-marks-the-moment-archiving-was-enabled.

Cause 3 of 6 — ArchivePolicy on a standard topic is refused with the wrong message.
AWS: CreateTopic for a standard (non-FIFO) topic with Attributes={'ArchivePolicy': ...} is refused InvalidParameter with the message 'Invalid parameter: Attributes Reason: Unknown attribute ArchivePolicy' (fixed text; the attribute name is taken from the request), and no topic is created.
Emulator: refuses with InvalidParameter but the message 'Invalid parameter: AttributeName' — it names neither the Attributes member nor the offending attribute.
Why: a client matching on the documented reason cannot distinguish an unknown attribute from any other attribute fault, and error-mapping code keyed on the message breaks.
Fix: the attribute-validation error construction in the CreateTopic handler.
Traces: sns.archive-policy-on-a-standard-topic-rejected.

Cause 4 of 6 — Publish with both TopicArn and PhoneNumber names TargetArn in the refusal.
AWS: Publish carrying both TopicArn and PhoneNumber is refused InvalidParameter with 'Invalid parameter: TopicArn Reason: Both TopicArn and PhoneNumber specified. Use only one or the other.' — the conflicting member named in the Reason is the one the request actually carried (PhoneNumber here, TargetArn when TargetArn was sent). Smithy: Publish models TopicArn, TargetArn and PhoneNumber as three alternative destinations.
Emulator: answers 'Invalid parameter: TopicArn Reason: Both TopicArn and TargetArn specified. Use only one or the other.' — it reports TargetArn for a request that carried PhoneNumber.
Why: the message points the caller at a parameter it never sent, so the actual conflict is unfindable from the error.
Fix: destination-conflict detection in the Publish handler (report the member present in the request).
Traces: sns.publish-to-a-topic-and-a-phone-number-refused-and-never-delivered.

Cause 5 of 6 — the DeliveryPolicy backoffFunction refusal is worded by the emulator.
AWS: a subscription DeliveryPolicy whose healthyRetryPolicy.backoffFunction is outside {arithmetic, exponential, geometric, linear} is refused InvalidParameter with 'Invalid parameter: DeliveryPolicy: Invalid JSON member value [healthyRetryPolicy.backoffFunction]: the value [<the submitted function>] is not a valid backoff function' — the member path and the bracket template are fixed text, the value comes from the request.
Emulator: answers 'Invalid parameter: Attributes Reason: DeliveryPolicy - healthyRetryPolicy.backoffFunction must be one of arithmetic, exponential, geometric, linear'.
Why: the code is right but the message is a different sentence in a different shape, so a client that surfaces or matches the service text diverges.
Fix: DeliveryPolicy validation message construction in the SNS subscription-attribute validator.
Traces: sns.subscription-delivery-policy-backoff-function-outside-the-four-models-rejected.

Cause 6 of 6 — TagResource on a subscription ARN is refused with the wrong message.
AWS: TagResource whose ResourceArn names a subscription is refused InvalidParameter with 'Invalid parameter: The given ARN is not supported by tagging operations' (fixed text in full), while the same tag applied to the owning topic ARN succeeds. Smithy: TagResource.ResourceArn is an AmazonResourceName, and the operation models InvalidParameterException (InvalidParameter, 400).
Emulator: answers 'Invalid parameter: ResourceArn Reason: An SNS tag is held by a topic, so the ARN must name an Amazon SNS topic'.
Why: the invented sentence breaks clients that match on the service's text. (Note: the open issue 20261127T143715Z-cloudformation-sns-sqs-3-causes-in-cloudformation-s-sns-subscription-surface.md reports the same wording as seen through CloudFormation's ListTagsForResource path; this is the direct SNS TagResource call and is not covered by it.)
Fix: the ResourceArn validation message in the SNS TagResource handler.
Traces: sns.tag-resource-on-a-subscription-arn-rejected-while-its-topic-takes-the-same-tag.

## Evidence
Cause 1: 'the owner's Publish was never refused after the Deny was set' — expected AuthorizationError ending ' with an explicit deny in a resource-based policy', got ten accepted publishes.
Cause 2: expected (ArchivePolicy, BeginningArchiveTime) == (None, None) after AttributeValue='{}'; got ('{}', None), and no BeginningArchiveTime was ever reported while archiving.
Cause 3: expected ('InvalidParameter', 'Invalid parameter: Attributes Reason: Unknown attribute ArchivePolicy'); got ('InvalidParameter', 'Invalid parameter: AttributeName').
Cause 4: expected 'Invalid parameter: TopicArn Reason: Both TopicArn and PhoneNumber specified. Use only one or the other.'; got '...Both TopicArn and TargetArn specified...'.
Cause 5: expected 'Invalid parameter: DeliveryPolicy: Invalid JSON member value [healthyRetryPolicy.backoffFunction]: the value [quadratic] is not a valid backoff function'; got 'Invalid parameter: Attributes Reason: DeliveryPolicy - healthyRetryPolicy.backoffFunction must be one of arithmetic, exponential, geometric, linear'.
Cause 6: expected 'Invalid parameter: The given ARN is not supported by tagging operations'; got 'Invalid parameter: ResourceArn Reason: An SNS tag is held by a topic, so the ARN must name an Amazon SNS topic'.

## Steps to Reproduce
1. CreateTopic, set a topic Policy with Effect Deny on SNS:Publish for the topic owner, then Publish as the owner — the publish is accepted instead of refused AuthorizationError.
2. CreateTopic(.fifo, FifoTopic=true); SetTopicAttributes ArchivePolicy={'MessageRetentionPeriod':'1'}; GetTopicAttributes (no BeginningArchiveTime); SetTopicAttributes ArchivePolicy='{}'; GetTopicAttributes still reports ArchivePolicy '{}'.
3. CreateTopic(standard) with Attributes={'ArchivePolicy': '{"MessageRetentionPeriod":"1"}'} — wrong refusal message.
4. Publish(TopicArn=..., PhoneNumber='+15555550142', Message=...) — refusal names TargetArn.
5. Subscribe/SetSubscriptionAttributes with DeliveryPolicy healthyRetryPolicy.backoffFunction='quadratic' — wrong message.
6. TagResource(ResourceArn=<subscription ARN>, Tags=[...]) — wrong message.
