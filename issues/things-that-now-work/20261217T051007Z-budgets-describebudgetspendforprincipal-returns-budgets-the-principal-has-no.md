Issue-Source: trace-sweep-divergence
Issue-Trace: budgets-own-role-spend-across-principal-budgets
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: budgets-own-role-spend-across-principal-budgets
Issue-Shape-Id: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Key: budgets|DescribeBudgetSpendForPrincipal|2xx->2xx|$.SpendByBudget[*]
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Trace-Services: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Commit: bcc04f465da6b910f7949164c85499e0c6c65b1f

# budgets DescribeBudgetSpendForPrincipal returns budgets the principal has no spend in

> _Note: this issue was identified against the code base at commit `bcc04f465da6b910f7949164c85499e0c6c65b1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBudgetSpendForPrincipal

## Description
This issue carries 1 cause.

Cause 1 of 1: DescribeBudgetSpendForPrincipal over-reports SpendByBudget (fixture budgets-own-role-spend-across-principal-budgets, step task#3).
AWS: Smithy DescribeBudgetSpendForPrincipal returns a required SpendByBudget (PerBudgetSpendItemList), each element a com.amazonaws.budgets#PerBudgetSpendItem documented as "A principal's spend in one budget for that budget's current period", carrying LastUsageTime ("The time of the principal's most recent usage that counts toward the budget") and Keys ("The values of the budget's BudgetLimitDimensions ... For a budget with a limit for each principal, this is the ID of the principal"). Recorded behavior only: for the principal queried at this step the service returns SpendByBudget as an empty list — the per-principal budget in the account produces no row at all. Hypothesis: AWS includes a per-budget row only once the principal has spend/usage attributed to it in the budget's current period, so a principal with nothing attributed yields no element rather than a zero-spend element.
Emulator: returns HTTP 200 with one SpendByBudget element for the per-principal budget, with Spend.Amount "0", LimitStatus "WITHIN_LIMIT", BudgetLimitDimensions [{Type: DIMENSION, Key: IAM_PRINCIPAL}] and Keys set to the queried role ARN — i.e. it synthesizes a zero-spend row for every budget whose dimension could match the principal instead of only those with attributed spend.
Why: a client that lists a principal's budget spend to decide whether the principal is tracked/throttled sees budgets it has no spend in, so counts of "budgets this principal consumes" and any zero-vs-absent logic are wrong, and paginating SpendByBudget yields phantom pages of rows AWS never returns.
Fix: the DescribeBudgetSpendForPrincipal handler's selection over budget/spend state — emit a PerBudgetSpendItem only for budgets with spend attributed to the requested principal in the current period, rather than fabricating a zero row per candidate budget.
Traces: budgets-own-role-spend-across-principal-budgets#task#3.

No open issue covers this; the repo's open issues concern cloudwatch/ecr/ecs and a cleanrooms stub. The recorded budget name, role ARN and epoch bounds are per-run values; the requirement is that a principal with no attributed spend produces no row.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 106 steps, 99 passed, 7 mismatched).

budgets-own-role-spend-across-principal-budgets#task#3 DescribeBudgetSpendForPrincipal, status 200 vs expected 200:
  $.SpendByBudget[0]: extra (expected None, got {'BudgetName': 'sim2real-probe-budgets-perrole-00b18f30', 'BudgetLimit': {'Amount': '15', 'Unit': 'USD'}, 'TimePeriod': {'Start': 1796083200, 'End': 1798761600}, 'Spend': {'Amount': '0', 'Unit': 'USD'}, 'LimitStatus': 'WITHIN_LIMIT', 'BudgetLimitDimensions': [{'Type': 'DIMENSION', 'Key': 'IAM_PRINCIPAL'}], 'Keys': ['arn:aws:iam::000000000000:role/sim2real-probe-budgets-spender-8199aa66']})

Expected: SpendByBudget with no element at index 0 (empty list). Actual: one fabricated zero-spend row.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture budgets-own-role-spend-across-principal-budgets, step task#3: after creating a per-principal (IAM_PRINCIPAL dimension) budget, call DescribeBudgetSpendForPrincipal for a role with no attributed spend.
4. The recording returns SpendByBudget: []; the emulator returns one PerBudgetSpendItem with Spend.Amount "0" and Keys = the queried role ARN.
