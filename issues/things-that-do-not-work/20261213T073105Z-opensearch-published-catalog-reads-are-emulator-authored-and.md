Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-get-package-version-history
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-get-package-version-history opensearch-catalog-describe-packages opensearch-catalog-describe-reserved-instance-offerings opensearch-catalog-list-instance-type-details
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageID
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageVersionHistoryList
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|status
Issue-Key: opensearch|DescribePackages|2xx->2xx|$.PackageDetailsList[*]
Issue-Key: opensearch|DescribeReservedInstanceOfferings|2xx->2xx|$.ReservedInstanceOfferings[*]
Issue-Key: opensearch|ListInstanceTypeDetails|2xx->2xx|$.InstanceTypeDetails[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: d5dbfef25d1e6586334a8442d899176799f99da0

# opensearch published catalog reads are emulator-authored and a recorded PackageID is refused (7 causes)

> _Note: this issue was identified against the code base at commit `d5dbfef25d1e6586334a8442d899176799f99da0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPackageVersionHistory

## Description
The opensearch crate serves its three AWS-published read-only catalogs (packages available to a domain, reserved-instance offerings, instance-type details) from emulator-authored tables instead of the catalog AWS publishes, and because the package catalog mints its own PackageID values the published package identifier a client reads is refused outright. 7 causes, all in service `opensearch`.

Cause 1 of 7: GetPackageVersionHistory refuses a published catalog PackageID with HTTP 400.
  AWS: Smithy GetPackageVersionHistory — GET /2021-01-01/packages/{PackageID}/history; input member PackageID @httpLabel @required with pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$; output PackageID + PackageVersionHistoryList + NextToken; modeled errors AccessDeniedException(403), BaseException(400), InternalException(500), ResourceNotFoundException(409), ValidationException(400). For a package in the published catalog AWS answers HTTP 200 with that package's version history — one PackageVersionHistory entry per published version, each carrying PackageVersion, CreatedAt, PackageConfiguration (ConfigurationRequirement, LicenseFilepath, LicenseRequirement, RequiresRestartForConfigurationUpdate) and PluginProperties (ClassName, Description, Name, UncompressedSizeInBytes, Version). Note that the modeled not-found refusal for this operation is ResourceNotFoundException with HTTP 409 — a well-formed PackageID that satisfies the pattern is never answered 400.
  Emulator: HTTP 400, with neither PackageID nor PackageVersionHistoryList in the body, for a PackageID of the modeled `pkg-<hex>` form taken from the published catalog. Expected 200, got 400; $.PackageID missing; $.PackageVersionHistoryList missing. The cluster covers 90 steps of the fixture (every request in it).
  Hypothesis: the crate mints its own id per catalog entry (see Cause 2 — the same published plugin is reported under a different pkg-<hex> id), so the published id resolves to no row and the lookup falls through to a 400 instead of the modeled 409 ResourceNotFoundException.
  Why: a client that discovers a package id from DescribePackages on real AWS, from a CloudFormation template, or from AWS documentation, and then reads its version history, gets a 400 for an identifier AWS serves 200 for; and when a package genuinely does not exist the client sees a 400 instead of the modeled ResourceNotFoundException/409 it retries or branches on.
  Fix: GetPackageVersionHistory's handler and the published-package catalog state it looks up — key the catalog on AWS's published PackageID values, and route a genuine miss through the modeled ResourceNotFoundException (HTTP 409).

Cause 2 of 7: DescribePackages serves an emulator-authored published-package catalog.
  AWS: Smithy DescribePackages — POST /2021-01-01/packages/describe, output PackageDetailsList. Each PackageDetails of an AWS-published plugin carries PackageID, PackageName, PackageType, PackageDescription, PackageStatus, PackageOwner, EngineVersion, AvailablePackageVersion, AvailablePackageConfiguration, AvailablePluginProperties, CreatedAt and LastUpdatedAt as AWS publishes them (recorded behavior: the response is the published catalog, including the publisher name and the plugin's class name, version and uncompressed size).
  Emulator: HTTP 200 but every element of PackageDetailsList diverges (the cluster's key list spans PackageDetailsList[0]..[91]): the entry for a published plugin carries a different PackageID, omits PackageOwner, EngineVersion, AvailablePackageVersion, AvailablePackageConfiguration and AvailablePluginProperties, and reports CreatedAt as a whole-second epoch instead of the published millisecond-precision instant.
  Why: the catalog is the input to every package workflow — a client cannot select a plugin by owner/engine version, cannot see whether a package needs a configuration or a restart, and the id it reads here is not the id AWS serves.
  Fix: the published-package catalog table in the opensearch crate's state and the DescribePackages response projection.

Cause 3 of 7: DescribeReservedInstanceOfferings serves a synthetic offering catalog.
  AWS: Smithy DescribeReservedInstanceOfferings — GET /2021-01-01/opensearch/reservedInstanceOfferings, output ReservedInstanceOfferings; ReservedInstanceOfferingId is a @length 36 GUID matching the published offering ids, and each offering carries InstanceType, Duration, FixedPrice, UsagePrice, CurrencyCode, PaymentOption and RecurringCharges as published.
  Emulator: HTTP 200 but the whole list diverges (keys span ReservedInstanceOfferings[0]..[1487]): offering ids are locally generated GUIDs, and at every list position the instance type, duration, payment option and prices belong to a different offering than the published catalog's — i.e. both the membership and the order of the catalog are the emulator's own.
  Why: a client that lists offerings and then purchases one by ReservedInstanceOfferingId is quoting prices and terms that AWS does not offer, and an id captured from AWS resolves to nothing.
  Fix: the reserved-instance-offering catalog table in the crate's state (membership, ids and ordering), not the handler's pagination.

Cause 4 of 7: ListInstanceTypeDetails serves a stale instance-type catalog (unfiltered read).
  AWS: Smithy ListInstanceTypeDetails — GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}; EngineVersion @required, pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$; output InstanceTypeDetails, each entry carrying InstanceType, InstanceRole, EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled and AvailabilityZones. AWS returns the families the named engine release actually offers, in its published order.
  Emulator: HTTP 200 but the list contents and order diverge at ~60 positions: the emulator offers legacy families (c5/i3/m5-class entries) where the published catalog for that engine release offers current-generation search families (m7i/r7i/c7i/i7i-class entries), and the InstanceRole set differs per type at the same position.
  Why: a client sizing a domain picks an instance type the engine release does not offer (or cannot find one it does), and a client that checks the per-type capability flags or roles reads them off the wrong type.
  Fix: the instance-type catalog table in the crate's state and its per-engine-version selection.

Cause 5 of 7: ListInstanceTypeDetails diverges the same way on the second request shape in the fixture (a separate cluster, step task#6) — same catalog membership/order divergence at ~56 positions. Same AWS reference, emulator behavior, impact and fix as Cause 4.

Cause 6 of 7: ListInstanceTypeDetails diverges on the third request shape (step task#7, the variant whose entries report AdvancedSecurityEnabled=false): ~54 positions carry a different instance type and InstanceRole set than the published catalog. Same AWS reference, impact and fix as Cause 4.

Cause 7 of 7: ListInstanceTypeDetails diverges on the fourth request shape (step task#13): ~53 positions diverge in the same way. Same AWS reference, impact and fix as Cause 4.

Related already-filed issues: earlier published-catalog issues for this service are all in the resolved folder (for example "opensearch published catalog reads remain emulator-authored: package, reserved-instance and instance-type catalogs plus a refused package history" and "opensearch published-catalog reads diverge: package, reserved-instance and instance-type catalogs are ordered and worded by the emulator"); the replay reports no open issue owning any of the steps above, so these are filed as net-new.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 800 steps, 165 mismatched):

1) fixture opensearch-catalog-get-package-version-history step task#1 — GetPackageVersionHistory: status expected 200, got 400; $.PackageID missing (expected the published pkg-<hex> id, got None); $.PackageVersionHistoryList missing (expected two entries, v2 and v1, each with PackageConfiguration{ConfigurationRequirement, LicenseFilepath, LicenseRequirement, RequiresRestartForConfigurationUpdate} and PluginProperties{ClassName, Description, Name, UncompressedSizeInBytes, Version}; got None). Cluster covers 90 steps (task#1..task#90).

2) fixture opensearch-catalog-describe-packages step task#1 — DescribePackages: 200 vs 200, PackageDetailsList[0]..[91] all mismatch. For the same published plugin name the recording carries {PackageID: pkg-10b3c5c4...(published), PackageOwner, EngineVersion, AvailablePackageVersion, AvailablePackageConfiguration, AvailablePluginProperties, CreatedAt with ms precision} while the emulator answers {PackageID: pkg-f129c95d...(locally minted), no PackageOwner/EngineVersion/AvailablePackage*/AvailablePluginProperties, CreatedAt: 1731104000 (whole seconds)}.

3) fixture opensearch-catalog-describe-reserved-instance-offerings step task#1 — DescribeReservedInstanceOfferings: 200 vs 200, keys ReservedInstanceOfferings[0]..[1487] mismatch. Index 0 recorded {InstanceType c7i.xlarge.search, PaymentOption ALL_UPFRONT, FixedPrice set, UsagePrice 0.0} vs emulator {InstanceType oi2.16xlarge.search, PaymentOption NO_UPFRONT, FixedPrice 0.0, UsagePrice/RecurringCharge set} and a generated offering id.

4) fixture opensearch-catalog-list-instance-type-details steps task#1 (cluster of 5), task#6 (1), task#7 (cluster of 6), task#13 (cluster of 3) — ListInstanceTypeDetails: 200 vs 200 with ~53-62 InstanceTypeDetails positions mismatched per cluster. Position 1 recorded m7i.2xlarge.search vs emulator c5.xlarge.search; position 6 recorded r7i.12xlarge.search (roles data/master/coordinator) vs emulator i3.large.search (roles data/master); position 9 recorded c7i.16xlarge.search vs emulator i3.4xlarge.search; position 13 recorded i7i.4xlarge.search (role data) vs emulator m5.xlarge.search.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. GetPackageVersionHistory: GET /2021-01-01/packages/{PackageID}/history with a PackageID from AWS's published package catalog (modeled form pkg-<hex>) — fixture opensearch-catalog-get-package-version-history, step task#1. Emulator answers 400 with no PackageID/PackageVersionHistoryList; AWS answers 200 with the version history (and answers a genuine miss ResourceNotFoundException/409).
3. DescribePackages: POST /2021-01-01/packages/describe — fixture opensearch-catalog-describe-packages, step task#1. Compare every PackageDetailsList entry's PackageID, PackageOwner, EngineVersion, AvailablePackageVersion, AvailablePackageConfiguration, AvailablePluginProperties and CreatedAt precision against the recording.
4. DescribeReservedInstanceOfferings: GET /2021-01-01/opensearch/reservedInstanceOfferings — fixture opensearch-catalog-describe-reserved-instance-offerings, step task#1. Compare offering ids, instance types, payment options and prices position by position.
5. ListInstanceTypeDetails: GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion} for the four request shapes in fixture opensearch-catalog-list-instance-type-details (steps task#1, task#6, task#7, task#13). Compare the InstanceTypeDetails membership, ordering and per-entry InstanceRole against the recording.
