Issue-Source: trace-sweep-divergence
Issue-Trace: savingsplans-queued-plan-delete-lifecycle
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: savingsplans-queued-plan-delete-lifecycle
Issue-Shape-Id: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Key: savingsplans|DescribeSavingsPlanRates|2xx->2xx|$.searchResults[*]
Issue-Finder-Service: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Trace-Services: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Commit: 2197e13f65f40666257da391d0b4bdd164ffd5d8

# savingsplans DescribeSavingsPlanRates serves an EC2 rate card whose rows diverge from the recorded catalog

> _Note: this issue was identified against the code base at commit `2197e13f65f40666257da391d0b4bdd164ffd5d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSavingsPlanRates

## Description
Cause 1 of 1: DescribeSavingsPlanRates answers 200 with a searchResults page whose rows are not the recorded rate card: 26 of the page's 32 positions carry a different (productDescription, operation, rate) triple than the recording has at that position.
  AWS: Smithy (com.amazonaws.savingsplans) DescribeSavingsPlanRates -> DescribeSavingsPlanRatesResponse.searchResults : SavingsPlanRateList of SavingsPlanRate {rate: Amount, currency: CurrencyCode, unit: SavingsPlanRateUnit, productType: SavingsPlanProductType, serviceCode: SavingsPlanRateServiceCode, usageType (pattern ^[a-zA-Z0-9_ \/.:-]+$), operation (pattern ^[a-zA-Z0-9_ \/.:-]*$), properties}; HTTP 200 on POST /DescribeSavingsPlanRates. The model fixes the SHAPE of a row but says nothing about which rows a plan's card contains, in what order, or at what price, so for the card's content this is recorded behavior only: the recording answers 200 with a specific EC2 rate card for the plan, and the row at a given position carries a specific platform (properties.productDescription), its usage-operation code (operation) and the rate that prices it. That recorded pairing - platform <-> usage-operation code <-> rate, at a stable position in the card - is the requirement; the individual decimal figures of this one recording are its values, not the rule.
  Emulator: answers 200, same row COUNT and same enum columns (currency USD, unit Hrs, productType EC2, serviceCode AmazonEC2, usageType BoxUsage:/UnusedBox:<instanceType>, tenancy shared), but the page's rows are paired differently. At position 3 the recording has productDescription 'Red Hat Enterprise Linux with HA and SQL Server Standard' / operation 'RunInstances:1014' / rate '0.61' on usageType UnusedBox:m5.large, while the emulator serves productDescription 'Red Hat BYOL Linux' / operation 'RunInstances:00g0' / rate '0.066'. At position 4 the recording has 'Windows with SQL Server Enterprise' / 'RunInstances:0102:box' / '0.066' on BoxUsage:m5.large, while the emulator serves 'Red Hat Enterprise Linux' / 'RunInstances:0010' / '0.087'. Positions 0, 1, 2, 6, 19 and 22 agree; positions 3,4,5,7,8,9,10-18,20,21,23-31 do not.
  Why: searchResults is a price list - a client joins a billing line item to a rate by (usageType, operation, productDescription) and then multiplies by the rate to attribute or forecast covered spend. When the card pairs a platform with another platform's usage-operation code and price, the join either finds no row for the line item it holds or finds one priced at the wrong platform's rate, so every derived figure (coverage, utilisation, savings) is wrong while the call looks successful at 200.
  Fix: the seeded rate catalog and the DescribeSavingsPlanRates projection over it in services/service-com-amazonaws-savingsplans-awssavingsplan - the platform catalog and the per-row price composition, not the handler's paging. Citations: src/state.rs:1421-1489 (EC2_PLATFORMS, the productDescription/operation/licence table), src/state.rs:1862-1867 (EC2_USAGE_TYPES, which fixes how the two usage types of one platform sit together), src/state.rs:1902-1939 (build_rate_line_items, which emits one row per platform x usage type and computes rate from vcpu + licence units), and src/ops/describe_savings_plan_rates.rs which serves the stored order.
  Traces: savingsplans-queued-plan-delete-lifecycle#task#8.

No existing open issue names savingsplans (a search of the open issues for "savingsplans" returns nothing), so this is net-new.

## Evidence
Replay of fixture savingsplans-queued-plan-delete-lifecycle, step task#8, operation DescribeSavingsPlanRates, verdict mismatch, expected_status 200 / actual_status 200 (trace set simparity-wire-aws-v1).

divergence_key: service=savingsplans|DescribeSavingsPlanRates|status=200->200|keys=$.searchResults[3],[4],[5],[7],[8],[9],[10],[11],[12],[13],[14],[15],[16],[17],[18],[20],[21],[23],[24],[25],[26],[27],[28],[29],[30],[31]

detail (first two positions, verbatim):
  $.searchResults[3]: expected {'currency': 'USD', 'operation': 'RunInstances:1014', 'productType': 'EC2', 'properties': [{'name': 'tenancy', 'value': 'shared'}, {'name': 'instanceType', 'value': 'm5.large'}, {'name': 'region', 'value': 'us-east-1'}, {'name': 'productDescription', 'value': 'Red Hat Enterprise Linux with HA and SQL Server Standard'}], 'rate': '0.61', 'serviceCode': 'AmazonEC2', 'unit': 'Hrs', 'usageType': 'UnusedBox:m5.large'}
    got {'rate': '0.066', ... 'usageType': 'UnusedBox:m5.large', 'operation': 'RunInstances:00g0', 'properties': [... {'name': 'productDescription', 'value': 'Red Hat BYOL Linux'}]}
  $.searchResults[4]: expected {... 'operation': 'RunInstances:0102:box', 'rate': '0.066', 'usageType': 'BoxUsage:m5.large', 'properties': [... {'name': 'productDescription', 'value': 'Windows with SQL Server Enterprise'}]}
    got {'rate': '0.087', ... 'usageType': 'BoxUsage:m5.large', 'operation': 'RunInstances:0010', 'properties': [... {'name': 'productDescription', 'value': 'Red Hat Enterprise Linux'}]}

The row count, the enum columns and the property NAMES agree; what diverges is which platform/usage-operation/rate triple sits at a position.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus (trace set simparity-wire-aws-v1).
2. Fixture savingsplans-queued-plan-delete-lifecycle, step task#8: POST /DescribeSavingsPlanRates for the fixture's plan id -> HTTP 200.
3. Compare searchResults element by element with the recorded response: positions 0,1,2,6,19,22 match; positions 3,4,5,7-18,20,21,23-31 carry a different productDescription / operation / rate triple (e.g. position 3 serves 'Red Hat BYOL Linux' / 'RunInstances:00g0' / '0.066' where the recording has 'Red Hat Enterprise Linux with HA and SQL Server Standard' / 'RunInstances:1014' / '0.61').
