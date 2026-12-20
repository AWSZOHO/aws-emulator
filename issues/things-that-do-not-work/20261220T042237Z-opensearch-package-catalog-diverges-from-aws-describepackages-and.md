Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-get-package-version-history
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-get-package-version-history opensearch-catalog-describe-packages
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageID
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageVersionHistoryList
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|status
Issue-Key: opensearch|DescribePackages|2xx->2xx|$.PackageDetailsList[*]
Issue-Key: opensearch|GetPackageVersionHistory|2xx->2xx|$.PackageVersionHistoryList[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: f4f8dad1fe807d66c4d27b7cc0ae2e99f33295ef

# opensearch package catalog diverges from AWS: DescribePackages and GetPackageVersionHistory serve authored rows, and a recorded PackageID is refused 400

> _Note: this issue was identified against the code base at commit `f4f8dad1fe807d66c4d27b7cc0ae2e99f33295ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPackageVersionHistory

## Description
The opensearch package catalog the emulator serves is not the catalog AWS serves: the rows it does hold are emulator-authored, and most of the package IDs AWS publishes are not held at all, so reading their version history is refused. 3 causes.

Cause 1 of 3: GetPackageVersionHistory refuses a package AWS answers 200 for.
  AWS: Smithy: GetPackageVersionHistory GET /2021-01-01/packages/{PackageID}/history, code 200; input PackageID @httpLabel @required @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$; output PackageID + PackageVersionHistoryList (+NextToken), paginated; modeled errors ResourceNotFoundException (409), ValidationException (400), BaseException (400), AccessDeniedException (403), InternalException (500). For a pkg-<hex> id that the account's package catalog holds, AWS answers 200 with that same PackageID echoed and one PackageVersionHistoryList entry per published version (PackageVersion, CommitMessage, CreatedAt, PluginProperties, PackageConfiguration).
  Emulator: HTTP 400 with no PackageID and no PackageVersionHistoryList for every one of those catalog package ids — the replay reports 'status: expected 200, got 400' and '$.PackageID: missing', clustered over 94 steps of the fixture (task#4 through task#28 and their peers). The id is well within the modeled pattern, so this is not a @pattern refusal; the handler simply does not hold the package.
  Why: a client that enumerates packages (DescribePackages) and then walks each package's version history — the normal way to pick a version to associate with a domain — gets a 400 for most of the catalog instead of a version list, and no 404/409 it could branch on either. Pagination over the catalog is unusable.
  Fix: the opensearch GetPackageVersionHistory handler and the seeded package catalog it reads (the package state the describe/history handlers share) — every package id DescribePackages publishes must resolve to a version history.
  Traces: opensearch-catalog-get-package-version-history#task#4 (representative; 94 affected steps).

Cause 2 of 3: DescribePackages rows are emulator-authored, not AWS's catalog rows.
  AWS: Smithy: DescribePackages POST /2021-01-01/packages/describe, code 200, output PackageDetailsList. Recorded behavior only for the row content: AWS publishes, for each catalog package, a fixed PackageDescription and AvailablePluginProperties (Name/Description/Version/ClassName/UncompressedSizeInBytes), AvailablePackageConfiguration (LicenseRequirement/LicenseFilepath/ConfigurationRequirement/RequiresRestartForConfigurationUpdate), EngineVersion, CreatedAt and LastUpdatedAt, in a fixed catalog order.
  Emulator: the same PackageID is served with different content and in a different position: the recording's short vendor description is replaced with a long emulator-authored paragraph (also copied into AvailablePluginProperties.Description), UncompressedSizeInBytes, CreatedAt/LastUpdatedAt, EngineVersion and AvailablePackageConfiguration.LicenseFilepath all differ, and because the ordering differs the mismatch covers list indices 2 through 97.
  Why: a client that picks a package by EngineVersion, by plugin version, or by configuration/license requirement — or that renders the vendor's description — reads values the service never published, and a client that indexes a page positionally reads a different package than AWS returns at that index.
  Fix: the opensearch DescribePackages serializer and the seeded package catalog data it projects.
  Traces: opensearch-catalog-describe-packages#task#1.

Cause 3 of 3: GetPackageVersionHistory rows, for a package it does hold, carry the same authored content.
  AWS: recorded behavior only — each PackageVersionHistoryList entry carries the version's own CreatedAt, PluginProperties (including the vendor Description and UncompressedSizeInBytes) and PackageConfiguration as published for that version.
  Emulator: for the one package it resolves, every history entry carries the authored long Description, a different UncompressedSizeInBytes, a different CreatedAt and a different PackageConfiguration.LicenseFilepath; the replay flags entries [0] through [3].
  Why: a client comparing versions to choose one to associate sees fabricated per-version metadata, so version selection and change-tracking are made on values AWS never served.
  Fix: same seeded package catalog/version-history state, projected by the GetPackageVersionHistory serializer.
  Traces: opensearch-catalog-get-package-version-history#task#3.

Related open issues that do NOT cover these clusters: 20261219T193258Z-opensearch-2-net-new-causes-updatepackage-no-longer.md (UpdatePackage COPYING refusal) and 20261216T230215Z-opensearch-published-engine-version-catalog-is-stale-getcompatibleversions.md (ListVersions/GetCompatibleVersions).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):
- opensearch-catalog-get-package-version-history#task#4 — GetPackageVersionHistory: expected 200, got 400; '$.PackageID: missing (expected pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1, got None)'; '$.PackageVersionHistoryList: missing'. affected_count 94. divergence_key service=opensearch|GetPackageVersionHistory|status=200->400|keys=$.PackageID,$.PackageVersionHistoryList,status
- opensearch-catalog-describe-packages#task#1 — DescribePackages 200/200, '$.PackageDetailsList[2]: missing' through '[97]': for PackageID pkg-68d12e77b00ef8112efef0da958e9ae1893578b8 expected PackageDescription 'Updated version 1.5.8 of Opensearch 2.15 plugin', EngineVersion 'OpenSearch_2.15', UncompressedSizeInBytes 9797125, LicenseFilepath 'config/license.json', CreatedAt 1730976856.148; got an authored multi-sentence description, EngineVersion 'OpenSearch_2.13', UncompressedSizeInBytes 282122240, LicenseFilepath 'titaniam/lockbox/licenses/lockbox-license.xml', CreatedAt 1709146382.104.
- opensearch-catalog-get-package-version-history#task#3 — GetPackageVersionHistory 200/200, '$.PackageVersionHistoryList[0..3]' mismatch: expected PluginProperties.Description 'Use Encrypted FS provided by titaniam' / UncompressedSizeInBytes 9797125 / CreatedAt 1746783209.179; got the authored description, 282122240 and 1744812906.457.
(The concrete ids, sizes and timestamps above are the recording's values filling the shape; the requirement is that the catalog rows and per-version metadata are the service's, not generated.)

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture opensearch-catalog-get-package-version-history, step task#4: GET /2021-01-01/packages/pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1/history — AWS answers 200 with PackageID and PackageVersionHistoryList; the emulator answers 400 with neither.
3. Replay opensearch-catalog-describe-packages step task#1 (POST /2021-01-01/packages/describe) and diff PackageDetailsList row-by-row against the recorded response.
4. Replay opensearch-catalog-get-package-version-history step task#3 and diff PackageVersionHistoryList entries 0..3.
