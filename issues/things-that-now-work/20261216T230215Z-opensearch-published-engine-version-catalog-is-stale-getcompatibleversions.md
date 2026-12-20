Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-get-compatible-versions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-get-compatible-versions opensearch-catalog-list-versions
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetCompatibleVersions|2xx->2xx|$.CompatibleVersions[*]
Issue-Key: opensearch|ListVersions|2xx->2xx|$.Versions[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 8835da7893412b2914409d308a74c9408138da0f

# opensearch published engine-version catalog is stale: GetCompatibleVersions upgrade paths and ListVersions omit the current OpenSearch 3.x versions

> _Note: this issue was identified against the code base at commit `8835da7893412b2914409d308a74c9408138da0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleVersions

## Description
Two net-new divergence clusters on the opensearch published engine-version catalog. They are separate replay keys and BOTH must be closed before submitting; the replay reports owned_by empty for both.

Cause 1 of 2: GetCompatibleVersions serves a stale upgrade-path matrix that is missing every OpenSearch 3.x source version and still publishes retired Elasticsearch rows (fixture opensearch-catalog-get-compatible-versions, step task#1).
  AWS: Smithy (com.amazonaws.opensearch): GetCompatibleVersions, GET /2021-01-01/opensearch/compatibleVersions, input DomainName @httpQuery domainName (length 3..28, pattern ^[a-z][a-z0-9\-]+$, optional), output CompatibleVersions -> CompatibleVersionsList of {SourceVersion, TargetVersions}; errors BaseException (400, defaulted), ValidationException (400), DisabledOperationException (409), ResourceNotFoundException (409), InternalException (500). Membership and ordering of the matrix are recorded behavior only: for each currently supported source engine version AWS publishes the versions it can be upgraded to. The recording carries, among others, OpenSearch_3.3 -> [OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9], OpenSearch_3.5 -> [OpenSearch_3.7, OpenSearch_3.9], OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9], OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9] and OpenSearch_3.7 -> [OpenSearch_3.9].
  Emulator: answers 200 but the served matrix diverges at nine positions. Where the recording has the OpenSearch 3.x source rows above, the emulator serves retired Elasticsearch rows in their place (Elasticsearch_6.2, Elasticsearch_6.4, Elasticsearch_7.1) and OpenSearch 1.x rows (OpenSearch_1.0, OpenSearch_1.2); conversely it reports rows the recording does not have at the tail, and for the one 2.19 row it does serve it caps TargetVersions at OpenSearch_3.7 instead of OpenSearch_3.9. No 3.x source version is reachable as an upgrade source at all.
  Why: a client planning a blue/green version upgrade reads the compatibility matrix to pick a target. On this emulator a domain on OpenSearch_3.1/3.3/3.5/3.7 has no row at all, so the client concludes no upgrade is possible, and a client on 2.19 is told 3.9 is not a legal target when it is. Conversely it is offered Elasticsearch upgrade paths that no longer exist.
  Fix: the operation's state - the seeded engine-version/upgrade-path catalog this read projects, which must carry the published source->target rows (including the OpenSearch 3.x generation) rather than a retired snapshot.
  Traces: opensearch-catalog-get-compatible-versions#task#1.

Cause 2 of 2: ListVersions omits the newest published engine version (fixture opensearch-catalog-list-versions, step task#1).
  AWS: Smithy (com.amazonaws.opensearch): ListVersions, GET /2021-01-01/opensearch/versions, paginated (MaxResults @httpQuery maxResults, range max 100; NextToken), output Versions -> VersionList plus NextToken. The set of published versions is recorded behavior only; the recording's first element is OpenSearch_3.9.
  Emulator: answers 200 with Versions[0] = 'OpenSearch_3.7' - the list is the same catalog as cause 1, truncated one generation short, so the newest supported engine version is absent from the enumeration.
  Why: a client that enumerates supported versions to pick one for CreateDomain or UpgradeDomain never sees the newest version, and anything built on 'latest version = head of ListVersions' pins a stale version.
  Fix: as cause 1 - the same seeded engine-version catalog, which both reads project. This is nevertheless a distinct replay key and must be re-replayed on its own.
  Traces: opensearch-catalog-list-versions#task#1.

No open issue owns either cluster. The open issue 20261216T103004Z-opensearch-published-reference-catalogs-diverge-across-instance-types.md covers the opensearch instance-type, package, reserved-instance-offering and package-version-history catalogs; it does not cover the engine-version list or the upgrade-path matrix read here.

## Evidence
Cause 1 (opensearch-catalog-get-compatible-versions#task#1, expected 200, got 200; divergence key service=opensearch|GetCompatibleVersions|status=200->200|keys=$.CompatibleVersions[5],[7],[11],[17],[19],[29],[30],[31],[32]):
  $.CompatibleVersions[5]: missing - expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9']}, got {'SourceVersion': 'Elasticsearch_6.2', 'TargetVersions': ['Elasticsearch_6.3','Elasticsearch_6.4','Elasticsearch_6.5','Elasticsearch_6.7','Elasticsearch_6.8']}
  $.CompatibleVersions[7]: missing - expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7','OpenSearch_3.9']}, got {'SourceVersion': 'Elasticsearch_6.4', 'TargetVersions': ['Elasticsearch_6.5','Elasticsearch_6.7','Elasticsearch_6.8']}
  $.CompatibleVersions[11]: missing - expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9']}, got {'SourceVersion': 'Elasticsearch_7.1', ...}
  $.CompatibleVersions[17]: missing - expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1','OpenSearch_1.2','OpenSearch_1.3']}
  $.CompatibleVersions[19]: missing - expected {'SourceVersion': 'OpenSearch_3.7', 'TargetVersions': ['OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.2', 'TargetVersions': ['OpenSearch_1.3']}
  $.CompatibleVersions[29]: extra - got {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']} (TargetVersions stops at 3.7, recording has 3.9)
  $.CompatibleVersions[30],[31],[32]: extra rows the recording does not carry at those positions.

Cause 2 (opensearch-catalog-list-versions#task#1, expected 200, got 200; divergence key service=opensearch|ListVersions|status=200->200|keys=$.Versions[0]):
  $.Versions[0]: value_mismatch - expected 'OpenSearch_3.9', got 'OpenSearch_3.7'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture `opensearch-catalog-get-compatible-versions`, step `task#1` - GET /2021-01-01/opensearch/compatibleVersions; compare $.CompatibleVersions row by row with the recorded matrix, in particular the OpenSearch_3.1/3.3/3.5/3.7 source rows and the OpenSearch_2.19 row's TargetVersions.
3. Cause 2: replay fixture `opensearch-catalog-list-versions`, step `task#1` - GET /2021-01-01/opensearch/versions; check that $.Versions[0] is 'OpenSearch_3.9'.
4. Both steps answer 200 in both the recording and the emulator; the divergence is entirely in the served catalog contents.
