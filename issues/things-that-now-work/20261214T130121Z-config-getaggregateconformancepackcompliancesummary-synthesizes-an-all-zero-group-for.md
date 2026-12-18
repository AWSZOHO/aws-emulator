Issue-Source: trace-sweep-divergence
Issue-Trace: aggregate-pack-compliance-summary-input-validation
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: aggregate-pack-compliance-summary-input-validation
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|GetAggregateConformancePackComplianceSummary|2xx->2xx|$.AggregateConformancePackComplianceSummaries[*]
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 5920ae4cbb3eebdf8a593ad42395f6de6accf684

# config GetAggregateConformancePackComplianceSummary synthesizes an all-zero group for an aggregator with no conformance packs

> _Note: this issue was identified against the code base at commit `5920ae4cbb3eebdf8a593ad42395f6de6accf684`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAggregateConformancePackComplianceSummary

## Description
Cause 1 of 1: GetAggregateConformancePackComplianceSummary emits a fabricated summary row for a grouping key that has no conformance packs behind it, where AWS returns an empty list.

AWS: recorded behavior only. The Smithy model (com.amazonaws.configservice#GetAggregateConformancePackComplianceSummary) says nothing about how empty groups are projected: the output member AggregateConformancePackComplianceSummaries targets AggregateConformancePackComplianceSummaryList, GroupByKey targets the enum AggregateConformancePackComplianceSummaryGroupKey with values ACCOUNT_ID and AWS_REGION, and AggregateConformancePackComplianceSummary carries only GroupName (StringWithCharLimit256, @length 1..256) and ComplianceSummary (AggregateConformancePackComplianceCount with CompliantConformancePackCount / NonCompliantConformancePackCount, both @default 0). The recording shows that when the configuration aggregator has no conformance-pack compliance data to aggregate, AWS answers HTTP 200 with AggregateConformancePackComplianceSummaries as an EMPTY list — it does not emit a row per candidate group. A group only appears once there is at least one conformance pack aggregated under it; the @default 0 on the two counts is the serializer's default for a group that exists, not a licence to invent the group.

Emulator: answers HTTP 200 but with one element at $.AggregateConformancePackComplianceSummaries[0]: {"ComplianceSummary": {"CompliantConformancePackCount": 0, "NonCompliantConformancePackCount": 0}, "GroupName": "<aggregating account id>"}. It enumerates the aggregator's source scope (here the single source account, so GroupName is the 12-digit account id for GroupByKey ACCOUNT_ID) and emits a zero/zero row for every candidate group rather than projecting only groups that actually have aggregated conformance packs. The replay reports this as `$.AggregateConformancePackComplianceSummaries[0]: extra (expected None, got {...})`. The account id in the recording is an environment value, not part of the requirement; the requirement is that no element is emitted at all.

Why: a client that reads this API to decide whether an aggregator has any conformance-pack compliance to report sees one group with zero compliant and zero non-compliant packs instead of nothing at all. Consoles and scripts that branch on `len(AggregateConformancePackComplianceSummaries) == 0` take the "has data" branch and then render a meaningless all-zero compliance tile; paginating callers see a non-empty first page for an aggregator that has nothing aggregated, and anything that sums CompliantConformancePackCount + NonCompliantConformancePackCount to compute coverage divides by a group count that AWS never reported.

Fix: the GetAggregateConformancePackComplianceSummary handler's projection/aggregation step for the service — it must build the summary list by grouping the conformance-pack compliance records actually held in state by the requested GroupByKey (ACCOUNT_ID or AWS_REGION) and emit one element per group that has at least one such record, instead of seeding the list from the aggregator's configured source accounts/regions and back-filling zero counts. An aggregator with no conformance-pack records must serialize an empty list. Note this is the inverse defect of the open issue 20261213T044745Z-config-getcompliancesummarybyresourcetype-omits-a-requested-resource-type-that.md (which reports an OMITTED zero row on a different operation); that issue does not cover this operation, and the two open config bundles 20261209T115207Z-config-9-causes-validation-and-not-found-refusal.md and 20261210T115413Z-config-reopens-conformance-pack-deployment-outcome-and-resourceevaluationid.md cover unrelated causes (refusal wording, conformance-pack deployment state and ResourceEvaluationId form).

Traces: aggregate-pack-compliance-summary-input-validation#task#2.

## Evidence
Fixture aggregate-pack-compliance-summary-input-validation, step task#2, operation GetAggregateConformancePackComplianceSummary (service config).
Expected status 200, actual status 200 — the divergence is in the body.
Replay detail: $.AggregateConformancePackComplianceSummaries[0]: extra (expected None, got {'ComplianceSummary': {'CompliantConformancePackCount': 0, 'NonCompliantConformancePackCount': 0}, 'GroupName': '000000000000'}).
Expected body: AggregateConformancePackComplianceSummaries is an empty list (no element at index 0).
Actual body: a single synthesized group whose GroupName is the aggregating 12-digit account id (an environment value, not a requirement) and whose ComplianceSummary counts are both 0.
Model citations: Smithy GetAggregateConformancePackComplianceSummary output member AggregateConformancePackComplianceSummaries -> AggregateConformancePackComplianceSummaryList; AggregateConformancePackComplianceSummary members GroupName (StringWithCharLimit256, @length 1..256) and ComplianceSummary -> AggregateConformancePackComplianceCount (CompliantConformancePackCount / NonCompliantConformancePackCount, @default 0); GroupByKey -> AggregateConformancePackComplianceSummaryGroupKey enum [ACCOUNT_ID, AWS_REGION]. The model does not state an empty-group projection rule, so the empty list is taken from the recorded response.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (replay_wire_corpus).
2. Replay fixture `aggregate-pack-compliance-summary-input-validation`, step `task#2`: against a configuration aggregator that has no conformance-pack compliance records aggregated, call GetAggregateConformancePackComplianceSummary with the aggregator name and GroupByKey=ACCOUNT_ID.
3. Observe HTTP 200 whose body carries one element in AggregateConformancePackComplianceSummaries — GroupName set to the source account id, CompliantConformancePackCount 0 and NonCompliantConformancePackCount 0.
4. AWS answers HTTP 200 with AggregateConformancePackComplianceSummaries empty; the step passes only when no element is serialized.
