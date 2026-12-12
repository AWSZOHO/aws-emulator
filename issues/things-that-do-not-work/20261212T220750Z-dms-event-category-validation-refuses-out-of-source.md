Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dms.event-subscription-create-rejects-category-outside-source-type dms.modify-event-subscription-rejects-a-category-of-the-other-source-type
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms.event-subscription-create-rejects-category-outside-source-type|run#15|AssertionError|code == _NOT_THERE
Issue-Key: dms.modify-event-subscription-rejects-a-category-of-the-other-source-type|run#19|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: c62466f31b8038bf34eb3554f35ab000a8992989

# dms event-category validation refuses out-of-source-type categories with an unmodeled InvalidParameterValueException instead of ResourceNotFoundFault, on both CreateEventSubscription and ModifyEventSubscription

> _Note: this issue was identified against the code base at commit `c62466f31b8038bf34eb3554f35ab000a8992989`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSubscription

## Description
Two causes. Both are the same wrong refusal channel for an event category that the subscription's source type does not publish, but they live on two different operations/handlers, so each must be closed on its own.

NOTE on overlap with existing open issues: open issue 20261212T031105Z-dms-event-subscriptions-omit-eventsubscriptionarn-and-diverge-on.md describes this refusal for CreateEventSubscription (its Cause 2) from WIRE fixture keys, and open issue 20261212T111554Z-dms-modifyeventsubscription-refuses-an-out-of-source-type.md describes it for ModifyEventSubscription from a different behavioral check. Neither carries the replay keys of the two checks below — the replay report lists both as unowned — so they are filed here with their behavioral check ids attached. Fixing the shared message/error helper will likely close all of them together.

Cause 1 of 2: CreateEventSubscription, given an EventCategories entry that the requested SourceType does not publish, refuses with an error class that is not in the operation's modeled error set, and with emulator-framed wording.
  AWS:      Smithy (services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json): CreateEventSubscription declares errors KMSAccessDeniedFault, KMSDisabledFault, KMSInvalidStateFault, KMSNotFoundFault, KMSThrottlingFault, ResourceAlreadyExistsFault, ResourceNotFoundFault, ResourceQuotaExceededFault, SNSInvalidTopicFault, SNSNoAuthorizationFault — all HTTP 400 — and does NOT declare InvalidParameterValueException. Input member EventCategories (EventCategoriesList) is documented as the list of event categories *for a source type* that you want to subscribe to, discoverable via DescribeEventCategories; a category absent from that source type's group therefore names a category that does not exist for that source type. AWS refuses with the modeled ResourceNotFoundFault, HTTP 400, message template "Category : <category> not found for source type <sourceType>". Fixed text: "Category : " and " not found for source type ". Variable parts: <category> is the offending entry of the request's EventCategories, <sourceType> is the request's SourceType. Nothing is created: DescribeEventSubscriptions for that SubscriptionName then answers ResourceNotFoundFault / "No Event Subscriptions found matching provided filters".
  Emulator: HTTP 400 with error code 'InvalidParameterValueException' and message of the form "Invalid event category: <category> for source type: <sourceType>" (the generic parameter-value channel plus crate::state::invalid_event_category_message). The status is right; the code is not a member of the operation's modeled error set, and the sentence is the emulator's own wording.
  Why:      an SDK generates its exception classes from the model, so a client that catches the modeled ResourceNotFoundFault around CreateEventSubscription never fires — InvalidParameterValueException arrives as an unknown/unmodeled error type and escapes the handler, aborting create-or-fix and retry logic that switches on the error code. Any assertion or log match on AWS's sentence also fails.
  Fix:      the CreateEventSubscription handler's event-category validation (and the shared message helper in the service state): the category-outside-source-type branch must raise the operation's modeled ResourceNotFoundFault and emit AWS's sentence rather than routing through the generic invalid-parameter-value channel.
  Traces:   behavioral check dms.event-subscription-create-rejects-category-outside-source-type.

Cause 2 of 2: ModifyEventSubscription has the same defect on its own handler — leaving a subscription with a category its resulting source type does not publish is refused through the same unmodeled channel.
  AWS:      Smithy: ModifyEventSubscription declares AccessDeniedFault, KMSAccessDeniedFault, KMSDisabledFault, KMSInvalidStateFault, KMSNotFoundFault, KMSThrottlingFault, ResourceNotFoundFault, ResourceQuotaExceededFault, SNSInvalidTopicFault, SNSNoAuthorizationFault — all HTTP 400 — and does NOT declare InvalidParameterValueException. AWS refuses with ResourceNotFoundFault, HTTP 400, same template "Category : <category> not found for source type <sourceType>", where <sourceType> is the source type the call leaves the subscription with (the request's SourceType when supplied, otherwise the stored one). The subscription's stored categories are left unchanged by the refusal.
  Emulator: HTTP 400 with error code 'InvalidParameterValueException' and message "Invalid event category: <category> for source type: <sourceType>" — same wrong code and wrong sentence as Cause 1.
  Why:      identical client impact: the modeled ResourceNotFoundFault catch never fires on the modify path, so a caller that adjusts a subscription's categories cannot classify the refusal and treats a routine validation rejection as an unknown service error.
  Fix:      the ModifyEventSubscription handler's event-category validation, alongside the message helper it shares with CreateEventSubscription.
  Traces:   behavioral check dms.modify-event-subscription-rejects-a-category-of-the-other-source-type.

## Evidence
Cause 1 — check dms.event-subscription-create-rejects-category-outside-source-type: creates an SNS topic, reads DescribeEventCategories and confirms 'state change' is listed for replication-task and NOT for replication-instance, then calls CreateEventSubscription(SubscriptionName=<name>, SnsTopicArn=<topic>, SourceType='replication-instance', EventCategories=['state change'], Enabled=true).
  Expected (AWS): HTTP 400, error code 'ResourceNotFoundFault', message matching "Category : <category> not found for source type <sourceType>" — i.e. beginning 'Category : ', ending ' not found for source type replication-instance', and containing the offending category. For this request's values that reads 'Category : state change not found for source type replication-instance' (category and source type come from the request; the surrounding text is fixed).
  Actual (emulator): HTTP 400, error code 'InvalidParameterValueException', message 'Invalid event category: state change for source type: replication-instance'.
  Replay assertion: check_dms_event_subscription_create_rejects_category_outside_source_type.py line 124, `code == _NOT_THERE` — AssertionError: "a replication-instance subscription to 'state change' was refused with 'InvalidParameterValueException' 'Invalid event category: state change for source type: replication-instance'".

Cause 2 — check dms.modify-event-subscription-rejects-a-category-of-the-other-source-type: creates a replication-task subscription with the first task category, waits for Status 'active', then calls ModifyEventSubscription(SubscriptionName=<name>, SourceType='replication-task', EventCategories=[<a category listed for replication-instance but not replication-task>]).
  Expected (AWS): ('ResourceNotFoundFault', "Category : <category> not found for source type replication-task").
  Actual (emulator): ('InvalidParameterValueException', 'Invalid event category: availability for source type: replication-task') — 'availability' is the instance-only category the check picked from DescribeEventCategories for this run; the requirement is the template, not that value.
  Replay assertion: check_dms_modify_event_subscription_rejects_a_category_of_the_other_source_type.py line 103 — AssertionError: "modifying to the instance-only category 'availability' gave ('InvalidParameterValueException', 'Invalid event category: availability for source type: replication-task')".

Smithy evidence for both: neither operation declares InvalidParameterValueException; both declare ResourceNotFoundFault with httpError 400.

## Steps to Reproduce
1. Boot the emulator and replay behavioral checks dms.event-subscription-create-rejects-category-outside-source-type and dms.modify-event-subscription-rejects-a-category-of-the-other-source-type.
2. By hand, Cause 1: call dms DescribeEventCategories and pick a category listed for source type 'replication-task' but not for 'replication-instance' (e.g. 'state change'). Create an SNS topic. Call dms CreateEventSubscription(SubscriptionName=<n>, SnsTopicArn=<topic>, SourceType='replication-instance', EventCategories=[<that category>], Enabled=true).
3. Observe the refusal: the emulator answers 400 with code 'InvalidParameterValueException' and message 'Invalid event category: <category> for source type: replication-instance'; AWS answers 400 with the modeled code 'ResourceNotFoundFault' and message 'Category : <category> not found for source type replication-instance'.
4. Confirm the rest of the create check passes: DescribeEventSubscriptions(SubscriptionName=<n>) answers ResourceNotFoundFault / 'No Event Subscriptions found matching provided filters', and the same create with EventCategories=['low storage'] succeeds and reads back with SourceType 'replication-instance'.
5. By hand, Cause 2: create a subscription with SourceType='replication-task' and one category listed for replication-task; wait until DescribeEventSubscriptions reports Status 'active'. Call dms ModifyEventSubscription(SubscriptionName=<n>, SourceType='replication-task', EventCategories=[<a category listed only for replication-instance>]).
6. Observe the same wrong code/message pair; AWS answers 400 'ResourceNotFoundFault' / 'Category : <category> not found for source type replication-task'. Confirm the subscription's EventCategoriesList is unchanged afterwards and a modify to a second replication-task category succeeds.
