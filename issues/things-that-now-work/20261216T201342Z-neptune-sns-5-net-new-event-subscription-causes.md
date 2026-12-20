Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptune__sns.event-categories-ignore-filters-and-bound-what-a-subscription-accepts neptune__sns.event-subscription-malformed-source-ids-rejected-as-not-found neptune__sns.event-subscription-status-stays-active-through-source-changes-and-deleted-topic-retarget neptune__sns.modify-event-subscription-unknown-name-rejected neptune__sns.remove-source-identifier-unknown-or-blank-subscription-rejected
Issue-Key: neptune__sns|DescribeEventCategories|InvalidParameterValue
Issue-Key: neptune__sns.event-subscription-malformed-source-ids-rejected-as-not-found|run#15|AssertionError|assert (code == "SourceNotFound" and message.startswith("Could not find source :")
Issue-Key: neptune__sns.event-subscription-status-stays-active-through-source-changes-and-deleted-topic-retarget|run#17|AssertionError|assert "SourceIdsList" not in _settled(nep, name), "the removed source is still listed"
Issue-Key: neptune__sns.modify-event-subscription-unknown-name-rejected|run#23|AssertionError|assert both == ("SubscriptionNotFound", f"Event Subscription {ghost} not found."), (
Issue-Key: neptune__sns.remove-source-identifier-unknown-or-blank-subscription-rejected|run#27|AssertionError|assert blank == (
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 6d4c35c43d6f71f4dc2645834fc26d3fd9836e27

# neptune__sns: 5 net-new event-subscription causes — DescribeEventCategories rejects Filters, malformed SourceIds answer InvalidParameterValue instead of SourceNotFound, RemoveSourceIdentifierFromSubscription neither removes the source nor words its blank-name refusal, and ModifyEventSubscription checks the topic before the subscription exists

> _Note: this issue was identified against the code base at commit `6d4c35c43d6f71f4dc2645834fc26d3fd9836e27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RemoveSourceIdentifierFromSubscription

## Description
Five independent divergences in the Neptune event-subscription API surface. THIS ISSUE HAS 5 CAUSES.

Cause 1 of 5: DescribeEventCategories refuses a request that carries Filters.
AWS: Smithy DescribeEventCategories (com.amazonaws.neptune#AmazonRDSv19) takes SourceType and Filters (FilterList) and returns EventCategoriesMapList; it declares NO errors. Recorded behavior: Filters is accepted and IGNORED — a listing with Filters=[{Name:'source-type',Values:['db-instance']}] is byte-for-byte the listing with no Filters, and a SourceType-scoped listing with Filters=[{Name:'event-category',Values:['no-such-category']}] equals the unfiltered scoped listing. HTTP 200 in every case.
Emulator: HTTP 400, Error.Code 'InvalidParameterValue', Message "Filters is not currently supported by DescribeEventCategories; got 1 filter(s)" — emulator-authored text for a refusal AWS does not make at all.
Why: a client that passes Filters (the SDKs and the console both do, and the member is modelled) is refused outright where AWS answers the full category map, so category discovery fails and nothing downstream of it can run.
Fix: the DescribeEventCategories handler in the Neptune crate — accept and ignore Filters; only SourceType narrows the answer.
Traces: neptune__sns.event-categories-ignore-filters-and-bound-what-a-subscription-accepts.

Cause 2 of 5: CreateEventSubscription refuses a syntactically malformed SourceIds entry as a parameter error instead of a missing source.
AWS: Smithy CreateEventSubscription models SourceIds (SourceIdsList) and declares SourceNotFoundFault (awsQueryError code 'SourceNotFound', HTTP 404) among its errors. Recorded behavior: a source id that begins with a digit, ends with a hyphen, or contains two consecutive hyphens is not treated as a naming-rule violation — it is simply a source that does not exist, so AWS answers HTTP 404 / 'SourceNotFound' with Message "Could not find source : <source id>" (fixed text "Could not find source : ", variable part the exact SourceIds entry from the request, reproduced verbatim including its trailing characters), and no subscription is created (DescribeEventSubscriptions on that name then answers SubscriptionNotFound "Event Subscription <name> not found.").
Emulator: HTTP 400, Error.Code 'InvalidParameterValue', Message "The parameter SourceIds is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens." — a syntax gate AWS does not apply to this member, with the wrong code, status and message, and the offending value absent from the text.
Why: a client cannot distinguish 'that source does not exist' from 'that request is malformed'; retry/not-found handling keyed on SourceNotFound (404) never fires, and the message does not name the id that was refused.
Fix: the CreateEventSubscription handler's SourceIds handling in the Neptune crate — drop the identifier-syntax gate for SourceIds and resolve each entry against the stored sources, refusing an unresolvable one with the 404 SourceNotFound above.
Traces: neptune__sns.event-subscription-malformed-source-ids-rejected-as-not-found.

Cause 3 of 5: RemoveSourceIdentifierFromSubscription reports success but the source stays on the subscription.
AWS: Smithy RemoveSourceIdentifierFromSubscription takes SubscriptionName and SourceIdentifier (both required) and returns the updated EventSubscription; errors SourceNotFoundFault (404) and SubscriptionNotFoundFault (404). Recorded behavior: removing the only source empties the list, and because SourceIdsList is then empty it is OMITTED entirely — neither the operation's own EventSubscription nor a following DescribeEventSubscriptions carries a SourceIdsList member for that subscription.
Emulator: the remove answers 200, but the subscription read back afterwards still lists the removed source in SourceIdsList — the mutation is not applied to stored state (or an emptied list is still serialized).
Why: a client that detaches a source believes it was detached; the subscription keeps matching events from a source the operator removed, and any read-back-to-confirm loop never converges.
Fix: the RemoveSourceIdentifierFromSubscription handler and the Neptune crate's event-subscription state — drop the identifier from the stored source set, and omit SourceIdsList from the projection when the set is empty.
Traces: neptune__sns.event-subscription-status-stays-active-through-source-changes-and-deleted-topic-retarget.

Cause 4 of 5: ModifyEventSubscription validates the SNS topic before checking that the subscription exists.
AWS: Smithy ModifyEventSubscription declares both SubscriptionNotFoundFault ('SubscriptionNotFound', HTTP 404) and SNSTopicArnNotFoundFault ('SNSTopicArnNotFound', HTTP 404). Recorded behavior: the subscription lookup comes FIRST — a modify naming a subscription that was never created is refused with 404 'SubscriptionNotFound' and Message "Event Subscription <name> not found." (fixed text "Event Subscription " ... " not found.", variable part the SubscriptionName from the request) regardless of whether the SnsTopicArn in the same request still exists. The topic check (404 'SNSTopicArnNotFound', "Failed to create Subscription because of Topic <arn> Not Found.") applies only once the named subscription has been found.
Emulator: a modify naming an unknown subscription AND a deleted topic answers 404 'SNSTopicArnNotFound' with "Failed to create Subscription because of Topic <arn> Not Found.", i.e. the topic gate is evaluated first and the subscription's non-existence is never reported.
Why: a client gets a diagnosis about the wrong resource — it is told to recreate an SNS topic when the subscription it named does not exist — and error handling that branches on SubscriptionNotFound to create-instead-of-modify never triggers.
Fix: the ModifyEventSubscription handler in the Neptune crate — resolve the SubscriptionName and raise SubscriptionNotFound before any SnsTopicArn validation.
Traces: neptune__sns.modify-event-subscription-unknown-name-rejected.

Cause 5 of 5: a blank SubscriptionName on RemoveSourceIdentifierFromSubscription is refused with the wrong message.
AWS: SubscriptionName is modelled required on RemoveSourceIdentifierFromSubscription; a present-but-empty value is refused as a service-common query error — recorded behavior: HTTP 400, Error.Code 'InvalidParameterValue', Message "The parameter Subscription Identifier must be provided and must not be blank." (that whole sentence is fixed text; it carries no value from the request). The refusal is inert: the real subscription's SourceIdsList is unchanged afterwards.
Emulator: HTTP 400 / 'InvalidParameterValue' but with the emulator-authored Message "SubscriptionName must be less than 255 characters; got 0" — a length-ceiling message used for a blank-value refusal, naming the wire member instead of AWS's 'Subscription Identifier' wording and appending a count AWS never emits.
Why: a client (or a human) reading the error is told the name is too long when it is empty, and any assertion or log parser keyed to AWS's blank-parameter sentence does not match.
Fix: the RemoveSourceIdentifierFromSubscription handler's request validation in the Neptune crate — refuse a blank SubscriptionName with AWS's blank-parameter sentence, separately from the length ceiling.
Traces: neptune__sns.remove-source-identifier-unknown-or-blank-subscription-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1.

Cause 1 — neptune__sns.event-categories-ignore-filters-and-bound-what-a-subscription-accepts (error):
  Call: DescribeEventCategories(Filters=[{'Name':'source-type','Values':['db-instance']}])
  Expected: HTTP 200, the same EventCategoriesMapList as the unfiltered call.
  Actual: ClientError (InvalidParameterValue) ... DescribeEventCategories operation: Filters is not currently supported by DescribeEventCategories; got 1 filter(s)

Cause 2 — neptune__sns.event-subscription-malformed-source-ids-rejected-as-not-found (mismatch):
  Call: CreateEventSubscription(SourceType='db-parameter-group', SourceIds=['7<group>-src'])
  Expected: 404 SourceNotFound, Message starting "Could not find source :" and containing the id verbatim.
  Actual: AssertionError: a leading-digit source id gave ('InvalidParameterValue', 'The parameter SourceIds is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.')

Cause 3 — neptune__sns.event-subscription-status-stays-active-through-source-changes-and-deleted-topic-retarget (mismatch):
  Sequence: CreateEventSubscription -> AddSourceIdentifierToSubscription(group) [SourceIdsList == [group], OK] -> RemoveSourceIdentifierFromSubscription(group) -> DescribeEventSubscriptions(SubscriptionName=...)
  Expected: no SourceIdsList member on the subscription.
  Actual: AssertionError: the removed source is still listed

Cause 4 — neptune__sns.modify-event-subscription-unknown-name-rejected (mismatch):
  Call: ModifyEventSubscription(SubscriptionName=<never created>, SnsTopicArn=<deleted topic>)
  Expected: ('SubscriptionNotFound', 'Event Subscription <name> not found.')
  Actual: AssertionError: an unknown name retargeted to a deleted topic answered ('SNSTopicArnNotFound', 'Failed to create Subscription because of Topic <topic arn> Not Found.')

Cause 5 — neptune__sns.remove-source-identifier-unknown-or-blank-subscription-rejected (mismatch):
  Call: RemoveSourceIdentifierFromSubscription(SubscriptionName='', SourceIdentifier=<group>)
  Expected: ('InvalidParameterValue', 'The parameter Subscription Identifier must be provided and must not be blank.')
  Actual: AssertionError: removing with a blank subscription name answered ('InvalidParameterValue', 'SubscriptionName must be less than 255 characters; got 0')

## Steps to Reproduce
Point botocore 'neptune' and 'sns' clients at the emulator.
1. (Cause 1) DescribeEventCategories(Filters=[{'Name':'source-type','Values':['db-instance']}]) — must answer 200 with the same map as DescribeEventCategories() with no Filters; same for SourceType='db-parameter-group' plus an 'event-category' filter.
2. (Cause 2) CreateTopic; CreateDBParameterGroup(family='neptune1.4'); CreateEventSubscription(SourceType='db-parameter-group', SourceIds=['7'+<group>+'-src']) — must answer 404 SourceNotFound "Could not find source : 7<group>-src"; DescribeEventSubscriptions on that name must then answer SubscriptionNotFound "Event Subscription <name> not found.". Repeat with a trailing '-' and with '--src'.
3. (Cause 3) CreateEventSubscription(SourceType='db-parameter-group') with no SourceIds; AddSourceIdentifierToSubscription(<group>) — SourceIdsList == [<group>]; RemoveSourceIdentifierFromSubscription(<group>) — the response and a following DescribeEventSubscriptions must carry NO SourceIdsList member.
4. (Cause 4) ModifyEventSubscription(SubscriptionName='never-created', SnsTopicArn=<an ARN of a deleted topic>) — must answer 404 SubscriptionNotFound "Event Subscription never-created not found.".
5. (Cause 5) RemoveSourceIdentifierFromSubscription(SubscriptionName='', SourceIdentifier=<group>) — must answer 400 InvalidParameterValue "The parameter Subscription Identifier must be provided and must not be blank.", and must leave the real subscription's sources unchanged.
Or replay the behavioral checks listed in trace_ids.
