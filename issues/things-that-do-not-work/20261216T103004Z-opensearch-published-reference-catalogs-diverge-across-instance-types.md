Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-list-instance-type-details
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-list-instance-type-details opensearch-catalog-describe-packages opensearch-catalog-describe-reserved-instance-offerings opensearch-catalog-get-package-version-history
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|ListInstanceTypeDetails|2xx->2xx|$.InstanceTypeDetails[*]
Issue-Key: opensearch|DescribePackages|2xx->2xx|$.PackageDetailsList[*]
Issue-Key: opensearch|DescribeReservedInstanceOfferings|2xx->2xx|$.ReservedInstanceOfferings[*]
Issue-Key: opensearch|GetPackageVersionHistory|2xx->2xx|$.PackageVersionHistoryList[*]
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageID
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageVersionHistoryList
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 5cfd9831e7fc52cd0c8ef75ad3e9657b51d252a0

# opensearch published reference catalogs diverge across instance types, packages, offerings and version history

> _Note: this issue was identified against the code base at commit `5cfd9831e7fc52cd0c8ef75ad3e9657b51d252a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypeDetails

## Description
Nine net-new divergence clusters on the opensearch read-only reference surface. Every one is a separate replay key and all nine must be closed; cause 9 is a status divergence (200 -> 400) spanning 88 recorded steps, which is why this issue is HIGH.

Cause 1 of 9: ListInstanceTypeDetails serves a substituted instance-type list (fixture opensearch-catalog-list-instance-type-details, step task#1, 5 steps affected).
  AWS: Smithy (com.amazonaws.opensearch): ListInstanceTypeDetails, GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}, output InstanceTypeDetails -> list of InstanceTypeDetails {InstanceType (enum OpenSearchPartitionInstanceType), EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled, InstanceRole, AvailabilityZones}. Membership and ordering are recorded behavior only: AWS returns the published supported-type rows for the requested engine version, each with the roles that type can take.
  Emulator: answers 200 with a list that diverges at ~60 positions. Where the recording has 'm7i.2xlarge.search' / InstanceRole [data, master, coordinator] the emulator serves 'ultrawarm1.xlarge.search' / [ultrawarm]; where it has 'r7i.12xlarge.search' the emulator serves 'r5.12xlarge.search'; where it has 'c7i.16xlarge.search' / [data, master] it serves 'c5.4xlarge.search' / [data, master, coordinator]; where it has 'i7i.4xlarge.search' / [data] it serves 'm5.24xlarge.search'.
  Why: a client enumerating supported types for a version is given a different set than the service accepts — an UltraWarm-only row appears among data/master rows, current-generation types are missing, and a type chosen from the list may be refused by CreateDomain.
  Fix: the operation's state — the seeded instance-type catalog and the per-engine-version projection applied to it.
  Traces: opensearch-catalog-list-instance-type-details#task#1.

Cause 2 of 9: the same list diverges on the next request variant (fixture opensearch-catalog-list-instance-type-details, step task#6).
  AWS: as cause 1.
  Emulator: 200 with rows substituted again — recorded 'm7i.2xlarge.search' served as 'r4.2xlarge.search' / [data, master], recorded 'r7i.12xlarge.search' served as 'r4.large.search', recorded 'c7i.16xlarge.search' served as 'c4.xlarge.search', recorded 'i7i.4xlarge.search' served as 'r3.xlarge.search'; ~54 indices diverge.
  Why: as cause 1, for the request shape this step exercises.
  Fix: as cause 1; this is a distinct replay key and must be re-replayed on its own.
  Traces: opensearch-catalog-list-instance-type-details#task#6.

Cause 3 of 9: the same list diverges on the AdvancedSecurityEnabled=false variant (fixture opensearch-catalog-list-instance-type-details, step task#7, 6 steps affected).
  AWS: as cause 1; AdvancedSecurityEnabled is reported per row.
  Emulator: 200 with the same substitutions under AdvancedSecurityEnabled false — recorded 'm7i.2xlarge.search' served as 'r4.2xlarge.search', recorded 'r7i.12xlarge.search' as 'r4.large.search', recorded 'c7i.16xlarge.search' as 'c4.xlarge.search'; ~47 indices diverge.
  Fix: as cause 1.
  Traces: opensearch-catalog-list-instance-type-details#task#7.

Cause 4 of 9: the same list diverges on the last request variant (fixture opensearch-catalog-list-instance-type-details, step task#13, 3 steps affected).
  AWS: as cause 1.
  Emulator: 200 with the same substituted rows; ~51 indices diverge.
  Fix: as cause 1.
  Traces: opensearch-catalog-list-instance-type-details#task#13.

Cause 5 of 9: DescribePackages omits the per-row Available* block for published packages (fixture opensearch-catalog-describe-packages, step task#1).
  AWS: Smithy: DescribePackages, POST /2021-01-01/packages/describe, output PackageDetailsList. Each PackageDetails in the recording carries AvailablePackageVersion, AvailablePluginProperties (PluginProperties {Name, Description, Version, ClassName, UncompressedSizeInBytes}) and AvailablePackageConfiguration (PackageConfiguration {LicenseRequirement, LicenseFilepath, ConfigurationRequirement, RequiresRestartForConfigurationUpdate}) alongside PackageID/PackageName/PackageType/PackageDescription/PackageStatus/CreatedAt/LastUpdatedAt/EngineVersion/PackageOwner — recorded behavior only for which members are populated for an AWS-published package.
  Emulator: answers 200, but every one of the 92 PackageDetailsList rows fails to match the recorded row for the same PackageID. For pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673 ('babel-street-match') the recording carries AvailablePackageVersion 'v2', AvailablePluginProperties with Version '2.17.0.1' and UncompressedSizeInBytes 8099290254, and an AvailablePackageConfiguration block; the emulator's row for that same PackageID is served without them.
  Why: a client that reads AvailablePackageVersion to decide whether an associated package can be updated, or AvailablePackageConfiguration to learn whether a restart is required, gets nothing to read and concludes no newer version or configuration exists.
  Fix: the operation's state and its response projection — the seeded package catalog must carry the available-version/plugin/configuration block, and DescribePackages must project it.
  Traces: opensearch-catalog-describe-packages#task#1.

Cause 6 of 9: DescribeReservedInstanceOfferings serves an emulator-minted offering catalog (fixture opensearch-catalog-describe-reserved-instance-offerings, step task#1).
  AWS: Smithy: DescribeReservedInstanceOfferings, GET /2021-01-01/opensearch/reservedInstanceOfferings, output ReservedInstanceOfferings -> list of ReservedInstanceOffering {ReservedInstanceOfferingId (GUID, length 36, pattern ^\p{XDigit}{8}-\p{XDigit}{4}-\p{XDigit}{4}-\p{XDigit}{4}-\p{XDigit}{12}$), InstanceType, Duration, FixedPrice, UsagePrice, CurrencyCode, PaymentOption (enum), RecurringCharges}. The offerings are AWS-published price-list data, not per-account state, so the pairing of offering id with instance type, term, payment option and the price members is recorded behavior that must be served, not derived.
  Emulator: answers 200 but every one of the ~1488 rows diverges. The recorded head row is {ReservedInstanceOfferingId '00787c52-292d-465f-81d8-beb2fca1e90b', InstanceType 'c7i.xlarge.search', Duration 94608000, PaymentOption 'ALL_UPFRONT', FixedPrice 3602.673, UsagePrice 0.0, RecurringCharges [{0.0, 'Hourly'}]}; the emulator serves {ReservedInstanceOfferingId '0002502b-2194-514b-8318-652bc23750c4', InstanceType 'oi2.16xlarge.search', Duration 94608000, PaymentOption 'NO_UPFRONT', FixedPrice 0.0, UsagePrice 2.6624}. The emulator's offering ids are also version-5-shaped UUIDs derived from the row, where the recorded catalog carries version-4 GUIDs, which is the signature of a synthesized rather than served catalog.
  Why: a client pricing a reservation reads a fabricated rate card — a NO_UPFRONT row where AWS offers ALL_UPFRONT, a different instance type under the same list position, and an offering id that does not exist, so a follow-on PurchaseReservedInstanceOffering with an id taken from a real price list finds nothing.
  Fix: the operation's state — serve the recorded reserved-instance offering catalog instead of synthesizing offerings (and their ids) from the instance-type table.
  Traces: opensearch-catalog-describe-reserved-instance-offerings#task#1.

Cause 7 of 9: GetPackageVersionHistory reports a fixed PluginProperties.UncompressedSizeInBytes instead of the version's own size (fixture opensearch-catalog-get-package-version-history, step task#1).
  AWS: Smithy: GetPackageVersionHistory, GET /2021-01-01/packages/{PackageID}/history, output PackageVersionHistoryList -> PackageVersionHistory {PackageVersion, CommitMessage, CreatedAt, PluginProperties, PackageConfiguration}; PluginProperties.UncompressedSizeInBytes is documented as "The uncompressed size of the plugin", i.e. that version's actual size.
  Emulator: answers 200 but serves PluginProperties.UncompressedSizeInBytes 268435456 (256 MiB, a constant) for every history row, where the recording carries the version's own size — 8099290254 for v2 of pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673. All other members of the row (PackageVersion, CommitMessage, CreatedAt, ClassName, Description, PackageConfiguration) match.
  Why: a client sizing a package upload or checking a plugin against a size budget is told every version is exactly 256 MiB, so size-based decisions are uniformly wrong.
  Fix: the operation's state/serializer — carry the per-version uncompressed size on the stored package version instead of emitting a constant.
  Traces: opensearch-catalog-get-package-version-history#task#1.

Cause 8 of 9: GetPackageVersionHistory serves the wrong plugin Version on a history row and the row set does not line up (fixture opensearch-catalog-get-package-version-history, step task#2).
  AWS: as cause 7; PluginProperties.Version is "The version of the plugin" for that package version.
  Emulator: for the v1 row the recording carries PluginProperties.Version '2.19.0.5' and UncompressedSizeInBytes 8204697802; the emulator serves Version '2.15.0.1' and the constant 268435456. The replay additionally reports $.PackageVersionHistoryList[0] as both missing and extra, i.e. the served row at that position is not the recorded one.
  Why: a client pinning a plugin version from the history, or deciding whether a domain's associated package is current, reads a plugin version the package never had.
  Fix: as cause 7, plus the ordering/identity of the history rows this operation emits.
  Traces: opensearch-catalog-get-package-version-history#task#2.

Cause 9 of 9: GetPackageVersionHistory refuses a well-formed, published PackageID with 400 instead of serving its history (fixture opensearch-catalog-get-package-version-history, step task#3; 88 recorded steps affected, task#3 through task#27 and beyond).
  AWS: Smithy: GetPackageVersionHistory.PackageID is @required @httpLabel with pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$; the operation returns 200 with PackageID and PackageVersionHistoryList. Modeled errors are AccessDeniedException (403), BaseException (400), InternalException (500), ResourceNotFoundException (409) and ValidationException (400) — a package that exists is answered 200, and a package that does not exist is answered 409 ResourceNotFoundException, never 400.
  Emulator: answers 400 with no PackageID and no PackageVersionHistoryList for PackageID 'pkg-68d12e77b00ef8112efef0da958e9ae1893578b8', which satisfies the modeled pattern and whose four-version history (v4..v1 of 'titaniam-lockbox', ClassName com.titaniamlabs.os.LockboxPlugin) the recording returns at 200.
  Why: this is a hard failure, not a cosmetic one: every walk of a published package's version history fails, and the status the client sees (400) tells it the request was malformed when it was not, so it does not retry or fall back to a not-found path. 88 recorded steps depend on it.
  Hypothesis: the package is absent from the emulator's seeded package catalog (the same catalog cause 5 reports as divergent) and the absent-package path answers 400 rather than looking the package up and answering 200, or 409 ResourceNotFoundException if genuinely absent.
  Fix: the operation's handler plus the seeded package state — the published packages the corpus reads must be in the catalog, and an id that names no package must be refused with the modeled 409 ResourceNotFoundException rather than a 400.
  Traces: opensearch-catalog-get-package-version-history#task#3 (and 87 further steps in the same fixture).

No open issue owns any of these: the replay reports owned_by empty for all nine clusters. The open opensearch issues 20261212T145606Z-opensearch-7-net-new-causes-associatepackages-refuses-an.md and 20261215T195838Z-opensearch-3-net-new-causes-a-created-package.md cover package association and package settling, not the published catalogs read here; 20261213T222712Z-es-package-catalog-reads-and-package-not-found.md is filed against the `es` service and covers its package reads, not these opensearch catalog reads.

## Evidence
Cause 1 (opensearch-catalog-list-instance-type-details#task#1, 200 vs 200): $.InstanceTypeDetails[1] expected InstanceType 'm7i.2xlarge.search' / InstanceRole ['data','master','coordinator'], got 'ultrawarm1.xlarge.search' / ['ultrawarm']; [6] expected 'r7i.12xlarge.search', got 'r5.12xlarge.search'; [9] expected 'c7i.16xlarge.search' / ['data','master'], got 'c5.4xlarge.search' / ['data','master','coordinator']; [13] expected 'i7i.4xlarge.search' / ['data'], got 'm5.24xlarge.search'. ~60 indices diverge.

Cause 2 (…#task#6, 200 vs 200): [1] expected 'm7i.2xlarge.search', got 'r4.2xlarge.search'; [6] expected 'r7i.12xlarge.search', got 'r4.large.search'; [9] expected 'c7i.16xlarge.search', got 'c4.xlarge.search'; [13] expected 'i7i.4xlarge.search', got 'r3.xlarge.search'. ~54 indices diverge.

Cause 3 (…#task#7, 200 vs 200): same substitutions with AdvancedSecurityEnabled false; ~47 indices diverge.

Cause 4 (…#task#13, 200 vs 200): same substitutions; ~51 indices diverge.

Cause 5 (opensearch-catalog-describe-packages#task#1, 200 vs 200): $.PackageDetailsList[0] expected {'PackageID': 'pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673', 'AvailablePackageVersion': 'v2', 'AvailablePluginProperties': {'Name': 'babel-street-match', 'Version': '2.17.0.1', 'ClassName': 'com.basistech.rni.os.plugin.RNIPlugin', 'UncompressedSizeInBytes': 8099290254, ...}, 'AvailablePackageConfiguration': {'LicenseRequirement': 'REQUIRED', 'LicenseFilepath': 'bt_root/rlp/rlp/licenses/rlp-license.xml', 'ConfigurationRequirement': 'OPTIONAL', 'RequiresRestartForConfigurationUpdate': True}, 'EngineVersion': 'OpenSearch_2.17', ...}; got the same PackageID/PackageName/PackageType/PackageDescription/PackageStatus/CreatedAt without those members. All 92 rows ([0]..[91]) reported divergent.

Cause 6 (opensearch-catalog-describe-reserved-instance-offerings#task#1, 200 vs 200): $.ReservedInstanceOfferings[0] expected {'ReservedInstanceOfferingId': '00787c52-292d-465f-81d8-beb2fca1e90b', 'InstanceType': 'c7i.xlarge.search', 'Duration': 94608000, 'FixedPrice': 3602.673, 'UsagePrice': 0.0, 'PaymentOption': 'ALL_UPFRONT', 'RecurringCharges': [{'RecurringChargeAmount': 0.0, 'RecurringChargeFrequency': 'Hourly'}], 'CurrencyCode': 'USD'}, got {'ReservedInstanceOfferingId': '0002502b-2194-514b-8318-652bc23750c4', 'InstanceType': 'oi2.16xlarge.search', 'Duration': 94608000, 'FixedPrice': 0.0, 'UsagePrice': 2.6624, 'PaymentOption': 'NO_UPFRONT', 'RecurringCharges': [{'RecurringChargeAmount': 2.6624, 'RecurringChargeFrequency': 'Hourly'}]}; [1] expected 'or1.12xlarge.search' NO_UPFRONT, got 'm4.4xlarge.search' ALL_UPFRONT FixedPrice 7241.67. Divergent across ~1488 rows ([0]..[1487]).

Cause 7 (opensearch-catalog-get-package-version-history#task#1, 200 vs 200): $.PackageVersionHistoryList[0] expected PluginProperties.UncompressedSizeInBytes 8099290254 (Version '2.17.0.1'), got 268435456.

Cause 8 (…#task#2, 200 vs 200): $.PackageVersionHistoryList[0] expected PluginProperties {'Version': '2.19.0.5', 'UncompressedSizeInBytes': 8204697802}, got {'Version': '2.15.0.1', 'UncompressedSizeInBytes': 268435456}; the same index reported both missing and extra.

Cause 9 (…#task#3, expected 200, got 400): $.PackageID expected 'pkg-68d12e77b00ef8112efef0da958e9ae1893578b8', got None; $.PackageVersionHistoryList expected the four-version history of 'titaniam-lockbox' (v4 1.5.8_28, v3 1.5.7_26, v2 1.4.5_7 with CommitMessage 'Version 1.4.5 of the plugin deprecates the index.codec setting', v1), got None. affected_count 88.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Causes 1-4: replay fixture `opensearch-catalog-list-instance-type-details`, steps `task#1`, `task#6`, `task#7`, `task#13` — GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}; compare $.InstanceTypeDetails element-by-element with the recorded list.
3. Cause 5: replay fixture `opensearch-catalog-describe-packages`, step `task#1` — POST /2021-01-01/packages/describe; check each PackageDetailsList row for AvailablePackageVersion / AvailablePluginProperties / AvailablePackageConfiguration.
4. Cause 6: replay fixture `opensearch-catalog-describe-reserved-instance-offerings`, step `task#1` — GET /2021-01-01/opensearch/reservedInstanceOfferings; compare ReservedInstanceOfferings rows with the recorded catalog.
5. Causes 7-8: replay fixture `opensearch-catalog-get-package-version-history`, steps `task#1` and `task#2` — GET /2021-01-01/packages/{PackageID}/history; compare PluginProperties.Version and UncompressedSizeInBytes.
6. Cause 9: replay the same fixture from step `task#3` onward — GET /2021-01-01/packages/pkg-68d12e77b00ef8112efef0da958e9ae1893578b8/history; the emulator answers 400 where the recording answers 200 with the package's version history.
