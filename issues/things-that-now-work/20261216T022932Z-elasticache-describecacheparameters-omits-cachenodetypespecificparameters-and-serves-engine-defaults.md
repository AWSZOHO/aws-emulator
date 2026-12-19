Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-catalog-describe-cache-parameters
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-catalog-describe-cache-parameters
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[*]
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*]
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: c1c4ad1dcedd771b338305a1d2ee00e53b1d867c

# ElastiCache DescribeCacheParameters omits CacheNodeTypeSpecificParameters and serves engine defaults that do not match the published catalog

> _Note: this issue was identified against the code base at commit `c1c4ad1dcedd771b338305a1d2ee00e53b1d867c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
DescribeCacheParameters against the service-supplied DEFAULT cache parameter groups answers 200 but with a body that is not the engine's default parameter catalog: the whole CacheNodeTypeSpecificParameters list is absent, and a large part of the Parameters list is absent too. This reproduces independently for every engine-version default group the corpus reads, which is why the bundle carries one cause per engine family rather than one global cause - each default group has its own parameter table and each one of them is wrong.

This bundle carries 10 causes. The shared shape of every cause is:
  AWS: Smithy (com.amazonaws.elasticache#AmazonElastiCacheV9): DescribeCacheParameters(DescribeCacheParametersMessage{CacheParameterGroupName required, Source, MaxRecords, Marker}) -> CacheParameterGroupDetails{Marker, Parameters: ParametersList, CacheNodeTypeSpecificParameters: CacheNodeTypeSpecificParametersList}; errors CacheParameterGroupNotFoundFault (404 / CacheParameterGroupNotFound), InvalidParameterCombinationException (400 / InvalidParameterCombination), InvalidParameterValueException (400 / InvalidParameterValue); paginated by Marker/MaxRecords over Parameters. The model requires both output lists; the CONTENTS of the catalog are recorded behavior only. For a default group, AWS returns 200 whose Parameters list is that engine version's full default parameter table and whose CacheNodeTypeSpecificParameters list carries the parameters whose default depends on the node type, each with AllowedValues, MinimumEngineVersion and a CacheNodeTypeSpecificValues list pairing every supported CacheNodeType with that node type's default Value.
  Emulator: 200, but CacheNodeTypeSpecificParameters is emitted with no members at all (every expected CacheNodeTypeSpecificParameter index is reported 'missing' with no actual counterpart), and a long run of Parameters.Parameter indices is likewise absent.
  Why: CacheNodeTypeSpecificParameters is how a client learns the node-type-dependent defaults (maxmemory, max_cache_memory, num_threads and friends) before it sizes a cluster or calls ModifyCacheParameterGroup; with the list empty a client concludes the engine has no node-type-specific parameters and sizes/validates against nothing. With a truncated Parameters list it also concludes that parameters the engine really has do not exist, so legitimate ModifyCacheParameterGroup calls are never attempted and parameter-drift comparisons against a default group report differences that are not there.
  Fix: the ElastiCache engine-default parameter catalog behind the DescribeCacheParameters handler and its CacheParameterGroupDetails response builder - CacheNodeTypeSpecificParameters must be populated (per-engine-version, per-node-type defaults) and the Parameters table must be complete for each default group, not a subset. Hypothesis: the handler projects only a small hand-written parameter list and has no node-type-specific table at all.

The per-engine causes (each is the same defect on a different default parameter group / engine version, identified by the MinimumEngineVersion the recording carries on the missing node-type-specific parameter):
  Cause 1 of 10: memcached default group (MinimumEngineVersion '1.4.5', node-type-specific parameter with AllowedValues '1-100000'). CacheNodeTypeSpecificParameter[0] and [1] missing; Parameters.Parameter[0..29] missing. Traces: elasticache-catalog-describe-cache-parameters#task#1 (cluster also covers task#2, task#3).
  Cause 2 of 10: redis 2.6 default group (MinimumEngineVersion '2.6.13', node-type-specific parameter with AllowedValues '0-'). CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[0..29] largely missing. Traces: elasticache-catalog-describe-cache-parameters#task#4.
  Cause 3 of 10: redis 2.8 default group (MinimumEngineVersion '2.8.6'). CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[0..34] largely missing. Traces: elasticache-catalog-describe-cache-parameters#task#5.
  Cause 4 of 10: redis 3.2 default group (MinimumEngineVersion '3.2.4'). CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[0..37] largely missing. Traces: elasticache-catalog-describe-cache-parameters#task#6 (cluster also covers task#7).
  Cause 5 of 10: redis 4.0 default group (MinimumEngineVersion '4.0.9'). CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[2..51] largely missing. Traces: elasticache-catalog-describe-cache-parameters#task#8 (cluster also covers task#9).
  Cause 6 of 10: redis 5.0 default group (MinimumEngineVersion '5.0.0'). CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[7..56] largely missing. Traces: elasticache-catalog-describe-cache-parameters#task#10 (cluster also covers task#11).
  Cause 7 of 10: redis 6.x default group (MinimumEngineVersion '6.0.5'; the recording's node-type-specific values now also cover cache.c7gn.* and cache.caspianr1g.*). CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[1..61] largely missing. Traces: elasticache-catalog-describe-cache-parameters#task#12 (cluster also covers task#13).
  Cause 8 of 10: engine 7.0 default group (MinimumEngineVersion '7.0.0'). CacheNodeTypeSpecificParameter[0..3] missing; Parameters.Parameter[38..62] largely missing. Traces: elasticache-catalog-describe-cache-parameters#task#14 (cluster also covers task#15, task#16, task#17).
  Cause 9 of 10: engine 8.0 default group (MinimumEngineVersion '8.0.0'; node-type-specific values now also cover cache.c8gn.*). CacheNodeTypeSpecificParameter[0..3] missing; Parameters.Parameter[26..64] largely missing. Traces: elasticache-catalog-describe-cache-parameters#task#18 (cluster also covers task#19).
  Cause 10 of 10: engine 9.0 default group (MinimumEngineVersion '9.0.0'). CacheNodeTypeSpecificParameter[0..3] missing; Parameters.Parameter[3..65] largely missing. Traces: elasticache-catalog-describe-cache-parameters#task#20 (cluster also covers task#21).

No open issue covers these. The closest, 20261208T133103Z-elasticache-reference-data-reads-return-synthesised-catalogs-and.md, is about the Parameters table of a CUSTOMER parameter group plus the reserved-node-offering and service-update catalogs; it says nothing about CacheNodeTypeSpecificParameters or about the default groups read here, and the replay engine reports these 10 clusters as unowned.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200). All 10 clusters are verdict 'mismatch' with expected_status 200 and actual_status 200 - the status line is right and the divergence is wholly in the response body.

Cause 1 - elasticache-catalog-describe-cache-parameters#task#1 (affected also task#2, task#3), DescribeCacheParameters:
  $.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '1-100000', 'MinimumEngineVersion': '1.4.5', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.m4.10xlarge', 'Value': '158355'}, {'CacheNodeType': 'cache.m4.2xlarge', 'Value': '30412'}, ... {'CacheNodeType': 'cache.r4.large', 'Value': '12590'}, ...]}})
  $...CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[1]: missing
  $...Parameters.Parameter[0] .. Parameter[29]: missing
  Note there is no 'got' side on any of these - the emulator emitted no CacheNodeTypeSpecificParameter members at all.

Cause 2 - #task#4: CacheNodeTypeSpecificParameter[0] missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '2.6.13', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.m4.10xlarge', 'Value': '16604761424'}, {'CacheNodeType': 'cache.m5.large', 'Value': '685454275'}, ...]}}), plus [1], [2] and Parameters.Parameter[0..29].
Cause 3 - #task#5: same with MinimumEngineVersion '2.8.6'; CacheNodeTypeSpecificParameter[0..2] and Parameters.Parameter[0..34].
Cause 4 - #task#6 (also task#7): MinimumEngineVersion '3.2.4'; CacheNodeTypeSpecificParameter[0..2] and Parameters.Parameter[0..37].
Cause 5 - #task#8 (also task#9): MinimumEngineVersion '4.0.9'; CacheNodeTypeSpecificParameter[0..2] and Parameters.Parameter[2..51].
Cause 6 - #task#10 (also task#11): MinimumEngineVersion '5.0.0'; CacheNodeTypeSpecificParameter[0..2] and Parameters.Parameter[7..56].
Cause 7 - #task#12 (also task#13): MinimumEngineVersion '6.0.5' and node-type values that include cache.c7gn.large '331786224' and cache.caspianr1g.8xlarge '11360986522'; CacheNodeTypeSpecificParameter[0..2] and Parameters.Parameter[1..61].
Cause 8 - #task#14 (also task#15, task#16, task#17): MinimumEngineVersion '7.0.0'; CacheNodeTypeSpecificParameter[0..3] and Parameters.Parameter[38..62].
Cause 9 - #task#18 (also task#19): MinimumEngineVersion '8.0.0' with cache.c8gn.* values present; CacheNodeTypeSpecificParameter[0..3] and Parameters.Parameter[26..64].
Cause 10 - #task#20 (also task#21): MinimumEngineVersion '9.0.0'; CacheNodeTypeSpecificParameter[0..3] and Parameters.Parameter[3..65].

The individual Value numbers quoted above are one recording's catalog data and are examples, not fixed text; the requirement is that CacheNodeTypeSpecificParameters is populated per engine version with a CacheNodeTypeSpecificValues entry per supported CacheNodeType, and that the Parameters table for a default group is complete.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1: fixture elasticache-catalog-describe-cache-parameters, step task#1 - a Query-protocol DescribeCacheParameters naming the memcached default cache parameter group. Response is 200; read DescribeCacheParametersResult.CacheNodeTypeSpecificParameters and observe it has no CacheNodeTypeSpecificParameter members, and that Parameters.Parameter[0..29] from the recording are absent.
4. Causes 2-10: same fixture, steps task#4, task#5, task#6, task#8, task#10, task#12, task#14, task#18, task#20 - the same call against the redis 2.6 / 2.8 / 3.2 / 4.0 / 5.0 / 6.x and engine 7.0 / 8.0 / 9.0 default parameter groups. Each returns 200 with an empty CacheNodeTypeSpecificParameters list and a truncated Parameters table.
5. After the fix, re-replay all ten steps plus the cluster members listed under Evidence (task#2, task#3, task#7, task#9, task#11, task#13, task#15, task#16, task#17, task#19, task#21).
