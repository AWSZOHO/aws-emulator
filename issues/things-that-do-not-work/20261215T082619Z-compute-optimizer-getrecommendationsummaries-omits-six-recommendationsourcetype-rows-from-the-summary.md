Issue-Source: trace-sweep-divergence
Issue-Trace: compute-optimizer-recommendation-summaries-and-export-job-listing
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: compute-optimizer-recommendation-summaries-and-export-job-listing
Issue-Shape-Id: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Key: compute-optimizer|GetRecommendationSummaries|2xx->2xx|$.recommendationSummaries[*]
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Trace-Services: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 3a67c0195391504540d23ad75c3116b16783007d

# GetRecommendationSummaries omits six RecommendationSourceType rows from the summary sequence

> _Note: this issue was identified against the code base at commit `3a67c0195391504540d23ad75c3116b16783007d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRecommendationSummaries

## Description
Cause 1 of 1: GetRecommendationSummaries returns only the first ten recommendation-source-type rows and drops the six newer resource types from `recommendationSummaries`.

AWS: GetRecommendationSummaries returns one `RecommendationSummary` per resource type the service reports on, for every value of the `RecommendationSourceType` vocabulary that `RecommendationSummary$recommendationResourceType` is typed with — including a type the account holds nothing analysed of, whose counts are then reported as zero rather than the row being left out (Smithy: GetRecommendationSummaries -> GetRecommendationSummariesResponse.recommendationSummaries : RecommendationSummaries of RecommendationSummary; RecommendationSummary.recommendationResourceType : RecommendationSourceType, an enum with the sixteen values Ec2Instance, AutoScalingGroup, EbsVolume, LambdaFunction, EcsService, License, RdsDBInstance, RdsDBInstanceStorage, AuroraDBClusterStorage, NatGateway, DynamoDBTable, ElastiCacheCluster, MemoryDBCluster, DocumentDBCluster, WorkSpaces, SageMakerEndpoint; RecommendationSummary.idleSummaries : IdleSummaries of IdleSummary{name: IdleFinding = Idle|Unattached|Unused, value: SummaryValue default 0}). The recording confirms this: the response carries sixteen summaries, HTTP 200, and each of the six resource types the emulator omits is present as a zero-count row — `accountId` set to the caller's account, `recommendationResourceType` set to that type, and `idleSummaries` holding one entry per IdleFinding (`Idle`, `Unattached`, `Unused`) with `value` 0, and no `summaries`/`savingsOpportunity` members because nothing of that type has been analysed. The resource-type token and the three finding names are the fixed vocabulary; `accountId` and every count are values taken from the request and the emulator's state.

Emulator: the step answers HTTP 200 (the expected status), but `recommendationSummaries` stops at ten entries. Indices 10..15 of the expected list are absent entirely (`got None` for each): the rows for `ElastiCacheCluster`, `DynamoDBTable`, `MemoryDBCluster`, `SageMakerEndpoint`, `WorkSpaces` and `DocumentDBCluster`. The ten rows it does emit match the recording exactly, so the per-row computation is right and only the row SET is short — the handler builds the sequence by iterating `crate::state::TRACKED_SOURCE_TYPES` (services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_recommendation_summaries.rs:486), and that constant enumerates only ten of the sixteen `RecommendationSourceType` values even though the handler's own doc comment (same file, lines 473-485) states the sequence is "every value of the `RecommendationSourceType` vocabulary".

Why: a client that reads this operation to discover which resource types Compute Optimizer reports on concludes the six missing types are not covered at all — an absent row says "not reported", a zero-count row says "reported, nothing to optimize". Dashboards and cost tools that key a per-resource-type view off this response silently lose their ElastiCache, DynamoDB, MemoryDB, SageMaker endpoint, WorkSpaces and DocumentDB columns, and any total computed across the returned rows under-reports. Because the summaries ARE the paged sequence (`@paginated` items: recommendationSummaries), the short sequence also changes paging: a request with `maxResults` between 11 and 16 gets a final page and a null `nextToken` where AWS still has rows to hand out, and offsets past 10 are refused as out-of-range tokens.

Fix: the summary-sequence construction in the GetRecommendationSummaries handler and the resource-type vocabulary it reads — `crate::state::TRACKED_SOURCE_TYPES` in this service's state module must enumerate every `RecommendationSourceType` value (the model's `RECOMMENDATION_SOURCE_TYPE_VALUES` is already imported into state.rs), in the order the service reports them, so a type with no analysed and no idle rows is still summarised with counts of zero. No change to `summarise`, `idle_summaries` or the paging tail is implied: they already produce the correct row for a type the account holds nothing of.

No open compute-optimizer issue covers this: the existing ones concern GetIdleRecommendations/GetEC2InstanceRecommendations paging, Auto Scaling group seed data, idle Aurora/RDS tags, and automation-crate validation — none of them touches the resource-type vocabulary GetRecommendationSummaries enumerates.

Traces: compute-optimizer-recommendation-summaries-and-export-job-listing#task#3.

## Evidence
Fixture compute-optimizer-recommendation-summaries-and-export-job-listing, step task#3, operation GetRecommendationSummaries, verdict mismatch.
Expected status 200, actual status 200 — the divergence is in the body.

Expected: 16 entries in $.recommendationSummaries, one per RecommendationSourceType value.
Actual: 10 entries; $.recommendationSummaries[10] .. [15] missing (got None).

Per the replay detail, each missing entry is a zero-count row of the form
  {"accountId": "<caller account>",
   "idleSummaries": [{"name": "Idle", "value": 0.0},
                     {"name": "Unattached", "value": 0.0},
                     {"name": "Unused", "value": 0.0}],
   "recommendationResourceType": "<type>"}
with <type> being, in order: ElastiCacheCluster, DynamoDBTable, MemoryDBCluster, SageMakerEndpoint, WorkSpaces, DocumentDBCluster.
(The accountId shown in the recording, 000000000000, is that run's account value, not part of the requirement.)

Model evidence: smithy_query(query="shape", shape="RecommendationSourceType") on services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/smithy-model/com-amazonaws-computeoptimizer-computeoptimizerservice.json lists 16 values; the emulator emits rows for 10 of them.
Code evidence: src/ops/get_recommendation_summaries.rs:486 iterates crate::state::TRACKED_SOURCE_TYPES; its own doc at lines 473-485 claims that is "every value of the RecommendationSourceType vocabulary".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture compute-optimizer-recommendation-summaries-and-export-job-listing.
2. At step task#3 the recorded request calls compute-optimizer GetRecommendationSummaries for the enrolled account with no accountIds filter and no maxResults (so one page carries the whole sequence).
3. Compare $.recommendationSummaries against the recording: the emulator returns 10 entries, the recording 16. Entries [10]..[15] — recommendationResourceType ElastiCacheCluster, DynamoDBTable, MemoryDBCluster, SageMakerEndpoint, WorkSpaces, DocumentDBCluster, each with idleSummaries of Idle/Unattached/Unused at value 0.0 — are absent.
4. Equivalently, call GetRecommendationSummaries with maxResults=16 and observe a null nextToken after only 10 rows.
