Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dms.event-subscription-modify-rejects-category-outside-source-type
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms.event-subscription-modify-rejects-category-outside-source-type|run#14|AssertionError|code == _NOPE
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 71b4ac3e072f1dd6f3d6b51352a8f620705d4b17

# dms ModifyEventSubscription refuses an out-of-source-type event category with InvalidParameterValueException instead of the modeled ResourceNotFoundFault

> _Note: this issue was identified against the code base at commit `71b4ac3e072f1dd6f3d6b51352a8f620705d4b17`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyEventSubscription

## Description
One cause.

Cause 1 of 1: ModifyEventSubscription, asked to leave a subscription with an event category that its source type does not publish, refuses with an unmodeled error class and emulator-framed wording.

  AWS:      Smithy (services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json): ModifyEventSubscription declares errors AccessDeniedFault, KMSAccessDeniedFault, KMSDisabledFault, KMSInvalidStateFault, KMSNotFoundFault, KMSThrottlingFault, ResourceNotFoundFault, ResourceQuotaExceededFault, SNSInvalidTopicFault, SNSNoAuthorizationFault — all HTTP 400 — and does NOT declare InvalidParameterValueException. The input member EventCategories is documented as "A list of event categories for a source type that you want to subscribe to. Use the DescribeEventCategories action to see a list of event categories.", so a category that the resulting source type does not publish names a category that does not exist for that source type. AWS refuses it as the modeled ResourceNotFoundFault, HTTP 400, with the message template "Category : <category> not found for source type <sourceType>" — the fixed text is "Category : " and " not found for source type "; <category> is the offending entry of the request's EventCategories and <sourceType> is the source type the call leaves the subscription with (from the request's SourceType, else the subscription's stored one). This is the same refusal AWS gives on the create path, where it is already recorded (see open issue 20261212T031105Z-dms-event-subscriptions-omit-eventsubscriptionarn-and-diverge-on.md, Cause 2, for CreateEventSubscription); that issue covers CreateEventSubscription only and does not carry this operation, so the modify path is unowned.
  Emulator: the refusal is routed through the parameter-value channel instead of the modeled fault: the check observes error code 'InvalidParameterValueException' with message 'Invalid event category: <category> for source type: <sourceType>' (wording from crate::state::invalid_event_category_message). The status is 400, but the code and sentence are both wrong, and the code is not a member of the operation's modeled error set.
  Why:      a client that catches the modeled ResourceNotFoundFault around ModifyEventSubscription never fires — botocore/SDK exception classes are generated from the model, so InvalidParameterValueException arrives as an unmodeled/unknown error type and escapes the handler; retry and create-or-fix logic that switches on the error code, and any assertion or log match on AWS's sentence, both fail. The subscription's own state is left correct (categories unchanged), so the only divergence a caller sees is a refusal it cannot classify.
  Fix:      the ModifyEventSubscription handler's category validation — the category-outside-source-type branch must raise the operation's modeled ResourceNotFoundFault and emit AWS's sentence, rather than the generic invalid-parameter-value channel. The message helper it shares with CreateEventSubscription needs AWS's template, so fixing the two operations together is natural.
  Traces:   behavioral check dms.event-subscription-modify-rejects-category-outside-source-type. Handler and line: services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/ops/modify_event_subscription.rs lines 241-249 (crate::scaffolded::Scaffolded::invalid_parameter_value with crate::state::invalid_event_category_message).

## Evidence
Check dms.event-subscription-modify-rejects-category-outside-source-type creates an event subscription with SourceType 'replication-task' and EventCategories ['creation'], waits for it to leave 'creating', then calls ModifyEventSubscription(SubscriptionName=<name>, SourceType='replication-task', EventCategories=['low storage']).

Expected (AWS): HTTP 400, error code 'ResourceNotFoundFault', message matching "Category : <category> not found for source type <sourceType>" — i.e. starts with 'Category : ', ends with ' not found for source type replication-task', and contains the offending category. For this request's values that reads 'Category : low storage not found for source type replication-task' (the category and source type come from the request; the surrounding text is fixed).

Actual (emulator): HTTP 400, error code 'InvalidParameterValueException', message 'Invalid event category: low storage for source type: replication-task'.

Assertion from the replay: check_dms_event_subscription_modify_rejects_category_outside_source_type.py line 127, `code == _NOPE` (ResourceNotFoundFault) — "modifying a replication-task subscription to 'low storage' was refused with 'InvalidParameterValueException' 'Invalid event category: low storage for source type: replication-task'".

## Steps to Reproduce
1. Boot the emulator and replay behavioral check dms.event-subscription-modify-rejects-category-outside-source-type.
2. Equivalently, by hand: create an SNS topic; call dms CreateEventSubscription(SubscriptionName=<n>, SnsTopicArn=<topic>, SourceType='replication-task', EventCategories=['creation'], Enabled=true) and wait until DescribeEventSubscriptions reports it out of 'creating'.
3. Call dms ModifyEventSubscription(SubscriptionName=<n>, SourceType='replication-task', EventCategories=['low storage']) — 'low storage' is a replication-instance category, not a replication-task one.
4. Observe the refusal: the emulator answers 400 with code 'InvalidParameterValueException' and message 'Invalid event category: low storage for source type: replication-task'; AWS answers 400 with the modeled code 'ResourceNotFoundFault' and message 'Category : low storage not found for source type replication-task'.
5. Confirm the rest of the check then passes: DescribeEventSubscriptions still reports SourceType 'replication-task' with EventCategoriesList ['creation'], and a modify to ['configuration change'] succeeds.
