Issue-Source: trace-sweep-divergence
Issue-Trace: budgets-own-role-spend-across-principal-budgets
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: budgets-own-role-spend-across-principal-budgets budgets-principal-budget-spend-rows
Issue-Shape-Id: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Key: budgets|DescribeBudgetSpendForPrincipal|4xx->2xx|$.Message
Issue-Key: budgets|DescribeBudgetSpendForPrincipal|4xx->2xx|$.__type
Issue-Key: budgets|DescribeBudgetSpendForPrincipal|4xx->2xx|status
Issue-Key: budgets|DescribeBudgetSpend|4xx->2xx|$.Message
Issue-Key: budgets|DescribeBudgetSpend|4xx->2xx|$.__type
Issue-Key: budgets|DescribeBudgetSpend|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Trace-Services: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Commit: bcc04f465da6b910f7949164c85499e0c6c65b1f

# budgets spend APIs accept invalid input instead of returning InvalidParameterException 400

> _Note: this issue was identified against the code base at commit `bcc04f465da6b910f7949164c85499e0c6c65b1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBudgetSpend

## Description
The budgets emulator performs no input validation on the spend-query operations: requests AWS rejects with HTTP 400 InvalidParameterException are answered 200 with a normal success body. This issue bundles 2 causes; both must be closed before submitting.

Cause 1 of 2: DescribeBudgetSpendForPrincipal does not validate Principal.Id against Principal.Type (fixture budgets-own-role-spend-across-principal-budgets, step task#5).
AWS: Smithy DescribeBudgetSpendForPrincipal takes a required Principal of shape com.amazonaws.budgets#SpendPrincipal, whose required Type is the enum SpendPrincipalType (IDENTITY_CENTER_USER | IAM_PRINCIPAL) and whose required Id is SpendPrincipalInputId with pattern ^(([0-9a-f]{10}-)?[A-Fa-f0-9]{8}-...|arn:aws(-[a-z]+)*:(iam::[0-9]{12}:(root|(role|user)/...)|sts::[0-9]{12}:(assumed-role/...|federated-user/...)))$ — i.e. a UUID-shaped Identity Center user id for IDENTITY_CENTER_USER and an IAM/STS ARN for IAM_PRINCIPAL. The operation models InvalidParameterException (errorKind client, httpError 400, "An error on the client occurred. Typically, the cause is an invalid input value."). The recording shows that when the Id form does not match the declared Type, AWS answers HTTP 400 with __type "InvalidParameterException" and Message exactly "Principal id does not fit its type." — that message is entirely fixed text, with no value interpolated from the request.
Emulator: answers HTTP 200 with a success body; no __type and no Message are emitted.
Why: a client that mis-pairs a principal type and id gets a 200 and an empty/garbage spend answer instead of a client error, so the bug is silently attributed to the account having no spend; error-handling and retry paths that branch on InvalidParameterException are never exercised, and validation-regression tests built against the emulator pass for input real AWS rejects.
Fix: DescribeBudgetSpendForPrincipal's input validation — check Principal.Id against the form implied by Principal.Type before any state lookup and raise InvalidParameterException (HTTP 400, __type InvalidParameterException, Message "Principal id does not fit its type.").
Traces: budgets-own-role-spend-across-principal-budgets#task#5.

Cause 2 of 2: DescribeBudgetSpend does not validate GroupBy against the budget's SpendAttributions (fixture budgets-principal-budget-spend-rows, step task#5).
AWS: Smithy DescribeBudgetSpend takes GroupBy as a list of com.amazonaws.budgets#GroupDefinition (length 0..2), whose required Type is BudgetLimitDimensionType — documented as "The type of the group. The only valid value is DIMENSION" — and whose required Key is documented as "The key to group by. The key must be the same value as the budget's SpendAttributions. Valid values are IDENTITY_CENTER_USER and IAM_PRINCIPAL." The operation models InvalidParameterException (client, httpError 400). The recording shows a GroupBy that violates that rule answered HTTP 400 with __type "InvalidParameterException" and Message "GroupBy must be DIMENSION on the budget's SpendAttributions key, IAM_PRINCIPAL." — the fixed text is "GroupBy must be DIMENSION on the budget's SpendAttributions key, " followed by the named budget's own SpendAttributions key taken from service state (IAM_PRINCIPAL for this budget, IDENTITY_CENTER_USER for a budget attributed that way) and a terminating period.
Emulator: answers HTTP 200 with a normal DescribeBudgetSpend body; no __type and no Message.
Why: a client grouping by a dimension the budget does not attribute spend by receives a 200 whose grouping silently differs from what it asked for, so it charts spend under the wrong grouping instead of being told the request is invalid.
Fix: DescribeBudgetSpend's input validation — reject any GroupDefinition whose Type is not DIMENSION or whose Key differs from the target budget's SpendAttributions key, with InvalidParameterException (HTTP 400) and the message above, interpolating the budget's own SpendAttributions key.
Traces: budgets-principal-budget-spend-rows#task#5.

No open issue covers these; the repo's open issues concern cloudwatch/ecr/ecs and a cleanrooms stub.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 106 steps, 99 passed, 7 mismatched).

budgets-own-role-spend-across-principal-budgets#task#5 DescribeBudgetSpendForPrincipal:
  status: expected 400, got 200
  $.__type: missing (expected 'InvalidParameterException', got None)
  $.Message: missing (expected 'Principal id does not fit its type.', got None)

budgets-principal-budget-spend-rows#task#5 DescribeBudgetSpend:
  status: expected 400, got 200
  $.__type: missing (expected "GroupBy must be DIMENSION on the budget's SpendAttributions key, IAM_PRINCIPAL." under $.Message, 'InvalidParameterException' under $.__type, got None for both)

Model citations: Smithy com.amazonaws.budgets — DescribeBudgetSpendForPrincipal errors include InvalidParameterException (client, httpError 400); SpendPrincipal.Id pattern restricts the id form per SpendPrincipalType; GroupDefinition.Key doc: "The key must be the same value as the budget's SpendAttributions. Valid values are IDENTITY_CENTER_USER and IAM_PRINCIPAL."

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture budgets-own-role-spend-across-principal-budgets step task#5: call DescribeBudgetSpendForPrincipal with a Principal whose Id does not match its declared Type. Expected HTTP 400 InvalidParameterException "Principal id does not fit its type."; the emulator returns 200.
4. Fixture budgets-principal-budget-spend-rows step task#5: call DescribeBudgetSpend with a GroupBy whose Type/Key is not DIMENSION on the budget's SpendAttributions key. Expected HTTP 400 InvalidParameterException "GroupBy must be DIMENSION on the budget's SpendAttributions key, <budget's SpendAttributions key>."; the emulator returns 200.
