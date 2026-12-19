Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-create-table-name-checked-before-table-class
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-create-table-name-checked-before-table-class dynamodb-create-table-name-violations-before-table-class dynamodb-create-table-resource-policy-notprincipal-rejected dynamodb-create-table-secondary-index-name-length-limits dynamodb-create-table-throughput-bounds-precedence dynamodb-create-table-vector-search-schema-attribute-name-length dynamodb-create-table-violations-listed-and-table-class-checked-first dynamodb-enum-violations-name-the-allowed-values dynamodb-conditional-operator-needs-two-expected-entries dynamodb-expected-operator-violations-on-single-item-writes dynamodb-item-operation-constraint-violations-listed-together dynamodb-items-without-the-partition-key-refused dynamodb-key-shape-type-and-empty-value-error-messages dynamodb-malformed-table-names-listed-with-other-violations dynamodb-return-option-violations-on-single-item-writes dynamodb-single-item-write-constraint-violations-listed-with-table-name dynamodb-single-item-write-violations-listed-with-key-or-item dynamodb-single-item-write-violations-listed-without-key-or-item dynamodb-delete-item-return-values-and-consumed-capacity-enum-errors-aggregate dynamodb-return-options-enum-errors-aggregate-in-fixed-order dynamodb-single-item-write-violation-precedence dynamodb-batch-caps-and-unprocessed dynamodb-execute-statement-number-literal-exponent-overflow-rejected dynamodb-partiql-backtick-ion-literals-rejected-by-type dynamodb-partiql-double-quoted-words-in-collections dynamodb-partiql-double-quoted-words-in-value-positions dynamodb-partiql-empty-string-key-values-in-every-statement dynamodb-partiql-index-qualifier dynamodb-partiql-insert-bag-refusals dynamodb-partiql-insert-nested-values-and-key-refusals dynamodb-partiql-insert-value-forms-other-than-one-struct dynamodb-partiql-insert-value-key-rules-and-existing-keys dynamodb-partiql-insert-values-keyword-refusals dynamodb-partiql-null-key-value-refusals dynamodb-partiql-number-literal-range-refusals-report-the-value-path dynamodb-partiql-parameters-and-literals-of-every-type dynamodb-partiql-quoted-and-unquoted-words-in-nested-values dynamodb-partiql-repeated-keys-in-nested-values dynamodb-partiql-repeated-struct-key-refusals dynamodb-partiql-select-limit-and-next-token-pages dynamodb-partiql-select-limit-values-and-malformed-next-token dynamodb-partiql-select-next-token-forms dynamodb-partiql-select-paging-limit-and-next-token dynamodb-partiql-statement-refusals-and-their-messages dynamodb-partiql-statement-validation-messages dynamodb-partiql-statement-validation-refusals dynamodb-partiql-update-document-paths-and-returning-keywords dynamodb-partiql-update-with-an-empty-set-clause
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|CreateTable|4xx->4xx|$.message
Issue-Key: dynamodb|PutItem|4xx->4xx|$.message
Issue-Key: dynamodb|DeleteItem|4xx->4xx|$.message
Issue-Key: dynamodb|TransactWriteItems|4xx->4xx|$.message
Issue-Key: dynamodb|ExecuteStatement|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: d1a844f83008eb0e659bedb46db4223a95e0a375

# dynamodb: validation refusals select the wrong violation, message form and detail clause (5 causes)

> _Note: this issue was identified against the code base at commit `d1a844f83008eb0e659bedb46db4223a95e0a375`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
Five net-new wire causes in the request-validation layer. Each request is refused with the right status (400) and error class, but the emulator picks a different VIOLATION, a different message FORM, or a different detail clause from the one AWS emits, so the refusal text a client reads is not AWS's. There are 5 causes to close.

Cause 1 of 5: CreateTable reports the service-level table-class complaint instead of the member constraint that AWS reports first.
  AWS: member constraint violations on the request are detected and reported BEFORE the TableClass value is examined, as the aggregated form "<N> validation error(s) detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must have length greater than or equal to 3" — fixed text is "<N> validation error detected: ", "Value '", "' at '", "' failed to satisfy constraint: Member must have length greater than or equal to ", with the count, the echoed request value, the member path and the bound taken from the request and the model. Smithy: CreateTable.TableName : TableArn (required) and TableClass : TableClass @enum [STANDARD, STANDARD_INFREQUENT_ACCESS]; the 3..255 / [a-zA-Z0-9_.-]+ table-name rule is recorded behavior (the model's own @length is 1..1024).
  Emulator: answers the table-class sentence 'Invalid table-class parameter provided. Please try again with a valid table-class value: [STANDARD, STANDARD_INFREQUENT_ACCESS].' and never emits the tableName violation at all.
  Why: a client that reads the message to learn WHICH field it got wrong is told the table class is bad when the table NAME is bad; after fixing the table class the request is still refused.
  Fix: the CreateTable handler's validation order — run the member-constraint pass (and let it win) before the table-class check.
  Traces: dynamodb-create-table-name-checked-before-table-class#task#1 (cluster of 18 steps, including dynamodb-create-table-secondary-index-name-length-limits#task#5..#8 and dynamodb-create-table-violations-listed-and-table-class-checked-first#task#2/#4/#5).

Cause 2 of 5: PutItem renders the ConditionalOperator enum refusal in the non-echoing form and names the wrong value set.
  AWS: "1 validation error detected: Value 'Q' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]" — the value-echoing form; fixed text as quoted, with the count, the echoed value and the member path from the request and the bracketed list from the model (Smithy: ConditionalOperator, type enum, values ["AND", "OR"]).
  Emulator: "1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]" — the member-constraint (non-echoing) rendering, which drops both the value and the member path and lists ALL instead of AND.
  Why: the message is where a caller learns which value was rejected and which values are accepted; here it learns neither the offending value nor the real set.
  Fix: the shared constraint-violation message builder for ConditionalOperator in the PutItem validation path — select the value-echoing rendering for this case. Note the open behavioral issue 20261218T134426Z-dynamodb-the-conditionaloperator-enum-constraint-message-on-putitem.md, which requires [ALL, OR] for the NON-echoing rendering: the two renderings need separate text, and the current state has the non-echoing one applied where AWS echoes.
  Traces: dynamodb-conditional-operator-needs-two-expected-entries#task#3 (cluster of 14 steps across the single-item-write violation fixtures).

Cause 3 of 5: DeleteItem reports the conditionalOperator violation where AWS reports the returnConsumedCapacity one.
  AWS: "1 validation error detected: Value 'Y' at 'returnConsumedCapacity' failed to satisfy constraint: Member must satisfy enum value set: [INDEXES, TOTAL, NONE]" (Smithy: ReturnConsumedCapacity, enum values [INDEXES, TOTAL, NONE]).
  Emulator: "1 validation error detected: Value 'Q' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]" — the right form, but about a different member of the same request.
  Why: when a request carries more than one violation and the service reports only one, the one it reports is part of the contract; a caller that fixes the reported member finds the request still refused for something it was never told about.
  Fix: the violation selection/ordering in the DeleteItem request-validation pass (which member wins when several are invalid).
  Traces: dynamodb-conditional-operator-needs-two-expected-entries#task#7 (cluster of 11 steps across the return-option/precedence fixtures).

Cause 4 of 5: the TransactWriteItems over-cap refusal message differs from the recorded one.
  AWS: refuses the over-cap list with the value-echoing member-constraint form, echoing the whole submitted TransactItems value and naming the list member (Smithy: TransactWriteItems.TransactItems : TransactWriteItemList, required, @length min 1 max 100), i.e. "1 validation error detected: Value '[TransactWriteItem(...), ...]' at '<memberPath>' failed to satisfy constraint: ..." — fixed text as quoted, with the echoed list and the bound from the request and the model.
  Emulator: 400 with a $.message that does not match that text (the recorded/actual pair is truncated at the replay transport cap, so only the divergence on $.message is reported; the recorded side is the echo form above).
  Why: SDKs and tests key on the cap refusal text; a differently worded refusal reads as a foreign error for a correctly rejected request.
  Fix: the TransactWriteItems input-validation message builder. The TransactGetItems arm of the SAME fixture (task#11) is already owned by 20261216T234538Z-dynamodb-transaction-and-key-validation-refusals-use-the.md; this write arm is unowned, so fix both message builders together.
  Traces: dynamodb-batch-caps-and-unprocessed#task#12.

Cause 5 of 5: an out-of-range PartiQL number literal is refused with a numeric-range sentence where AWS refuses it as not well formed.
  AWS: ExecuteStatement answers 400 ValidationException with "Statement wasn't well formed, can't be processed: " followed by the parser's own detail for the offending token — fixed text "Statement wasn't well formed, can't be processed: ", the detail being the variable part taken from the statement (Smithy: ExecuteStatement.Statement : PartiQLStatement, required, @length 1..8192; the model does not define refusal text, so this is recorded behavior).
  Emulator: "Number underflow. Attempting to store a number with magnitude smaller than supported range under root" — a storage-range complaint instead of the statement well-formedness class, for a statement AWS never got as far as evaluating.
  Why: a caller cannot distinguish a malformed statement from a storable-value problem, and parser-error handling tuned to AWS's class does not trigger.
  Fix: the PartiQL statement parser/validator's error classification in the ExecuteStatement handler — the well-formedness refusal must win over the numeric-range check for a literal the grammar already rejects.
  Traces: dynamodb-execute-statement-number-literal-exponent-overflow-rejected#task#7 (cluster of 66 steps across the PartiQL literal/collection fixtures). Adjacent but not covering it: 20261216T234538Z-dynamodb-partiql-refusals-never-fire-and-statement-parameters.md.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. Every cause is HTTP 400 vs 400 diverging on $.message.

Cause 1 (dynamodb-create-table-name-checked-before-table-class#task#1, CreateTable, cluster size 18):
  $.message: expected "1 validation error detected: Value 'ab' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3"
              got 'Invalid table-class parameter provided. Please try again with a valid table-class value: [STANDARD, STANDARD_INFREQUENT_ACCESS].'

Cause 2 (dynamodb-conditional-operator-needs-two-expected-entries#task#3, PutItem, cluster size 14):
  $.message: expected "1 validation error detected: Value 'Q' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]"
              got '1 validation error detected: Failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]'

Cause 3 (dynamodb-conditional-operator-needs-two-expected-entries#task#7, DeleteItem, cluster size 11):
  $.message: expected "1 validation error detected: Value 'Y' at 'returnConsumedCapacity' failed to satisfy constraint: Member must satisfy enum value set: [INDEXES, TOTAL, NONE]"
              got "1 validation error detected: Value 'Q' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]"

Cause 4 (dynamodb-batch-caps-and-unprocessed#task#12, TransactWriteItems):
  $.message: value_mismatch; the recorded text begins "1 validation error detected: Value '[TransactWriteItem(conditionCheck=null, put=Put(item={pk=AttributeValue(s=k0, ...)}, tableName=<table>, ...), delete=null, update=null), TransactWriteItem(... k1 ...), ..." — the full submitted list echoed back. The replay report truncates both sides of this detail at its transport cap, so the emulator's exact text must be read off a live request (see Steps to Reproduce); what the replay establishes is that the two differ for a 400/400 pair on $.message only.

Cause 5 (dynamodb-execute-statement-number-literal-exponent-overflow-rejected#task#7, ExecuteStatement, cluster size 66):
  $.message: expected "Statement wasn't well formed, can't be processed: "
              got 'Number underflow. Attempting to store a number with magnitude smaller than supported range under root'

Model evidence (smithy_query, services/service-com-amazonaws-dynamodb-dynamodb-20120810): CreateTable input TableName : TableArn (required), TableClass : TableClass; shape TableClass -> enum [STANDARD, STANDARD_INFREQUENT_ACCESS]; shape ConditionalOperator -> enum [AND, OR]; shape ReturnConsumedCapacity -> enum [INDEXES, TOTAL, NONE]; TransactWriteItems input TransactItems : TransactWriteItemList (required) and shape TransactWriteItemList -> list @length min 1 max 100; ExecuteStatement input Statement : PartiQLStatement (required) @length 1..8192. None of these shapes defines refusal text, so the recorded messages are the requirement.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters keyed status=400->400 whose detail names $.message for CreateTable, PutItem, DeleteItem, TransactWriteItems and ExecuteStatement.
3. Cause 1 — representative: fixture dynamodb-create-table-name-checked-before-table-class, step task#1: CreateTable with a 2-character TableName and an out-of-set TableClass; the message must name the tableName length violation, not the table class.
4. Cause 2 — dynamodb-conditional-operator-needs-two-expected-entries#task#3: PutItem with a two-entry legacy Expected map and ConditionalOperator='Q'; the message must echo the value and the 'conditionalOperator' path and list [AND, OR].
5. Cause 3 — dynamodb-conditional-operator-needs-two-expected-entries#task#7: DeleteItem carrying both an out-of-set ConditionalOperator and ReturnConsumedCapacity='Y'; the reported violation must be the returnConsumedCapacity one.
6. Cause 4 — dynamodb-batch-caps-and-unprocessed#task#12: TransactWriteItems with more than 100 Put members over the staged table; capture the full Error.Message from the live 400 and compare it to the recorded echo form (the replay detail is truncated).
7. Cause 5 — dynamodb-execute-statement-number-literal-exponent-overflow-rejected#task#7: ExecuteStatement with the fixture's out-of-range number literal; the refusal must be the "Statement wasn't well formed, can't be processed: " class, not a number under/overflow sentence.
8. Re-replay all five fixtures/steps plus their clusters' other members to confirm.
