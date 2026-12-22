Issue-Source: trace-sweep-divergence
Issue-Trace: cost-explorer-get-savings-plans-utilization-details-refusals
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-explorer-get-savings-plans-utilization-details-refusals cost-explorer-get-usage-forecast-period-and-metric-refusals
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|GetSavingsPlansUtilizationDetails|4xx->4xx|$.message
Issue-Key: ce|GetUsageForecast|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Trace-Services: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Commit: 9769e7dc541502f973e8ebf07cfc5283b7fd807c

# ce enum validation messages render the wrong enum value set in ValidationException text

> _Note: this issue was identified against the code base at commit `9769e7dc541502f973e8ebf07cfc5283b7fd807c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSavingsPlansUtilizationDetails

## Description
Cost Explorer rejects an out-of-set enum member with a sigv4 400 ValidationException whose message embeds the enum's accepted value set. The emulator produces the right status and error type, but renders that embedded value set wrongly: it emits the members in the order the Smithy model happens to declare them rather than the order AWS enumerates them in, and for GetUsageForecast it enumerates an enum set that is missing four members AWS accepts. The message text is part of the contract for this error class, so both responses diverge. This bundle has 2 causes; both must be closed.

Cause 1 of 2: GetSavingsPlansUtilizationDetails rejects an unknown DataType member with the accepted SavingsPlansDataType set in the wrong order.
AWS: Smithy: GetSavingsPlansUtilizationDetails.DataType targets SavingsPlansDataTypes (list of enum SavingsPlansDataType, values ATTRIBUTES, UTILIZATION, AMORTIZED_COMMITMENT, SAVINGS). The recorded response is HTTP 400 with the message "1 validation error detected: Value '[<supplied members>]' at 'dataType' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [UTILIZATION, ATTRIBUTES, SAVINGS, AMORTIZED_COMMITMENT]]". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [", "]]". Variable from the request: the bracketed list of supplied member values and the member path (here dataType). The enum value set itself is fixed for the member and AWS emits it in the order UTILIZATION, ATTRIBUTES, SAVINGS, AMORTIZED_COMMITMENT -- recorded behavior only for the ordering, since the model carries no ordering trait.
Emulator: same 400 and same template, but the value set is emitted as [ATTRIBUTES, UTILIZATION, AMORTIZED_COMMITMENT, SAVINGS] -- the model's declaration order instead of AWS's.
Why: a client that parses or asserts on the validation message (SDK test suites, contract tests, error-message-driven remediation that extracts the list of permitted values) sees a different accepted-value list than AWS returns, so byte- or set-order-sensitive comparisons fail against the emulator even though the request was rejected for the right reason.
Fix: the GetSavingsPlansUtilizationDetails input validation path for the DataType member -- the enum-value-set rendering used to build the ValidationException message must emit the service's documented ordering for SavingsPlansDataType rather than iterating the model's declared member order.
Traces: cost-explorer-get-savings-plans-utilization-details-refusals#task#5.

Cause 2 of 2: GetUsageForecast rejects an unknown Metric with an enum value set that is both reordered and missing four accepted members.
AWS: Smithy: GetUsageForecast.Metric is a required enum Metric; the on-disk model lists 13 values (BLENDED_COST, UNBLENDED_COST, AMORTIZED_COST, NET_UNBLENDED_COST, NET_AMORTIZED_COST, USAGE_QUANTITY, NORMALIZED_USAGE_AMOUNT, LIST_COST, CONTRACTED_COST, BILLED_COST, PUBLIC_EQUIVALENT_BILLED_COST, PUBLIC_ON_DEMAND_COST, ESTIMATED_CONTRACTED_COST). The recorded response is HTTP 400 with "1 validation error detected: Value '<supplied metric>' at 'metric' failed to satisfy constraint: Member must satisfy enum value set: [ESTIMATED_SAVINGS_AMOUNT, PUBLIC_EQUIVALENT_EFFECTIVE_COST, EFFECTIVE_COST, BILLED_COST, PUBLIC_EQUIVALENT_BILLED_COST, USAGE_QUANTITY, LIST_COST, UNBLENDED_COST, PUBLIC_ON_DEMAND_COST, NET_UNBLENDED_COST, AMORTIZED_COST, ESTIMATED_CONTRACTED_COST, NET_AMORTIZED_COST, CONTRACTED_COST, BLENDED_COST, RECOMMENDED_COMMITMENT_AMOUNT, NORMALIZED_USAGE_AMOUNT]". Note this error class uses the single-level "Member must satisfy enum value set:" wording (no nested "Member must satisfy constraint:" wrapper) because metric is a scalar member, not a list member. Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]". Variable from the request: the rejected metric value and the member path (metric). The accepted set is fixed for the member, and the recording shows the live service accepts four members the checked-in model does not carry: ESTIMATED_SAVINGS_AMOUNT, PUBLIC_EQUIVALENT_EFFECTIVE_COST, EFFECTIVE_COST and RECOMMENDED_COMMITMENT_AMOUNT -- recorded behavior only for those four and for the ordering.
Emulator: same 400 and same template, but the set is emitted as [BILLED_COST, PUBLIC_EQUIVALENT_BILLED_COST, USAGE_QUANTITY, LIST_COST, UNBLENDED_COST, PUBLIC_ON_DEMAND_COST, NET_UNBLENDED_COST, AMORTIZED_COST, ESTIMATED_CONTRACTED_COST, NET_AMORTIZED_COST, CONTRACTED_COST, BLENDED_COST, NORMALIZED_USAGE_AMOUNT] -- 13 members in a different order and without the four above.
Why: beyond the message mismatch, the narrower set is the emulator's actual acceptance set, so a client that legitimately forecasts on EFFECTIVE_COST, ESTIMATED_SAVINGS_AMOUNT, PUBLIC_EQUIVALENT_EFFECTIVE_COST or RECOMMENDED_COMMITMENT_AMOUNT is refused by the emulator on a request AWS accepts -- a false rejection, not just different prose.
Fix: the GetUsageForecast Metric validation and its enum-value-set rendering -- the accepted Metric set must be widened to the members the service accepts and emitted in the service's ordering.
Traces: cost-explorer-get-usage-forecast-period-and-metric-refusals#task#3.

Neither cause is covered by an open issue: the two open ce issues (20261216T225010Z-ce-getcostcategories-accepts-a-nonzero-maxresults-without-sortby.md and 20261213T131213Z-ce-getcostcategories-rejects-an-unissued-nextpagetoken-with-emulator.md) are GetCostCategories pagination/MaxResults findings and own their own replay keys.

## Evidence
Cause 1 -- fixture cost-explorer-get-savings-plans-utilization-details-refusals, step task#5, GetSavingsPlansUtilizationDetails. Status matched (400 expected, 400 actual). $.message value_mismatch:
  expected: "1 validation error detected: Value '[NOT_A_DATA_TYPE]' at 'dataType' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [UTILIZATION, ATTRIBUTES, SAVINGS, AMORTIZED_COMMITMENT]]"
  actual:   "1 validation error detected: Value '[NOT_A_DATA_TYPE]' at 'dataType' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [ATTRIBUTES, UTILIZATION, AMORTIZED_COMMITMENT, SAVINGS]]"
The only difference is the ordering of the four-member enum value set. (NOT_A_DATA_TYPE is this recording's request value filling the template, not a requirement.)

Cause 2 -- fixture cost-explorer-get-usage-forecast-period-and-metric-refusals, step task#3, GetUsageForecast. Status matched (400 expected, 400 actual). $.message value_mismatch:
  expected: "1 validation error detected: Value 'NOT_A_METRIC' at 'metric' failed to satisfy constraint: Member must satisfy enum value set: [ESTIMATED_SAVINGS_AMOUNT, PUBLIC_EQUIVALENT_EFFECTIVE_COST, EFFECTIVE_COST, BILLED_COST, PUBLIC_EQUIVALENT_BILLED_COST, USAGE_QUANTITY, LIST_COST, UNBLENDED_COST, PUBLIC_ON_DEMAND_COST, NET_UNBLENDED_COST, AMORTIZED_COST, ESTIMATED_CONTRACTED_COST, NET_AMORTIZED_COST, CONTRACTED_COST, BLENDED_COST, RECOMMENDED_COMMITMENT_AMOUNT, NORMALIZED_USAGE_AMOUNT]"
  actual:   "1 validation error detected: Value 'NOT_A_METRIC' at 'metric' failed to satisfy constraint: Member must satisfy enum value set: [BILLED_COST, PUBLIC_EQUIVALENT_BILLED_COST, USAGE_QUANTITY, LIST_COST, UNBLENDED_COST, PUBLIC_ON_DEMAND_COST, NET_UNBLENDED_COST, AMORTIZED_COST, ESTIMATED_CONTRACTED_COST, NET_AMORTIZED_COST, CONTRACTED_COST, BLENDED_COST, NORMALIZED_USAGE_AMOUNT]"
Differences: ordering, plus four members absent from the emulator's set (ESTIMATED_SAVINGS_AMOUNT, PUBLIC_EQUIVALENT_EFFECTIVE_COST, EFFECTIVE_COST, RECOMMENDED_COMMITMENT_AMOUNT). (NOT_A_METRIC is this recording's request value.)

Model evidence: smithy_query shape SavingsPlansDataType values = [ATTRIBUTES, UTILIZATION, AMORTIZED_COMMITMENT, SAVINGS] -- exactly the emulator's emitted order, confirming the emulator iterates model declaration order. smithy_query shape Metric values = the 13 members the emulator emits, confirming the four extra members AWS accepts are absent from both the model and the emulator.

## Steps to Reproduce
Cause 1: replay fixture cost-explorer-get-savings-plans-utilization-details-refusals, step task#5 -- POST to the Cost Explorer endpoint with X-Amz-Target AWSInsightsIndexService.GetSavingsPlansUtilizationDetails and a body supplying a required TimePeriod plus DataType containing one member that is not in the SavingsPlansDataType enum. Observe HTTP 400 with __type ValidationException and compare $.message's enum value set against the recorded AWS ordering (UTILIZATION, ATTRIBUTES, SAVINGS, AMORTIZED_COMMITMENT).

Cause 2: replay fixture cost-explorer-get-usage-forecast-period-and-metric-refusals, step task#3 -- POST with X-Amz-Target AWSInsightsIndexService.GetUsageForecast and a body supplying a valid TimePeriod and Granularity plus a Metric value outside the enum. Observe HTTP 400 and compare $.message's enum value set against the recorded 17-member AWS set. Then send the same operation with Metric=EFFECTIVE_COST (a member AWS accepts) and observe the emulator refuses it as well.
