Issue-Source: trace-sweep-divergence
Issue-Trace: dms-event-subscription-takes-listed-task-categories
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-event-subscription-takes-listed-task-categories
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|DescribeEventCategories|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 3617085f72736a63a3bdd8b327eed23c67d29f37

# dms DescribeEventCategories refuses an invalid SourceType with ValidationException instead of InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `3617085f72736a63a3bdd8b327eed23c67d29f37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEventCategories

## Description
One cause.

Cause 1 of 1: DescribeEventCategories rejects a SourceType the service does not publish through the generic validation channel, so the refusal carries the wrong error code.
  AWS:      Smithy (services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json): DescribeEventCategories takes DescribeEventCategoriesMessage {SourceType: String, Filters: FilterList} and declares NO operation-specific errors; EventCategoryGroup.SourceType documents the valid values as 'replication-instance | replication-server | security-group | replication-task'. Recorded behavior: AWS refuses a SourceType outside that set with HTTP 400 and the error code 'InvalidParameterValueException' — the DMS-wide channel for a parameter whose value is not acceptable. The recorded message matched the emulator's byte for byte (the replay reports only $.__type as diverging), so the sentence is already right; the requirement at issue is the error code that labels it, with the offending source-type value supplied from the request and the surrounding text fixed.
  Emulator: HTTP 400 with the same message but __type 'ValidationException' — the refusal is routed through a generic request-validation channel rather than DMS's invalid-parameter-value channel.
  Why:      an SDK client classifies a refusal by its error code, not its text. Code that catches/branches on 'InvalidParameterValueException' (the code every other DMS parameter refusal uses) never fires, and 'ValidationException' surfaces as an unrecognized error type, so a caller probing which source types exist treats a routine rejection as an unknown service failure and aborts instead of trying the next source type. Retry/classification logic keyed on the code is wrong even though the human-readable message looks correct.
  Fix:      the DescribeEventCategories handler's SourceType validation in the DMS service — raise DMS's InvalidParameterValueException (the error code used for bad parameter values across this service) instead of the generic ValidationException, keeping the existing message and HTTP 400.
  Traces:   dms-event-subscription-takes-listed-task-categories#task#8. Not covered by the open dms issues on this surface: 20261212T031105Z-dms-event-subscriptions-omit-eventsubscriptionarn-and-diverge-on.md, 20261212T111554Z-dms-modifyeventsubscription-refuses-an-out-of-source-type.md and 20261212T220750Z-dms-event-category-validation-refuses-out-of-source.md all concern Create/ModifyEventSubscription raising InvalidParameterValueException where AWS raises ResourceNotFoundFault — the opposite direction, on different operations; the replay reports this step as unowned.

## Evidence
dms-event-subscription-takes-listed-task-categories#task#8, operation DescribeEventCategories: expected HTTP 400 / actual HTTP 400 (status agrees), body divergence '$.__type: value_mismatch (expected \'InvalidParameterValueException\', got \'ValidationException\')'. No $.message divergence is reported for this step, so the emulator's error text already matches the recorded AWS message for this refusal class and only the error code is wrong. Smithy: DescribeEventCategories declares no operation-specific errors, so the code is not model-derived; the recorded response is the authority for it.

## Steps to Reproduce
1. Boot the emulator and replay fixture dms-event-subscription-takes-listed-task-categories, step task#8.
2. By hand: call dms DescribeEventCategories with a SourceType outside the documented set ('replication-instance', 'replication-server', 'security-group', 'replication-task').
3. Observe the refusal: the emulator answers HTTP 400 with __type 'ValidationException'; AWS answers HTTP 400 with __type 'InvalidParameterValueException' and the same message.
4. Confirm the valid path is unaffected: DescribeEventCategories with SourceType 'replication-task' still answers 200 with that source type's category group.
