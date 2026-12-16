Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__glue__sqs.catalog-table-and-database-changes-publish-database-state-change-events events__glue__sqs.partition-changes-publish-table-state-change-events-with-partition-values
Issue-Key: events__glue__sqs.catalog-table-and-database-changes-publish-database-state-change-events|_drain#15|Timeout|got = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=2)
Issue-Key: events__glue__sqs.partition-changes-publish-table-state-change-events-with-partition-values|_receive_all#26|Timeout|batch = sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=2)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.glue#AWSGlue com.amazonaws.sqs#AmazonSQS
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# events__glue__sqs: Glue Data Catalog changes publish no Database/Table State Change events

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDatabase

## Description
Cause 1 of 1: Glue Data Catalog mutations emit no state-change events to EventBridge.

AWS: recorded behavior only. Creating/updating a database or its tables publishes a Glue Database State Change event naming the database and the changed tables, and partition changes publish a Glue Table State Change event whose detail carries the affected partition values, so a rule on the Glue source delivers them to its queue.

Emulator: no Glue catalog event ever reaches the rule's queue; both scenarios are killed at the 60 s cap ('Check timed out after 60.0s'). The two checks differ only in which catalog mutation they drive and which detail field they read, so they share one cause: the Glue catalog publishes nothing.

Why: a data pipeline that reacts to catalog changes (re-crawling, invalidating a cache, kicking off a job when a partition appears) never fires.

Fix: the Glue catalog write handlers (CreateDatabase/UpdateDatabase/Create-Update-DeleteTable/Create-DeletePartition) and their EventBridge publisher.

Traces: the two failing checks below.

## Evidence
Expected: a Glue Database State Change event for database/table changes and a Glue Table State Change event carrying the partition values for partition changes.
Actual: both checks fail with 'Check timed out after 60.0s' — no Glue event is ever delivered.

## Steps to Reproduce
1. PutRule for the Glue event source with an SQS target and the queue policy allowing events.amazonaws.com.
2. CreateDatabase, CreateTable/UpdateTable, then CreatePartition/DeletePartition.
3. Read the queue — no Database or Table State Change event arrives.
