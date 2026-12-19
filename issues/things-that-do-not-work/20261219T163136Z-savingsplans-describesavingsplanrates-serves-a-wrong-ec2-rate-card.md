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
Issue-Commit: 30761eab92fabab3e307731e777817cda2f3d588

# savingsplans DescribeSavingsPlanRates serves a wrong EC2 rate card (operations, product descriptions and rates do not match)

> _Note: this issue was identified against the code base at commit `30761eab92fabab3e307731e777817cda2f3d588`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSavingsPlanRates

## Description
One cause.

Cause 1 of 1: DescribeSavingsPlanRates answers 200 with a `searchResults` rate card whose per-rate (operation, productDescription, rate) triples are not the rate card AWS serves for the plan's product type, so 26 of the 32 expected SavingsPlanRate entries are absent from the response.

AWS: DescribeSavingsPlanRates answers 200 with `savingsPlanId` and `searchResults` (SavingsPlanRateList). Smithy: DescribeSavingsPlanRates input savingsPlanId -> SavingsPlanId (required), filters -> SavingsPlanRateFilterList, maxResults -> MaxResults @range 1..1000; output searchResults -> SavingsPlanRateList; errors InternalServerException (500), ResourceNotFoundException (404), ValidationException (400); http POST /DescribeSavingsPlanRates, success code 200. Each SavingsPlanRate carries rate (Amount), currency (CurrencyCode), unit (SavingsPlanRateUnit enum), productType (SavingsPlanProductType enum), serviceCode (SavingsPlanRateServiceCode enum), usageType (SavingsPlanRateUsageType @pattern ^[a-zA-Z0-9_ \/.:-]+$) and operation (SavingsPlanRateOperation @pattern ^[a-zA-Z0-9_ \/.:-]*$), plus properties -> SavingsPlanRatePropertyList whose names come from SavingsPlanRatePropertyKey (region, instanceType, instanceFamily, productDescription, tenancy). The model does not enumerate which rate rows a Compute Savings Plan exposes, so for the rate-card CONTENT this is recorded behavior only: the recording shows that for one (instanceType, region, tenancy) combination the plan exposes one rate row per billable EC2 platform/usage-type combination, where the row's `operation` is the EC2 billing operation code that encodes that platform (e.g. a `RunInstances:<code>` form, with the `:box`-suffixed variant where AWS emits one), `properties.productDescription` is the platform name AWS bills under (e.g. "Red Hat Enterprise Linux with HA and SQL Server Standard", "Windows with SQL Server Enterprise", "Red Hat Enterprise Linux"), and `rate` is that platform's discounted hourly amount. The operation code, the productDescription and the rate of a given row are a consistent triple: the code identifies the platform the description names and the rate is that platform's price.

Emulator: answers 200 with a `searchResults` list of the right general shape, but its rows pair the wrong operation code, productDescription and rate together, so the expected rows are not present anywhere in the list. The replayed step reports `$.searchResults[3]`, `[4]`, `[5]`, `[7]`, `[8]`, `[9]`, `[10]`-`[18]`, `[20]`, `[21]`, `[23]`-`[31]` as missing (26 of 32 rows); only indices 0, 1, 2, 6, 19 and 22 match. Concretely, at index 3 the expected row is {operation 'RunInstances:1014', productDescription 'Red Hat Enterprise Linux with HA and SQL Server Standard', rate '0.61', usageType 'UnusedBox:m5.large'} and the emulator serves {operation 'RunInstances:00g0', productDescription 'Red Hat BYOL Linux', rate '0.066'}; at index 4 the expected row is {operation 'RunInstances:0102:box', productDescription 'Windows with SQL Server Enterprise', rate '0.066', usageType 'BoxUsage:m5.large'} and the emulator serves {operation 'RunInstances:0010', productDescription 'Red Hat Enterprise Linux', rate '0.087'}. The emitted codes are not AWS billing operation codes at all in places: 'RunInstances:00g0' contains a non-hex character, where every recorded AWS code in this card is of the `RunInstances:<4 hex digits>` / `RunInstances:<4 hex digits>:box` form. The invariant fields of the card (currency USD, unit Hrs, productType EC2, serviceCode AmazonEC2, usageType, and the region/instanceType/tenancy properties) are correct; what diverges is the platform identity and price of each row. Hypothesis: the rate card is synthesized per request from a generator (pseudo-random code/description/rate selection, rather than a fixed table keyed by platform), which is also why the mismatch is spread across most indices instead of being a pure re-ordering.

Why: DescribeSavingsPlanRates is the surface a client uses to learn what a purchased plan actually covers and at what price. A client that joins these rows by `operation` to its EC2 usage records (cost-allocation tooling, savings-plan utilisation and coverage reports, any purchase-sizing calculator) matches on operation codes that do not exist in AWS billing data, and where it does match it reads the price of a different platform. Downstream cost figures are wrong rather than merely incomplete, and a code like 'RunInstances:00g0' is not a value any real AWS consumer can resolve.

Fix: the DescribeSavingsPlanRates rate-card source for EC2 Compute plans — the table/seed that produces each SavingsPlanRate row and the handler that assembles `searchResults` from it. The row's `operation`, its `properties.productDescription` and its `rate` must be emitted as one fixed, consistent triple per billable platform (derived from a static platform table, not generated per request), with the row's usageType (`BoxUsage:<instanceType>` vs `UnusedBox:<instanceType>`) and the `:box` operation-code suffix kept consistent with that platform. The currency/unit/productType/serviceCode/properties handling already matches and does not need changing.

Traces: savingsplans-queued-plan-delete-lifecycle#task#8 (representative; affected_count 1).

Not covered by the one open savingsplans issue, 20261218T010704Z-savingsplans-tag-set-is-not-reflected-by-listtagsforresource.md, which is about the plan's tag map on ListTagsForResource/DescribeSavingsPlans and carries no DescribeSavingsPlanRates replay key (this cluster's owned_by is empty).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 6 fixtures, 27 steps, 23 passed, 4 mismatched, 0 errored, 0 blocked, score 85.2%, emulator_up true, bootstrap_signal false, divergence_count 3.

Cluster: service savingsplans, operation DescribeSavingsPlanRates, fixture savingsplans-queued-plan-delete-lifecycle, step task#8, verdict mismatch, expected_status 200 / actual_status 200, stub_path empty, owned_by empty, affected_count 1.

divergence_key: savingsplans|DescribeSavingsPlanRates|status=200->200|keys=$.searchResults[10],$.searchResults[11],$.searchResults[12],$.searchResults[13],$.searchResults[14],$.searchResults[15],$.searchResults[16],$.searchResults[17],$.searchResults[18],$.searchResults[20],$.searchResults[21],$.searchResults[23],$.searchResults[24],$.searchResults[25],$.searchResults[26],$.searchResults[27],$.searchResults[28],$.searchResults[29],$.searchResults[30],$.searchResults[31],$.searchResults[3],$.searchResults[4],$.searchResults[5],$.searchResults[7],$.searchResults[8],$.searchResults[9]

Status / error code: the step answers the modelled success status 200 on both sides, so no status or error-code divergence is claimed; there is no error message involved. The divergence is entirely in the body's searchResults rows.

detail (first rows):
  $.searchResults[3]: missing
    expected {'currency': 'USD', 'operation': 'RunInstances:1014', 'productType': 'EC2', 'properties': [{'name': 'tenancy', 'value': 'shared'}, {'name': 'instanceType', 'value': 'm5.large'}, {'name': 'region', 'value': 'us-east-1'}, {'name': 'productDescription', 'value': 'Red Hat Enterprise Linux with HA and SQL Server Standard'}], 'rate': '0.61', 'serviceCode': 'AmazonEC2', 'unit': 'Hrs', 'usageType': 'UnusedBox:m5.large'}
    got      {'rate': '0.066', 'currency': 'USD', 'unit': 'Hrs', 'productType': 'EC2', 'serviceCode': 'AmazonEC2', 'usageType': 'UnusedBox:m5.large', 'operation': 'RunInstances:00g0', 'properties': [{'name': 'tenancy', 'value': 'shared'}, {'name': 'instanceType', 'value': 'm5.large'}, {'name': 'region', 'value': 'us-east-1'}, {'name': 'productDescription', 'value': 'Red Hat BYOL Linux'}]}
  $.searchResults[4]: missing
    expected {'currency': 'USD', 'operation': 'RunInstances:0102:box', 'productType': 'EC2', 'properties': [... {'name': 'productDescription', 'value': 'Windows with SQL Server Enterprise'}], 'rate': '0.066', 'serviceCode': 'AmazonEC2', 'unit': 'Hrs', 'usageType': 'BoxUsage:m5.large'}
    got      {'rate': '0.087', ... 'usageType': 'BoxUsage:m5.large', 'operation': 'RunInstances:0010', 'properties': [... {'name': 'productDescription', 'value': 'Red Hat Enterprise Linux'}]}
  $.searchResults[5]: missing
    expected {'operation': 'RunInstances:0010', 'properties': [... {'name': 'productDescription', 'value': 'Red Hat Enterprise Linux'}], ...}

Matching rows: indices 0, 1, 2, 6, 19, 22. Diverging rows: the 26 indices listed in divergence_key.

The specific instance type (m5.large), region (us-east-1), tenancy (shared) and the individual numeric rates above are the recorded request/state values filling the template; the requirement is that a row's operation code, productDescription and rate form one consistent platform triple drawn from a fixed card, not those literal numbers.

## Steps to Reproduce
1. git clone the emulator repository and boot the emulator built from that checkout.
2. Replay fixture savingsplans-queued-plan-delete-lifecycle from trace set simparity-wire-aws-v1.
3. The fixture purchases a Compute Savings Plan and then calls DescribeSavingsPlanRates for it at step task#8.
4. Step task#8 answers 200, but 26 of the 32 expected SavingsPlanRate rows are absent from searchResults: the emulator's rows pair an operation code with the wrong productDescription and rate (e.g. 'RunInstances:00g0' + 'Red Hat BYOL Linux' + '0.066' where the card should carry 'RunInstances:1014' + 'Red Hat Enterprise Linux with HA and SQL Server Standard' + '0.61' for usageType 'UnusedBox:m5.large').
5. Equivalent by hand: CreateSavingsPlan for a Compute plan, then POST /DescribeSavingsPlanRates with {"savingsPlanId": "<id>"} and inspect searchResults — the operation codes are not all of the AWS `RunInstances:<hex>`/`RunInstances:<hex>:box` form, and the productDescription/rate attached to each code does not match the platform that code identifies.
