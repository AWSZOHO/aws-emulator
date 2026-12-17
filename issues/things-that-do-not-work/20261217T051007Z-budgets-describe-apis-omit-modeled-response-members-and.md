Issue-Source: trace-sweep-divergence
Issue-Trace: budgets-principal-budget-spend-rows
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: budgets-principal-budget-spend-rows budgets-own-role-spend-across-principal-budgets
Issue-Shape-Id: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Key: budgets|DescribeBudget|2xx->2xx|$.Budget.BudgetLimit.Amount
Issue-Key: budgets|DescribeBudget|2xx->2xx|$.Budget.BudgetLimitDimensions
Issue-Key: budgets|DescribeBudget|2xx->2xx|$.Budget.CreatedAt
Issue-Key: budgets|DescribeBudget|2xx->2xx|$.Budget.FilterExpression
Issue-Key: budgets|DescribeBudget|2xx->2xx|$.Budget.HealthStatus.LastUpdatedTime
Issue-Key: budgets|DescribeBudget|2xx->2xx|$.Budget.LastUpdatedTime
Issue-Key: budgets|DescribeBudget|2xx->2xx|$.Budget.SpendSummary.LastUpdatedTime
Issue-Key: budgets|DescribeBudget|2xx->2xx|$.Budget.SpendSummary.PrincipalsWithSpend
Issue-Key: budgets|DescribeBudgetSpend|2xx->2xx|$.BudgetLimit.Amount
Issue-Key: budgets|DescribeBudgetSpend|2xx->2xx|$.LastUpdatedTime
Issue-Key: budgets|DescribeBudgetSpend|2xx->2xx|$.SpendByGroup
Issue-Key: budgets|DescribeBudgetSpend|2xx->2xx|$.BudgetLimitDimensions
Issue-Key: budgets|DescribeBudgetSpend|2xx->2xx|$.GroupDefinitions
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Trace-Services: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Commit: bcc04f465da6b910f7949164c85499e0c6c65b1f

# budgets Describe APIs omit modeled response members and misformat Amount and timestamps

> _Note: this issue was identified against the code base at commit `bcc04f465da6b910f7949164c85499e0c6c65b1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBudget

## Description
The budgets emulator serves DescribeBudget / DescribeBudgetSpend with HTTP 200 but a response body that does not match the AWS wire shape: modeled members are dropped entirely instead of being emitted, Spend.Amount is rendered without its decimal form, and timestamps are serialized as fractional epoch seconds. This issue bundles 4 causes; all four must be closed before submitting.

Cause 1 of 4: DescribeBudget drops FilterExpression, BudgetLimitDimensions, SpendSummary members, and emits fractional timestamps (fixture budgets-principal-budget-spend-rows, step task#2).
AWS: Smithy com.amazonaws.budgets#Budget declares FilterExpression (target Expression), BudgetLimitDimensions (list<BudgetLimitDimension>, length 0..1), SpendSummary (target SpendSummary, documented as "A read-only summary of the budget's spend for the current period. DescribeBudget and DescribeBudgets return this field for budgets that use the PublicOnDemandCost or EstimatedContractedCost metric"), LastUpdatedTime and HealthStatus. DescribeBudget's input member ShowFilterExpression (NullableBoolean) asks for the filter expression to be returned, so AWS echoes back the FilterExpression the budget was created with (the recording shows an And of two Dimensions clauses, i.e. the expression supplied at CreateBudget, round-tripped intact). The recording also shows the budget's BudgetLimitDimensions present as a list (empty for a budget with no per-dimension limit), SpendSummary carrying LastUpdatedTime and PrincipalsWithSpend, and every timestamp member (Budget.CreatedAt, Budget.LastUpdatedTime, Budget.HealthStatus.LastUpdatedTime) shaped as a whole-second epoch value — consistent with TimePeriod.Start/End, which the same corpus records as integers such as 1796083200.
Emulator: the response omits FilterExpression (null), omits BudgetLimitDimensions (null instead of []), omits SpendSummary.LastUpdatedTime and SpendSummary.PrincipalsWithSpend (null), returns Budget.BudgetLimit.Amount as "25" where AWS renders "25.0", and returns CreatedAt / LastUpdatedTime / HealthStatus.LastUpdatedTime as fractional epoch floats (a value with a microsecond fraction), which fails the recorded shape for those members.
Why: a client that created the budget with a FilterExpression and re-reads it with ShowFilterExpression sees no filter at all, so it concludes the filter was never applied and will re-apply or overwrite it; a client reading SpendSummary gets no freshness timestamp or principal count; and SDK/date parsers that expect whole epoch seconds either round or reject the fractional timestamp. Any client comparing the Amount string (budgets models Amount as a string, NumericValue with pattern ^([0-9]*\.)?[0-9]+$) against the value AWS returns mismatches on "25" vs "25.0".
Fix: DescribeBudget's serializer plus the budget state record — persist FilterExpression at CreateBudget/UpdateBudget and emit it when ShowFilterExpression is set, always emit list members as lists (empty list, never null), populate SpendSummary fully, and emit timestamp members as whole epoch seconds from one shared timestamp serializer.
Traces: budgets-principal-budget-spend-rows#task#2.

Cause 2 of 4: DescribeBudgetSpend omits LastUpdatedTime and SpendByGroup and misformats BudgetLimit.Amount (fixture budgets-own-role-spend-across-principal-budgets, step task#4).
AWS: Smithy DescribeBudgetSpend output declares BudgetLimit (Spend), BudgetLimitDimensions (list), GroupDefinitions (list), SpendByGroup (SpendGroupList, the paginated `items` member), TimePeriod and LastUpdatedTime (GenericTimestamp). The recording shows SpendByGroup present as an empty list when the request groups nothing, LastUpdatedTime present, and BudgetLimit.Amount rendered as "15.0".
Emulator: returns BudgetLimit.Amount "15", and omits LastUpdatedTime and SpendByGroup entirely (null rather than []).
Why: SpendByGroup is the operation's paginated items member, so a paginator that iterates it gets null and either throws or treats the page as absent rather than as an empty page; a client with no LastUpdatedTime cannot tell how stale the spend figure is.
Fix: the DescribeBudgetSpend handler/serializer — always emit SpendByGroup (empty list when there are no groups), populate LastUpdatedTime from the spend record, and render Spend.Amount through the same decimal formatter AWS uses.
Traces: budgets-own-role-spend-across-principal-budgets#task#4.

Cause 3 of 4: DescribeBudgetSpend omits GroupDefinitions, BudgetLimitDimensions and LastUpdatedTime and misformats Amount (fixture budgets-principal-budget-spend-rows, step task#3).
AWS: same model members as Cause 2. The recording shows GroupDefinitions and BudgetLimitDimensions present as empty lists, LastUpdatedTime present, and BudgetLimit.Amount "25.0".
Emulator: GroupDefinitions null, BudgetLimitDimensions null, LastUpdatedTime null, Amount "25".
Why: a client that echoes GroupDefinitions back (it is the request's GroupBy as accepted by the service) gets nothing to echo and cannot confirm which grouping the service actually applied.
Fix: same serializer as Cause 2 — reflect the accepted GroupBy back as GroupDefinitions and emit list members as lists.
Traces: budgets-principal-budget-spend-rows#task#3.

Cause 4 of 4: DescribeBudgetSpend omits BudgetLimitDimensions, LastUpdatedTime and SpendByGroup and misformats Amount (fixture budgets-principal-budget-spend-rows, step task#4).
AWS: same model members as Cause 2; the recording shows BudgetLimitDimensions [] , SpendByGroup [], LastUpdatedTime present, Amount "25.0".
Emulator: all three members null and Amount "25".
Why: identical client impact to Cause 2 — a null paginated items member and a missing freshness timestamp on the grouped-spend read path.
Fix: same serializer as Cause 2.
Traces: budgets-principal-budget-spend-rows#task#4.

No open issue covers these; the only open issues in the repo are a cloudwatch/ecr/ecs bundle and a cleanrooms ListPrivacyBudgets stub, neither of which touches the budgets service.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 106 steps, 99 passed, 7 mismatched).

budgets-principal-budget-spend-rows#task#2 DescribeBudget, status 200 vs expected 200:
  $.Budget.BudgetLimit.Amount: value_mismatch (expected '25.0', got '25')
  $.Budget.BudgetLimitDimensions: missing (expected [], got None)
  $.Budget.CreatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1797483986.004275)
  $.Budget.FilterExpression: missing (expected {'And': [{'Dimensions': {'Key': 'USAGE_TYPE_GROUP', 'Values': ['Bedrock: Inference Model (Token)']}}, {'Dimensions': {'Key': 'REGION', 'Values': ['us-west-2']}}]}, got None)
  $.Budget.HealthStatus.LastUpdatedTime: value_mismatch (expected '<shaped-not-asserted>', got 1797483986.004275)
  $.Budget.LastUpdatedTime: value_mismatch (expected '<shaped-not-asserted>', got 1797483986.004275)
  $.Budget.SpendSummary.LastUpdatedTime: missing (expected '<shaped-not-asserted>', got None)
  $.Budget.SpendSummary.PrincipalsWithSpend: missing (expected '<shaped-not-asserted>', got None)

budgets-own-role-spend-across-principal-budgets#task#4 DescribeBudgetSpend, status 200 vs 200:
  $.BudgetLimit.Amount: value_mismatch (expected '15.0', got '15')
  $.LastUpdatedTime: missing (expected '<shaped-not-asserted>', got None)
  $.SpendByGroup: missing (expected [], got None)

budgets-principal-budget-spend-rows#task#3 DescribeBudgetSpend, status 200 vs 200:
  $.GroupDefinitions: missing (expected [], got None)
  $.BudgetLimit.Amount: value_mismatch (expected '25.0', got '25')
  $.BudgetLimitDimensions: missing (expected [], got None)
  $.LastUpdatedTime: missing (expected '<shaped-not-asserted>', got None)

budgets-principal-budget-spend-rows#task#4 DescribeBudgetSpend, status 200 vs 200:
  $.BudgetLimit.Amount: value_mismatch (expected '25.0', got '25')
  $.BudgetLimitDimensions: missing (expected [], got None)
  $.LastUpdatedTime: missing (expected '<shaped-not-asserted>', got None)
  $.SpendByGroup: missing (expected [], got None)

The concrete epoch values and generated budget names above are per-run values that fill the template; the requirement is the member's presence and its whole-second epoch / decimal-string shape, not those literals.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Inspect fixture budgets-principal-budget-spend-rows step task#2 (DescribeBudget with ShowFilterExpression on a budget created with a FilterExpression and SpendAttributions) and steps task#3 / task#4 (DescribeBudgetSpend), and fixture budgets-own-role-spend-across-principal-budgets step task#4 (DescribeBudgetSpend).
4. Compare each 200 body against the recording: FilterExpression, BudgetLimitDimensions, GroupDefinitions, SpendByGroup, LastUpdatedTime and SpendSummary.{LastUpdatedTime,PrincipalsWithSpend} are absent, Spend.Amount is emitted without its decimal form, and timestamp members carry a sub-second fraction.
