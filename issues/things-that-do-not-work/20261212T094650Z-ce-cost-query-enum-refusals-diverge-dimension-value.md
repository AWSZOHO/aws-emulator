Issue-Source: trace-sweep-divergence
Issue-Trace: cost-explorer-cost-and-usage-with-resources-validation
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-explorer-cost-and-usage-with-resources-validation cost-explorer-get-cost-and-usage-granularity-bucketing
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|GetCostAndUsageWithResources|4xx->4xx|$.message
Issue-Key: ce|GetCostAndUsage|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Trace-Services: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Commit: 562468ab965be91896a6ef9a9c570e5b8ffe0838

# ce cost-query enum refusals diverge: Dimension value set incomplete and Granularity uses the generic constraint message

> _Note: this issue was identified against the code base at commit `562468ab965be91896a6ef9a9c570e5b8ffe0838`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCostAndUsageWithResources

## Description
The ValidationException the ce crate serves when a cost-query request carries an unacceptable enum value does not match AWS. Two distinct, net-new causes: the accepted value set the emulator validates filter.dimensions.key against is missing eight Dimension values AWS accepts, and GetCostAndUsage's Granularity refusal is rendered with the generic Smithy-constraint template where AWS sends a short service-specific sentence. In both causes the HTTP status (400) and the error code (ValidationException) already match; the message text diverges. This issue bundles 2 causes.

Note on an adjacent open issue: 20261209T104329Z-ce-validationexception-messages-render-enum-value-sets-and.md covers the ORDER in which the bracketed enum value set is rendered for other operations. It does not cover either cause here: cause 1 is about which members are in the set at all (so about which Dimension keys this service accepts), and cause 2 is about a refusal AWS does not phrase with the constraint template at all. Neither cause is closed by fixing the renderer's ordering.

Cause 1 of 2: GetCostAndUsageWithResources, member filter.dimensions.key — the Dimension value set the service validates against is missing eight values.
AWS: recorded behavior only for the error shape (the CE Smithy model declares no ValidationException shape; the operation's modeled errors are BillExpirationException, BillingViewHealthStatusException, DataUnavailableException, InvalidNextTokenException, LimitExceededException, RequestChangedException, ResourceNotFoundException, so this refusal is the protocol-level constraint error). 400, __type "ValidationException", message "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [<the Dimension values the service accepts>]". Fixed text: the "N validation error(s) detected: Value ... at ... failed to satisfy constraint: Member must satisfy enum value set: [...]" template; variable parts: the rejected value and the member path, both taken from the request. The bracketed set is a constant of the service's Dimension enum, not a request value. The recorded set contains 47 values, including CAPACITY_RESERVATION_STATUS, CAPACITY_RESERVATION_TYPE, COST_CATEGORY_NAME, RESERVATION_MODIFIED, SUBSCRIPTION_END_DATE_TIME_AFTER, SUBSCRIPTION_END_DATE_TIME_BEFORE, TAG_KEY and USAGE_CONSOLIDATION_ACCOUNT.
Emulator: answers 400 ValidationException with the same template but a bracketed set of only 39 values — exactly the members of Smithy enum com.amazonaws.costexplorer#Dimension in declaration order (AZ, INSTANCE_TYPE, LINKED_ACCOUNT, ... IDENTITY_CENTER_GROUP) — omitting the eight values listed above.
Why: the set the message prints is the set the validation layer accepts, so a client that filters or groups by one of those eight Dimension keys (for example COST_CATEGORY_NAME or TAG_KEY, both ordinary Cost Explorer filter keys) has a request AWS serves refused as an out-of-range enum value, and a client matching AWS's refusal text for a genuinely bad key gets a different body. Hypothesis: the crate derives the acceptable set from the bundled Smithy enum, which is behind the service's current Dimension list, rather than from the service's own list.
Fix: the ce request-validation layer for the Expression/DimensionValues key member (and the Dimension value set it renders into the constraint message) — it must carry the service's full Dimension value set, not only the bundled model's members.
Traces: cost-explorer-cost-and-usage-with-resources-validation#task#6.

Cause 2 of 2: GetCostAndUsage, member Granularity — AWS refuses an unsupported granularity with its own sentence, not the constraint template.
AWS: recorded behavior only (Smithy: GetCostAndUsage.Granularity is required and targets enum com.amazonaws.costexplorer#Granularity with values DAILY, MONTHLY, HOURLY). 400, __type "ValidationException", message "Granularity can only be MONTHLY, DAILY or HOURLY" — the whole sentence is fixed text for this error class: it names neither the rejected value nor a member path, so nothing in it comes from the request or from state.
Emulator: answers 400 ValidationException with the generic constraint message "1 validation error detected: Value '<value>' at 'granularity' failed to satisfy constraint: Member must satisfy enum value set: [MONTHLY, HOURLY, DAILY]" — i.e. it routes this refusal through the generic enum-constraint renderer instead of GetCostAndUsage's own granularity check.
Why: a client that matches or displays AWS's granularity refusal sees an unrelated sentence, and a caller cannot distinguish the service's granularity rule from a protocol-level constraint failure.
Fix: GetCostAndUsage's own request validation — the granularity check must run ahead of the generic enum-constraint validation for this member and emit the service's fixed sentence.
Traces: cost-explorer-get-cost-and-usage-granularity-bucketing#task#3.

## Evidence
Cause 1 — fixture cost-explorer-cost-and-usage-with-resources-validation step task#6, GetCostAndUsageWithResources with filter.dimensions.key = an unknown key. Status 400 expected and 400 actual; $.__type matches. $.message value_mismatch: expected the "Member must satisfy enum value set: [...]" clause with a 47-value set containing TENANCY, LEGAL_ENTITY_NAME, AGREEMENT_END_DATE_TIME_AFTER, ..., SUBSCRIPTION_END_DATE_TIME_BEFORE, CAPACITY_RESERVATION_STATUS, CAPACITY_RESERVATION_TYPE, SUBSCRIPTION_END_DATE_TIME_AFTER, COST_CATEGORY_NAME, TAG_KEY, USAGE_CONSOLIDATION_ACCOUNT, RESERVATION_MODIFIED, CACHE_ENGINE; actual carried only the 39 members of Smithy enum Dimension (AZ, INSTANCE_TYPE, LINKED_ACCOUNT, PAYER_ACCOUNT, LINKED_ACCOUNT_NAME, OPERATION, PURCHASE_TYPE, REGION, SERVICE, SERVICE_CODE, USAGE_TYPE, USAGE_TYPE_GROUP, RECORD_TYPE, OPERATING_SYSTEM, TENANCY, SCOPE, PLATFORM, SUBSCRIPTION_ID, LEGAL_ENTITY_NAME, DEPLOYMENT_OPTION, DATABASE_ENGINE, CACHE_ENGINE, INSTANCE_TYPE_FAMILY, BILLING_ENTITY, RESERVATION_ID, RESOURCE_ID, RIGHTSIZING_TYPE, SAVINGS_PLANS_TYPE, SAVINGS_PLAN_ARN, PAYMENT_OPTION, AGREEMENT_END_DATE_TIME_AFTER, AGREEMENT_END_DATE_TIME_BEFORE, INVOICING_ENTITY, ANOMALY_TOTAL_IMPACT_ABSOLUTE, ANOMALY_TOTAL_IMPACT_PERCENTAGE, PRODUCT_ATTRIBUTE, IDENTITY_CENTER_USER, IAM_PRINCIPAL, IDENTITY_CENTER_GROUP). The eight absent values are the requirement; the particular rejected key in the recording is not.

Cause 2 — fixture cost-explorer-get-cost-and-usage-granularity-bucketing step task#3, GetCostAndUsage with an unsupported Granularity. Status 400 expected and 400 actual. $.message value_mismatch: expected "Granularity can only be MONTHLY, DAILY or HOURLY"; actual "1 validation error detected: Value 'WEEKLY' at 'granularity' failed to satisfy constraint: Member must satisfy enum value set: [MONTHLY, HOURLY, DAILY]". The expected sentence is entirely fixed text; 'WEEKLY' in the actual message is the recorded run's input, not part of any template.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture cost-explorer-cost-and-usage-with-resources-validation step task#6 (POST / with X-Amz-Target AWSInsightsIndexService.GetCostAndUsageWithResources and a Filter whose Dimensions.Key is not an accepted dimension). Compare $.message with the recording: the bracketed value set is short by eight Dimension values. Then send the same operation with Dimensions.Key = COST_CATEGORY_NAME (a key AWS accepts) and observe it refused as an out-of-range enum value.
3. Cause 2: replay fixture cost-explorer-get-cost-and-usage-granularity-bucketing step task#3 (POST / with X-Amz-Target AWSInsightsIndexService.GetCostAndUsage and a Granularity outside MONTHLY/DAILY/HOURLY). Compare $.message with the recording: the generic constraint template is served instead of "Granularity can only be MONTHLY, DAILY or HOURLY".
4. Both steps must pass before this issue is closed.
