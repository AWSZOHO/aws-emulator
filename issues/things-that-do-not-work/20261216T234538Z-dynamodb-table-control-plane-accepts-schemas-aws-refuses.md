Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-create-table-resource-policy-notprincipal-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-create-table-resource-policy-notprincipal-rejected dynamodb-create-table-secondary-indexes-and-refused-definitions dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected dynamodb-create-table-answer-index-projected-attribute-order dynamodb-create-table-answer-with-local-index-and-include-projected-global-index dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared dynamodb-lone-violations-answered-with-or-without-count dynamodb-bulk-put-items-cancel-lifecycle
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|CreateTable|4xx->2xx|$.__type
Issue-Key: dynamodb|CreateTable|4xx->2xx|$.message
Issue-Key: dynamodb|CreateTable|4xx->2xx|status
Issue-Key: dynamodb|DescribeTable|4xx->2xx|$.__type
Issue-Key: dynamodb|DescribeTable|4xx->2xx|$.message
Issue-Key: dynamodb|DescribeTable|4xx->2xx|status
Issue-Key: dynamodb|CreateTable|4xx->4xx|$.__type
Issue-Key: dynamodb|CreateTable|2xx->2xx|$.TableDescription.GlobalSecondaryIndexes[*].Projection.NonKeyAttributes[*]
Issue-Key: dynamodb|UpdateTable|2xx->2xx|$.TableDescription.TableStatus
Issue-Key: dynamodb|DescribeTable|2xx->2xx|$.Table.GlobalSecondaryIndexes[*].OnDemandThroughput.MaxReadRequestUnits
Issue-Key: dynamodb|DescribeTable|4xx->4xx|$.message
Issue-Key: dynamodb|DeleteTable|4xx->4xx|$.message
Issue-Key: dynamodb|CancelBulkOperation|4xx->4xx|$.message
Issue-Related: 20261211T222119Z-dynamodb-request-validation-messages-wrong-error-template-wrong.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# dynamodb: table control-plane accepts schemas AWS refuses and misreports describe output (10 causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
Ten net-new wire causes on the DynamoDB control plane: a CreateTable AWS refuses succeeds (and the table then exists), a refusal that does fire carries the wrong error class, the TableDescription echo reorders and over-reports members, UpdateTable reports the wrong terminal status, two multi-violation messages are ordered wrongly, and the bulk-operation cancel refusal is emulator-worded. There are 10 causes to close.

Cause 1 of 10: CreateTable accepts a ResourcePolicy containing NotPrincipal.
  AWS: 400 ValidationException ($.__type 'com.amazon.coral.validate#ValidationException') with message 'One or more parameter values were invalid: Invalid policy document: Has prohibited field NotPrincipal' - fixed text; the prohibited field name is taken from the submitted document.
  Emulator: 200 - the table is created with the policy.
  Why: a policy document AWS rejects outright is persisted, so an emulator-tested deployment ships a table whose resource policy real AWS will refuse.
  Fix: resource-policy document validation in the CreateTable handler's validation stage.
  Traces: dynamodb-create-table-resource-policy-notprincipal-rejected#task#1 (cluster of 3, also covering dynamodb-create-table-secondary-indexes-and-refused-definitions#task#7 and dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected#task#1).

Cause 2 of 10: the table that should not exist is then describable.
  AWS: 400 ResourceNotFoundException ('com.amazonaws.dynamodb.v20120810#ResourceNotFoundException') with message 'Requested resource not found: Table: <tableName> not found' - fixed text 'Requested resource not found: Table: ' + the requested table name + ' not found'.
  Emulator: 200 with a full TableDescription.
  Why: the leaked state from cause 1 is observable, so a client's 'did the create fail?' probe answers wrongly too.
  Fix: follows from cause 1 (do not create the table), plus the DescribeTable not-found path.
  Traces: dynamodb-create-table-resource-policy-notprincipal-rejected#task#3 (cluster also covers dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected#task#3).

Cause 3 of 10: a WarmThroughput below the on-demand initial throughput is refused with the wrong error.
  AWS: 400 ValidationException with message 'One or more parameter values were invalid: Requested WriteUnitsPerSecond for WarmThroughput for table is lower than initial throughput for OnDemand. See: https://docs.aws.amazon.com/amazondynamodb/latest/developerguide/on-demand-capacity-mode.html#on-demand-capacity-mode-initial' - all fixed text (the member name WriteUnitsPerSecond identifies which half of WarmThroughput was too low).
  Emulator: 400 'com.amazonaws.dynamodb.v20120810#ResourceInUseException' with 'Attempt to change a resource which is still in use: Table is being created: <tableName>'.
  Why: ResourceInUseException reads as a transient conflict, so a client retries a request that can never succeed instead of fixing WarmThroughput. Smithy binds LimitExceededException and ResourceInUseException to CreateTable; the validation refusal is the service-common ValidationException.
  Fix: WarmThroughput range validation in the CreateTable handler, ordered ahead of the table-state check that currently produces the ResourceInUseException.
  Traces: dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected#task#2.

Cause 4 of 10: CreateTable reorders Projection.NonKeyAttributes in its echo.
  AWS: recorded behavior only - the TableDescription echoes NonKeyAttributes in the order submitted ('a','b','c','d'). Smithy models Projection.NonKeyAttributes : NonKeyAttributeNameList @length(1..20) (an ordered list, not a set).
  Emulator: returns 'c','a','d','b' - a different permutation.
  Why: a client that round-trips CreateTable output into a later template or comparison sees a schema that differs from the one it submitted, and any equality check on the index definition fails.
  Fix: the CreateTable response serializer / index-definition state must preserve submitted list order.
  Traces: dynamodb-create-table-answer-index-projected-attribute-order#task#1 (cluster also covers task#2).

Cause 5 of 10: the same reordering on a table with an LSI plus an INCLUDE-projected GSI.
  AWS: recorded behavior only - NonKeyAttributes echoed as 'y','x'.
  Emulator: 'x','y'.
  Why: as cause 4, confirming the reordering is unconditional rather than specific to one index shape.
  Fix: as cause 4.
  Traces: dynamodb-create-table-answer-with-local-index-and-include-projected-global-index#task#1.

Cause 6 of 10: UpdateTable reports UPDATING where AWS reports ACTIVE.
  AWS: recorded behavior only - clearing a GSI's OnDemandThroughput answers with $.TableDescription.TableStatus 'ACTIVE'.
  Emulator: 'UPDATING'.
  Why: a client that waits for ACTIVE before its next call blocks on a transition AWS never reports for this update.
  Fix: the UpdateTable handler's status transition for throughput-only index updates.
  Traces: dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared#task#5.

Cause 7 of 10: a cleared OnDemandThroughput maximum is reported back as -1.
  AWS: the member is absent once the maximum is removed. Smithy documents OnDemandThroughput.MaxReadRequestUnits: 'To remove the maximum OnDemandThroughput that is currently set on your table, set the value of MaxReadRequestUnits to -1' - so -1 is a removal sentinel in the request, never a value in the response.
  Emulator: DescribeTable serves $.Table.GlobalSecondaryIndexes[0].OnDemandThroughput.MaxReadRequestUnits = -1.
  Why: a client reading the describe output sees a nonsensical negative ceiling and may echo it back or treat the index as capped at -1 units.
  Fix: the UpdateTable/DescribeTable state for OnDemandThroughput - the sentinel must clear the stored maximum, not be stored.
  Traces: dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared#task#6 (cluster also covers task#7).

Cause 8 of 10: DescribeTable lists two table-name violations in the wrong order.
  AWS: 400 with message '2 validation errors detected: Value 'd!' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3; Value 'd!' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+' - the length violation is listed first, then the pattern violation. Fixed text: '<n> validation errors detected: ' then '; '-joined clauses of the form "Value '<submitted value>' at '<member path>' failed to satisfy constraint: <constraint text>"; the value and member path come from the request.
  Emulator: emits the same two clauses with pattern first and length second.
  Why: a client asserting on the documented message text (or on the first clause, which is the one AWS considers primary) does not match.
  Fix: the aggregation order of constraint violations for a single member in the request validator.
  Traces: dynamodb-lone-violations-answered-with-or-without-count#task#15.

Cause 9 of 10: DeleteTable orders the same pair the same wrong way.
  AWS: as cause 8.
  Emulator: as cause 8.
  Why: as cause 8 - the ordering rule is per-member, so it must hold on every operation that validates a table name.
  Fix: as cause 8, in the shared validator. (The related open issue 20261211T222119Z-dynamodb-request-validation-messages-wrong-error-template-wrong.md covers other aggregation-order causes but does not carry these two replay keys.)
  Traces: dynamodb-lone-violations-answered-with-or-without-count#task#16.

Cause 10 of 10: the bulk-operation terminal-state cancel refusal is emulator-worded.
  AWS: 400 with message 'Invalid Request: Operation already in terminal state: COMPLETED' - fixed text 'Invalid Request: Operation already in terminal state: ' + the operation's current terminal BulkOperationStatus. Smithy models CancelBulkOperation{BulkOperationArn @required} -> errors ResourceNotFoundException, InvalidEndpointException; the refusal itself is the service-common validation error.
  Emulator: 'Bulk operation <bulkOperationArn> has already reached status COMPLETED and cannot be cancelled' - different fixed text, and it echoes the ARN, which AWS's message does not.
  Why: a client matching the documented refusal cannot distinguish 'already finished' from any other cancel failure.
  Fix: the CancelBulkOperation handler's terminal-state refusal message. (The open issue 20261209T085408Z-dynamodb-4-net-new-causes-bulk-operations-write.md mentions an emulator-worded terminal-state cancel refusal but does not carry this replay key.)
  Traces: dynamodb-bulk-put-items-cancel-lifecycle#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (dynamodb-create-table-resource-policy-notprincipal-rejected#task#1, CreateTable): status expected 400, got 200; $.__type missing (expected 'com.amazon.coral.validate#ValidationException'); $.message missing (expected 'One or more parameter values were invalid: Invalid policy document: Has prohibited field NotPrincipal'). Cluster size 3.
Cause 2 (same fixture #task#3, DescribeTable): status expected 400, got 200; $.__type missing (expected 'com.amazonaws.dynamodb.v20120810#ResourceNotFoundException'); $.message missing (expected 'Requested resource not found: Table: <tableName> not found').
Cause 3 (dynamodb-create-table-warm-throughput-below-on-demand-initial-rejected#task#2, 400 vs 400): $.__type expected 'com.amazon.coral.validate#ValidationException', got 'com.amazonaws.dynamodb.v20120810#ResourceInUseException'; $.message expected 'One or more parameter values were invalid: Requested WriteUnitsPerSecond for WarmThroughput for table is lower than initial throughput for OnDemand. See: https://docs.aws.amazon.com/amazondynamodb/latest/developerguide/on-demand-capacity-mode.html#on-demand-capacity-mode-initial', got 'Attempt to change a resource which is still in use: Table is being created: <tableName>'.
Cause 4 (dynamodb-create-table-answer-index-projected-attribute-order#task#1, 200 vs 200): $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[0..3] expected 'a','b','c','d', got 'c','a','d','b'.
Cause 5 (dynamodb-create-table-answer-with-local-index-and-include-projected-global-index#task#1, 200 vs 200): NonKeyAttributes[0] expected 'y' got 'x'; [1] expected 'x' got 'y'.
Cause 6 (dynamodb-gsi-on-demand-throughput-set-at-create-then-cleared#task#5, UpdateTable, 200 vs 200): $.TableDescription.TableStatus expected 'ACTIVE', got 'UPDATING'.
Cause 7 (same fixture #task#6, DescribeTable, 200 vs 200): $.Table.GlobalSecondaryIndexes[0].OnDemandThroughput.MaxReadRequestUnits unexpected_present (expected None, got -1).
Cause 8 (dynamodb-lone-violations-answered-with-or-without-count#task#15, DescribeTable, 400 vs 400): the two clauses of the '2 validation errors detected: ...' message are emitted pattern-before-length where AWS emits length-before-pattern.
Cause 9 (same fixture #task#16, DeleteTable, 400 vs 400): identical ordering delta.
Cause 10 (dynamodb-bulk-put-items-cancel-lifecycle#task#7, CancelBulkOperation, 400 vs 400): $.message expected 'Invalid Request: Operation already in terminal state: COMPLETED', got 'Bulk operation <arn> has already reached status COMPLETED and cannot be cancelled'.

Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810): CreateTable{TableName @required, ResourcePolicy, WarmThroughput, OnDemandThroughput, GlobalSecondaryIndexes} -> errors InternalServerError, InvalidEndpointException, LimitExceededException, ResourceInUseException; Projection{NonKeyAttributes: NonKeyAttributeNameList @length(1..20)}; OnDemandThroughput.MaxReadRequestUnits documents -1 as the removal sentinel; CancelBulkOperation{BulkOperationArn @required @length(37..1024)} -> errors InvalidEndpointException, ResourceNotFoundException.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters keyed service=dynamodb|CreateTable, |DescribeTable, |UpdateTable, |DeleteTable and |CancelBulkOperation.
3. Representative: fixture dynamodb-create-table-resource-policy-notprincipal-rejected, step task#1 - CreateTable with the fixture's ResourcePolicy containing NotPrincipal and check for 400 ValidationException with the documented message instead of 200; then step task#3 to confirm the table is absent.
4. Repeat for each fixture#step in trace_ids.
