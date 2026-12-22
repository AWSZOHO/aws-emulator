Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-create-table-answer-index-projected-attribute-order
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-create-table-answer-index-projected-attribute-order dynamodb-create-table-answer-with-local-index-and-include-projected-global-index
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|CreateTable|2xx->2xx|$.TableDescription.GlobalSecondaryIndexes[*].Projection.NonKeyAttributes[*]
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4c8bd76a8aae71cb9993e997b70c7f7eb3b90815

# CreateTable reorders Projection NonKeyAttributes in its echo

> _Note: this issue was identified against the code base at commit `4c8bd76a8aae71cb9993e997b70c7f7eb3b90815`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTable

## Description
THIS BUNDLE CONTAINS 2 CAUSES (2 wire divergence clusters sharing one root fault). Both must be closed before submitting. Neither is stub-blocked or OWNED in the wire replay report.

Shared fault: the GlobalSecondaryIndexes[*].Projection.NonKeyAttributes list in a CreateTable answer (and in the DescribeTable answers taken from the same stored definition) comes back in an arbitrary order instead of the request's order, so the echoed index definition does not match what was submitted.

Cause 1 of 2: a GSI created with Projection.ProjectionType INCLUDE and NonKeyAttributes [a, b, c, d] is echoed as [c, a, d, b].
AWS: Smithy (com.amazonaws.dynamodb#DynamoDB_20120810, awsJson1_0): Projection.NonKeyAttributes -> NonKeyAttributeNameList, a LIST (@length min 1 max 20) of NonKeyAttributeName (@length 1..255) — a list, not a set: it has no @uniqueItems and no sort trait, and an ordered list member round-trips in the order it was given. Projection doc: "Represents attributes that are copied (projected) from the table into an index"; NonKeyAttributes doc: "Represents the non-key attribute names which will be projected into the index." Recorded behavior for the echo: CreateTable answers 200 with TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes in exactly the request order, and the following DescribeTable repeats it.
Emulator: HTTP 200 and the right members, but the list is permuted. Replay diff on CreateTable: `$.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[0]: value_mismatch (expected 'a', got 'c')`, `[1]: (expected 'b', got 'a')`, `[2]: (expected 'c', got 'd')`, `[3]: (expected 'd', got 'b')` — i.e. the submitted [a,b,c,d] is stored and re-serialized as [c,a,d,b]. The same permutation then appears in the DescribeTable step of the fixture (cluster member task#2), so the order is lost at storage time, not only in the CreateTable serializer.
Why: a client that compares the echoed index definition with the one it submitted (idempotent create, infrastructure drift detection, CDK/CloudFormation-style converge-and-verify, or a plain equality assertion in a test) concludes the service created something other than what it asked for, and diffs it forever because the order never settles to the request's. Ordering is also unstable rather than merely sorted, so no client-side canonicalisation other than sorting both sides can hide it.
Fix: the CreateTable/UpdateTable index-definition state in the dynamodb service crate — NonKeyAttributes must be stored as an ordered list (it is being held in an unordered collection) and echoed by the CreateTable and DescribeTable serializers in the request order. Nothing else in these answers diverges.
Traces: dynamodb-create-table-answer-index-projected-attribute-order#task#1 (representative) and #task#2 (the DescribeTable of the same table) in the same cluster.

Cause 2 of 2: the same reordering on a table created with a local secondary index alongside an INCLUDE-projected global index, where the GSI's NonKeyAttributes [y, x] is echoed as [x, y].
AWS: as Cause 1 — the list is echoed in request order, here [y, x].
Emulator: `$.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[0]: value_mismatch (expected 'y', got 'x')`, `[1]: (expected 'x', got 'y')`, HTTP 200.
Why / Fix: as Cause 1. This cluster shows the defect is not specific to a four-element list or to a GSI-only table.
Traces: dynamodb-create-table-answer-with-local-index-and-include-projected-global-index#task#1.

Related but NOT covering these: open issue 20261103T042714Z-dynamodb-createtable-updatetable-accept-schemas-aws-refuses-and.md concerns CreateTable/UpdateTable accepting schemas AWS refuses and the wording of those refusals; it carries none of these fixture/step keys and these steps are accepted (200) answers, not refusals.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 11368/11606 steps passed (97.9%), bootstrap_signal false, emulator_up true, 39 divergence clusters, all dynamodb. Both clusters below carry stub_path "" and owned_by [].

Cluster 1 (index 9) fixture dynamodb-create-table-answer-index-projected-attribute-order step task#1, operation CreateTable, expected status 200, actual 200:
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[0]: value_mismatch (expected 'a', got 'c')
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[1]: value_mismatch (expected 'b', got 'a')
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[2]: value_mismatch (expected 'c', got 'd')
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[3]: value_mismatch (expected 'd', got 'b')
  Also affected (same cluster, the DescribeTable of that table): dynamodb-create-table-answer-index-projected-attribute-order#task#2.

Cluster 2 (index 10) fixture dynamodb-create-table-answer-with-local-index-and-include-projected-global-index step task#1, expected 200, actual 200:
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[0]: value_mismatch (expected 'y', got 'x')
  $.TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes[1]: value_mismatch (expected 'x', got 'y')

Model citation (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): Projection = structure { ProjectionType -> ProjectionType (enum KEYS_ONLY|INCLUDE|ALL), NonKeyAttributes -> NonKeyAttributeNameList }; NonKeyAttributeNameList is type "list", @length min 1 max 20, member NonKeyAttributeName @length 1..255 — no @uniqueItems, so it is an ordered list whose order is part of the echoed value. The attribute names a/b/c/d and x/y are the fixtures' values; the requirement is that whatever names are submitted come back in the submitted order.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay simparity-wire-aws-v1; both fixtures named in Traces reproduce it.
2. Manually: CreateTable(TableName=<t>, AttributeDefinitions for the table and index keys, KeySchema=[{pk,HASH}], BillingMode='PAY_PER_REQUEST', GlobalSecondaryIndexes=[{IndexName:'gsi', KeySchema:[{g,HASH}], Projection:{ProjectionType:'INCLUDE', NonKeyAttributes:['a','b','c','d']}}]).
3. Assert HTTP 200 and TableDescription.GlobalSecondaryIndexes[0].Projection.NonKeyAttributes == ['a','b','c','d'] — element for element, in the submitted order. The emulator answers ['c','a','d','b'].
4. DescribeTable(<t>) and assert the same list in the same order (the emulator repeats its permutation, so the order is lost in stored state).
5. Repeat with a table that also carries a LocalSecondaryIndex and a GSI projecting NonKeyAttributes ['y','x']; assert the echo is ['y','x'], not ['x','y'].
6. Regression guards that currently pass: the index names, KeySchema, ProjectionType and the rest of TableDescription must stay as they are; only the order of NonKeyAttributes changes.
