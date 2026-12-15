Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.delete-item-lowercase-conditional-operator-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.delete-item-lowercase-conditional-operator-rejected|run#10|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 26fd861b1dee283b2ea257bd1bd4c1b10781e598

# dynamodb: the ConditionalOperator enum-constraint ValidationException lists the value set as [ALL, OR] instead of AWS's [AND, OR]

> _Note: this issue was identified against the code base at commit `26fd861b1dee283b2ea257bd1bd4c1b10781e598`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteItem

## Description
Cause 1 of 1: a case-invalid ConditionalOperator is correctly refused, but the refusal message names the wrong set of permitted enum values.

AWS: ConditionalOperator (Smithy: com.amazonaws.dynamodb#ConditionalOperator, type enum, values ["AND", "OR"]) is a case-sensitive enum bound on DeleteItem/PutItem/UpdateItem/Query/Scan input. A value outside that set is refused before the condition is evaluated with HTTP 400 ValidationException, whose message is the standard AWS constraint-violation template: "<N> validation error detected: Value '<supplied value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [<the modelled values, comma-separated>]". The fixed text is everything outside the angle brackets; the variable parts are the violation count, the value echoed from the request, the member path, and — critically — the enum value list, which comes from the model and is therefore always exactly [AND, OR] for this member. Recorded behavior for the lowercase value "and" is ValidationException with "1 validation error detected: Value 'and' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]".

Emulator: the status, the error code, the count, the echoed value and the member path are all right, but the value list is wrong — the emulator answers "1 validation error detected: Value 'and' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]". "ALL" is not a ConditionalOperator value at all (it belongs to other DynamoDB enums such as the Select/ProjectionType families), so the emulator's constraint table for this member is populated from the wrong value set.

Why: the message is the only place a client or an operator learns which values are accepted. A caller that reads the refusal and retries with "ALL" — the value the emulator advertises — is refused again, and an SDK or test that asserts on AWS's refusal text (every such assertion names [AND, OR]) fails against the emulator even though the request was rejected for the right reason. It also misreports the API surface in logs and support traffic.

Fix: the enum-constraint validation for the ConditionalOperator member in the DynamoDB request validation layer (the shared constraint-violation message builder used by the DeleteItem handler's input validation) must render the value list from the ConditionalOperator enum's own members, not from an unrelated enum. Apply the same table to every operation that binds ConditionalOperator (DeleteItem, PutItem, UpdateItem, Query, Scan), since they share the member.

Traces: dynamodb.delete-item-lowercase-conditional-operator-rejected.

Related but distinct from the open issue 20261211T083807Z-dynamodb-2-net-new-causes-the-6-lsi.md (legacy-Expected messages dropping AWS's '1 validation error detected' prefix): here the prefix and the structure are present and only the enum value list is wrong, so that issue does not cover this.

## Evidence
Check dynamodb.delete-item-lowercase-conditional-operator-rejected, step: DeleteItem on a PAY_PER_REQUEST table with Key={id:{S:'order-7'}}, Expected={colour EQ teal, size EQ 9} and ConditionalOperator="and".

Expected (AWS): ClientError Code="ValidationException", Message="1 validation error detected: Value 'and' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]" (HTTP 400).

Actual (emulator): ClientError Code="ValidationException", Message="1 validation error detected: Value 'and' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]".

Assertion from the replay: AssertionError: lowercase ConditionalOperator answered ('ValidationException', "1 validation error detected: Value 'and' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]").

Model evidence: smithy_query shape ConditionalOperator -> {"type": "enum", "values": ["AND", "OR"]} — "ALL" is not a member.

Because the check aborts on this first assertion, the remainder of the recorded behavior it covers (the refused delete must leave the item intact; ConditionalOperator="AND" over one true and one false Expected clause must answer ConditionalCheckFailedException "The conditional request failed"; ConditionalOperator="OR" must delete and return ALL_OLD attributes) is unverified and may hide further divergence.

## Steps to Reproduce
1. CreateTable with KeySchema id (HASH, S), BillingMode=PAY_PER_REQUEST; wait for ACTIVE.
2. PutItem Item={id:{S:'order-7'}, colour:{S:'teal'}, size:{N:'4'}}.
3. DeleteItem(TableName=<table>, Key={id:{S:'order-7'}}, Expected={'colour':{ComparisonOperator:'EQ',AttributeValueList:[{S:'teal'}]},'size':{ComparisonOperator:'EQ',AttributeValueList:[{N:'9'}]}}, ConditionalOperator='and').
4. Inspect the ValidationException message: the emulator lists the enum value set as [ALL, OR]; AWS lists [AND, OR].
