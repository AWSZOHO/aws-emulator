Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-get-package-version-history
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-get-package-version-history opensearch-catalog-describe-packages opensearch-catalog-describe-reserved-instance-offerings opensearch-catalog-list-instance-type-details
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageID
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageVersionHistoryList
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|status
Issue-Key: opensearch|GetPackageVersionHistory|2xx->2xx|$.PackageVersionHistoryList[*]
Issue-Key: opensearch|DescribePackages|2xx->2xx|$.PackageDetailsList[*]
Issue-Key: opensearch|DescribeReservedInstanceOfferings|2xx->2xx|$.ReservedInstanceOfferings[*]
Issue-Key: opensearch|ListInstanceTypeDetails|2xx->2xx|$.InstanceTypeDetails[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: eb7481b74192a146c918ab23be23890e6e0693d4

# opensearch published catalog reads serve emulator-authored package, offering and instance-type content

> _Note: this issue was identified against the code base at commit `eb7481b74192a146c918ab23be23890e6e0693d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPackageVersionHistory

## Description
9 causes on the opensearch published-catalog read plane. Every one of them is the same class of defect - the emulator answers a catalog read from its own synthesized table instead of the catalog AWS publishes - but each is a separate request path with its own fixture step, so a fixer must close all nine.

Cause 1 of 9 - GetPackageVersionHistory refuses a published package id with 400 instead of serving its history (fixture opensearch-catalog-get-package-version-history, step task#3; this cluster covers 88 affected steps, task#3..task#27 and beyond).
AWS: Smithy GetPackageVersionHistory GET /2021-01-01/packages/{PackageID}/history, 200, PackageID @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$; modeled errors ValidationException (400), ResourceNotFoundException (409), AccessDeniedException (403), BaseException (400), InternalException (500). For a package id that exists in the published AWS-vended package catalog the operation answers 200 with PackageID echoed and PackageVersionHistoryList populated (recorded behavior: PackageID 'pkg-68d12e77b00ef8112efef0da958e9ae1893578b8' returns a v1..v4 history for the titaniam-lockbox plugin).
Emulator: answers 400 with no PackageID and no PackageVersionHistoryList at all.
Why: every AWS-vended plugin/dictionary package is unreadable - a client enumerating the catalog with DescribePackages and then reading each package's history gets a hard validation failure on an id the service itself just published, and 88 recorded steps never get past it.
Fix: the GetPackageVersionHistory handler's package lookup/validation - it only resolves packages the emulator itself created, so published-catalog ids fall through to a 400 instead of resolving against the vended catalog state.

Cause 2 of 9 - GetPackageVersionHistory reports a placeholder plugin size (fixture opensearch-catalog-get-package-version-history, step task#1).
AWS: Smithy PackageVersionHistory{PackageVersion, CommitMessage, CreatedAt, PluginProperties, PackageConfiguration}; PluginProperties.UncompressedSizeInBytes is a long documented as "The uncompressed size of the plugin". The published history for a ZIP-PLUGIN package carries that package version's real uncompressed size (recorded: 8099290254 for babel-street-match 2.17.0.1).
Emulator: serves the constant 268435456 (256 MiB) for every version of every plugin.
Why: a client sizing a plugin install, or comparing versions by size, reads one fixed number for the whole catalog, so the member conveys nothing.
Fix: the published package-catalog state behind the GetPackageVersionHistory projection - the size is synthesized rather than carried per package version.

Cause 3 of 9 - GetPackageVersionHistory serves the wrong plugin version and an extra history element (fixture opensearch-catalog-get-package-version-history, step task#2).
AWS: the per-version PluginProperties.Version of a published package version is that version's own plugin build (recorded: v1 of this package is plugin Version '2.19.0.5').
Emulator: reports PluginProperties.Version '2.15.0.1' for the same v1 entry, with the same placeholder UncompressedSizeInBytes, and the comparison also reports the element at index 0 as extra - i.e. the history list's membership, not only its contents, diverges.
Why: version history is how a client picks a package version to associate with a domain; the wrong plugin build and a list that does not match the published history make that choice wrong.
Fix: as Cause 2 - the vended package-catalog state the history projection reads, including which versions it enumerates.

Cause 4 of 9 - DescribePackages answers from a synthesized catalog (fixture opensearch-catalog-describe-packages, step task#1).
AWS: Smithy PackageDetails carries PackageID, PackageName, PackageType, PackageDescription, PackageStatus, CreatedAt, LastUpdatedAt, AvailablePackageVersion, ErrorDetails, EngineVersion, AvailablePluginProperties, AvailablePackageConfiguration, PackageOwner. The published catalog entry for a vended plugin carries all of these - recorded: PackageOwner 'Babel Street Rosette Ltd', EngineVersion 'OpenSearch_2.17', AvailablePackageVersion 'v2', AvailablePackageConfiguration{ConfigurationRequirement OPTIONAL, LicenseRequirement REQUIRED, LicenseFilepath ..., RequiresRestartForConfigurationUpdate true} and AvailablePluginProperties with the real UncompressedSizeInBytes.
Emulator: 200, but the comparison reports every one of the 92 PackageDetailsList positions as not matching the expected element at that position - the entries the emulator serves differ in content and/or sequence from the published catalog (the entry it serves for the same PackageID omits/varies the catalog-owned members).
Why: DescribePackages is the entry point to the whole package plane; a client that filters or pages this list sees a catalog AWS does not publish, and then cannot read the packages it found (Cause 1).
Fix: the published package-catalog state and the DescribePackages list projection/ordering.

Cause 5 of 9 - DescribeReservedInstanceOfferings serves a different offering catalog (fixture opensearch-catalog-describe-reserved-instance-offerings, step task#1).
AWS: Smithy DescribeReservedInstanceOfferings GET /2021-01-01/opensearch/reservedInstanceOfferings, 200, items of ReservedInstanceOffering{ReservedInstanceOfferingId GUID @length 36 @pattern 8-4-4-4-12 hex, InstanceType enum OpenSearchPartitionInstanceType, Duration, FixedPrice, UsagePrice, CurrencyCode, PaymentOption enum, RecurringCharges}. The published offering set for the region is a fixed catalog of priced offerings (recorded first element: offering 00787c52-292d-465f-81d8-beb2fca1e90b, c7i.xlarge.search, Duration 94608000, ALL_UPFRONT, FixedPrice 3602.673, UsagePrice 0.0).
Emulator: 200 with 1488 offerings whose ids, instance types, durations, payment options and prices are generated - every compared position reports the expected offering as absent there (served first element: 0002502b-2194-514b-8318-652bc23750c4, oi2.16xlarge.search, NO_UPFRONT, FixedPrice 0.0, UsagePrice 2.6624).
Why: a client pricing a reservation, or resolving a known offering id before PurchaseReservedInstanceOffering, reads prices and ids AWS never published; the ids it stores cannot be resolved against AWS.
Fix: the reserved-instance offering catalog state behind the DescribeReservedInstanceOfferings handler.

Causes 6-9 of 9 - ListInstanceTypeDetails serves a synthesized instance-type catalog on four request shapes (fixture opensearch-catalog-list-instance-type-details, steps task#1, task#6, task#7 and task#13; clusters cover task#1..task#15).
AWS: Smithy ListInstanceTypeDetails GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion} (EngineVersion required, @pattern ^Elasticsearch_X.Y$|^OpenSearch_X.Y$), optional domainName/maxResults/nextToken/retrieveAZs/instanceType, 200 with InstanceTypeDetails{InstanceType enum, EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled, InstanceRole, AvailabilityZones}. The catalog AWS returns for an engine release is that release's published instance-type set in AWS's order, each entry carrying that type's real capability flags and InstanceRole set (recorded first entries include m7i.2xlarge.search, c8g.12xlarge.search, oi2.8xlarge.search, r7i.12xlarge.search, c7i.16xlarge.search, i7i.4xlarge.search).
Emulator: 200 with a stale generated list - current-generation families are missing entirely and are replaced by an older c5/i3/m5-dominated sequence, and per-entry InstanceRole differs (e.g. where AWS reports ['data'] for oi2.8xlarge.search the emulator's element at that position is c5.4xlarge.search with ['data','master','coordinator']). Cause 6 = the plain/paged form (task#1 cluster, 5 steps), Cause 7 = the retrieveAZs/instanceType-filtered form (task#6), Cause 8 = the AdvancedSecurityEnabled=false domain-scoped form (task#7 cluster, 6 steps), Cause 9 = the remaining domain-scoped form (task#13 cluster, 3 steps). Each is a separate request shape whose served catalog diverges, which is why they cluster separately.
Why: this catalog is what a client uses to choose a node type before CreateDomain; a stale list makes a supported current-generation type look unavailable and an unsupported capability look supported, and the wrong InstanceRole misreports which roles a type can take.
Fix: the published instance-type catalog state keyed by engine version, and the ListInstanceTypeDetails projection/ordering that serves each request shape.

Related open issues: the replay reports owned_by empty for all nine clusters. The es-side instance-type issue 20261208T081327Z-es-instance-type-catalog-sequence-and-enum-set.md owns the equivalent es-service clusters only and does not cover these opensearch request paths. Earlier catalog issues (e.g. 20261207T120205Z-opensearch-published-catalog-reads-remain-emulator-authored-package.md) are resolved and therefore cover nothing here.

## Evidence
Cause 1 (opensearch-catalog-get-package-version-history#task#3, GetPackageVersionHistory): status expected 200, got 400; $.PackageID expected 'pkg-68d12e77b00ef8112efef0da958e9ae1893578b8', got None; $.PackageVersionHistoryList expected a v4..v1 titaniam-lockbox history, got None. affected_count 88.
Cause 2 (…#task#1): $.PackageVersionHistoryList[0] PluginProperties.UncompressedSizeInBytes expected 8099290254, got 268435456.
Cause 3 (…#task#2): $.PackageVersionHistoryList[0] PluginProperties.Version expected '2.19.0.5', got '2.15.0.1' (UncompressedSizeInBytes again 268435456), plus the same index reported 'extra'.
Cause 4 (opensearch-catalog-describe-packages#task#1, DescribePackages, 200 vs 200): all 92 $.PackageDetailsList[i] positions mismatch; expected [0] carries EngineVersion 'OpenSearch_2.17', PackageOwner 'Babel Street Rosette Ltd', AvailablePackageVersion 'v2', AvailablePackageConfiguration and AvailablePluginProperties.
Cause 5 (opensearch-catalog-describe-reserved-instance-offerings#task#1, 200 vs 200): all 1488 $.ReservedInstanceOfferings[i] positions mismatch; expected [0] = {00787c52-292d-465f-81d8-beb2fca1e90b, c7i.xlarge.search, 94608000, ALL_UPFRONT, FixedPrice 3602.673}, got {0002502b-2194-514b-8318-652bc23750c4, oi2.16xlarge.search, NO_UPFRONT, UsagePrice 2.6624}.
Causes 6-9 (opensearch-catalog-list-instance-type-details#task#1 / #task#6 / #task#7 / #task#13, 200 vs 200): 50-62 $.InstanceTypeDetails[i] positions mismatch per cluster; e.g. index 1 expected m7i.2xlarge.search, got c5.xlarge.search; index 9 expected c7i.16xlarge.search, got i3.4xlarge.search; index 13 expected i7i.4xlarge.search InstanceRole ['data'], got m5.xlarge.search.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture opensearch-catalog-get-package-version-history from step task#3 - GET /2021-01-01/packages/pkg-68d12e77b00ef8112efef0da958e9ae1893578b8/history for a package id from the published catalog; the emulator answers 400 instead of 200 with the history.
3. Causes 2-3: replay the same fixture steps task#1 and task#2 and inspect PackageVersionHistoryList[*].PluginProperties.UncompressedSizeInBytes and .Version.
4. Cause 4: replay fixture opensearch-catalog-describe-packages step task#1 (DescribePackages with no filter) and compare PackageDetailsList element-by-element.
5. Cause 5: replay fixture opensearch-catalog-describe-reserved-instance-offerings step task#1 (GET /2021-01-01/opensearch/reservedInstanceOfferings) and compare ReservedInstanceOfferings element-by-element.
6. Causes 6-9: replay fixture opensearch-catalog-list-instance-type-details steps task#1, task#6, task#7 and task#13 (GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion} plain, with retrieveAZs/instanceType, and domain-scoped) and compare InstanceTypeDetails element-by-element.
