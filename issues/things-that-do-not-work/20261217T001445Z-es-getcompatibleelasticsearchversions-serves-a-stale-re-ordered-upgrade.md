Issue-Source: trace-sweep-divergence
Issue-Trace: es-catalog-get-compatible-elasticsearch-versions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-catalog-get-compatible-elasticsearch-versions
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|GetCompatibleElasticsearchVersions|2xx->2xx|$.CompatibleElasticsearchVersions[*]
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# es GetCompatibleElasticsearchVersions serves a stale, re-ordered upgrade-path catalog

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleElasticsearchVersions

## Description
Cause 1 of 1: the domain-less GetCompatibleElasticsearchVersions catalog is neither the set nor the order the service publishes.

AWS: GET /2015-01-01/es/compatibleVersions with no domainName query parameter answers 200 with CompatibleElasticsearchVersions, a list of {SourceVersion, TargetVersions} entries covering every engine release an upgrade can start from (Smithy: GetCompatibleElasticsearchVersions -> output member CompatibleElasticsearchVersions, target CompatibleElasticsearchVersionsList, type list; input member DomainName is @httpQuery("domainName") and OPTIONAL, len 3..28, pattern ^[a-z][a-z0-9\-]+$; errors BaseException/DisabledOperationException/InternalException/ResourceNotFoundException/ValidationException). The model does not enumerate the releases, so the catalogue's membership and ordering are recorded behavior only: the recording shows the current OpenSearch 3.x line present both as source versions and as upgrade targets (e.g. SourceVersion OpenSearch_3.3 -> [OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9]; OpenSearch_3.5 -> [OpenSearch_3.7, OpenSearch_3.9]; OpenSearch_3.7 -> [OpenSearch_3.9]; OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9]; OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9]), and shows the legacy Elasticsearch lines (5.x/6.x/7.x) occupying specific positions in the published list rather than being grouped ahead of the OpenSearch lines. The list is a list, not a set: a client reading it positionally, and the fixture comparator, both see position as part of the response.

Emulator: the emulator answers 200 but with a different catalogue and a different order. The newest release it knows is OpenSearch_3.7: the OpenSearch 3.9 release is absent entirely — it is emitted neither as a source entry nor as a target of any entry, so the emulator serves OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7] and OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7] where the recording ends each of those target lists with OpenSearch_3.9. The entry order also diverges: at the positions where the recording carries the OpenSearch 3.x source entries the emulator carries legacy Elasticsearch lines (position 5 expected SourceVersion OpenSearch_3.3, got 6.2 -> [6.3, 6.4, 6.5, 6.7, 6.8]; position 7 expected OpenSearch_3.5, got 6.4 -> [6.5, 6.7, 6.8]; position 11 expected OpenSearch_3.1, got 7.1 -> [...]; position 17 expected OpenSearch_2.19, got OpenSearch_1.0 -> [OpenSearch_1.1, OpenSearch_1.2, OpenSearch_1.3]; position 19 expected OpenSearch_3.7, got OpenSearch_1.2 -> [OpenSearch_1.3]), and conversely the emulator pushes OpenSearch_2.19 and OpenSearch_3.1 out to positions 29 and 30 where the recording carries 5.5 -> [5.6] and 7.4 -> [7.7, 7.8, 7.9, 7.10, OpenSearch_1.0, OpenSearch_1.1, OpenSearch_1.2, OpenSearch_1.3]. Status and error code do not diverge — only the response body.

Why: a client uses this catalogue to decide whether an upgrade is possible and to pick a target release. With OpenSearch 3.9 missing, every client on a 2.19/3.1/3.3/3.5/3.7 domain concludes that 3.9 is not a reachable upgrade target and either stays put or is routed to an older release, and a client that validates a chosen target against this list rejects a request real AWS accepts. The re-ordering breaks any client or fixture that reads the list positionally, and makes the emulator's answer non-comparable with the recorded one even where the entries themselves agree.

Fix: the es service state's engine-release catalogue that backs this read — crate::state::compatible_versions_catalog() and the ENGINE_RELEASES table it is derived from — must carry the releases the service publishes (including OpenSearch_3.9, as a source entry and in the target lists of the releases that can upgrade onto it) and must emit entries in the service's published order rather than the emulator's own sort. The handler itself only selects between the whole catalogue and a single domain's entry and needs no change.

Traces: fixture es-catalog-get-compatible-elasticsearch-versions step task#1 (the domain-less read). Handler: services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/src/ops/get_compatible_elasticsearch_versions.rs lines 170-179 (domain-less branch returning crate::state::compatible_versions_catalog()) and lines 227-230; catalogue source named at lines 10-12 (crate::state::ENGINE_RELEASES).

## Evidence
Replay of fixture es-catalog-get-compatible-elasticsearch-versions, step task#1 (GetCompatibleElasticsearchVersions, service es): expected_status 200, actual_status 200, verdict mismatch; affected_count 1.

Body divergences reported by the replay, position by position:
- $.CompatibleElasticsearchVersions[5]: expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': '6.2', 'TargetVersions': ['6.3', '6.4', '6.5', '6.7', '6.8']}
- $.CompatibleElasticsearchVersions[7]: expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': '6.4', 'TargetVersions': ['6.5', '6.7', '6.8']}
- $.CompatibleElasticsearchVersions[11]: expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': '7.1', 'TargetVersions': ['7.4', '7.7', '7.8', '7.9', '7.10', 'OpenSearch_1.0', 'OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']}
- $.CompatibleElasticsearchVersions[17]: expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']}
- $.CompatibleElasticsearchVersions[19]: expected {'SourceVersion': 'OpenSearch_3.7', 'TargetVersions': ['OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.2', 'TargetVersions': ['OpenSearch_1.3']}
- $.CompatibleElasticsearchVersions[29]: expected {'SourceVersion': '5.5', 'TargetVersions': ['5.6']}, got {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']}
- $.CompatibleElasticsearchVersions[30]: expected {'SourceVersion': '7.4', 'TargetVersions': ['7.7', '7.8', '7.9', '7.10', 'OpenSearch_1.0', 'OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']}, got {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']}
- further divergences at $.CompatibleElasticsearchVersions[31] and [32].

Two independent facts fall out of the pairs above: (a) OpenSearch_3.9 never appears in the emulator's output, and the two emulator entries that the recording ends with OpenSearch_3.9 (OpenSearch_2.19 and OpenSearch_3.1) stop at OpenSearch_3.7; (b) the emulator's entry order differs from the published order, so legacy Elasticsearch entries and OpenSearch entries land at each other's positions.

No status, error code or error message divergence: the operation answers 200 as modelled (SUCCESS_STATUS 200, http GET /2015-01-01/es/compatibleVersions).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture es-catalog-get-compatible-elasticsearch-versions, step task#1 — GET /2015-01-01/es/compatibleVersions with NO domainName query parameter (service es).
3. Compare the 200 response body's CompatibleElasticsearchVersions list element-by-element against the recorded one.
4. Observe (a) no entry anywhere mentions OpenSearch_3.9 — neither as a SourceVersion nor inside any TargetVersions, while the recording lists it as a target of OpenSearch_2.19, OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5 and OpenSearch_3.7 — and (b) the entries are emitted in a different order, so positions 5, 7, 11, 17, 19 and 29-32 each hold a different SourceVersion than the recording.
