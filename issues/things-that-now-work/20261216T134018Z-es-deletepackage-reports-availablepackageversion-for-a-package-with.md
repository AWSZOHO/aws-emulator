Issue-Source: trace-sweep-divergence
Issue-Trace: es-create-package-bucket-name-length-bounds
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-create-package-bucket-name-length-bounds es-package-description-length-bound
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|DeletePackage|2xx->2xx|$.PackageDetails.AvailablePackageVersion
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: c650a5b4452bbfecb4e1c6cdbe6a46704cd69ea6

# es DeletePackage reports AvailablePackageVersion for a package with no available version

> _Note: this issue was identified against the code base at commit `c650a5b4452bbfecb4e1c6cdbe6a46704cd69ea6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeletePackage

## Description
One net-new cause on the elasticsearchservice (es) package surface: the PackageDetails the DeletePackage response projects publishes an AvailablePackageVersion for a package that never had a version become available, where AWS publishes that member as null/absent.

Cause 1 of 1: DeletePackage populates PackageDetails.AvailablePackageVersion on a package deleted without any package version having been made available (fixture es-create-package-bucket-name-length-bounds, step task#7; cluster also covers es-package-description-length-bound#task#6).
AWS: Smithy (com.amazonaws.elasticsearchservice): DeletePackage, DELETE /2015-01-01/packages/{PackageID}, success code 200, output PackageDetails; PackageDetails.AvailablePackageVersion targets PackageVersion and carries no documentation and no constraints, so the rule here is recorded behavior only. The recording shows the lifecycle 'CreatePackage from an S3 source, then DeletePackage, with no UpdatePackage/version promotion in between' answering status 200 with PackageDetails whose AvailablePackageVersion is null — the member is simply not populated, because no package version has become available to associate. (Compare the other recorded lifecycle, create+update+delete, where AWS reports the single available version; the requirement is that the member reflects the version actually available, with no available version reported as null, never a counter's current value.)
Emulator: the same step answers 200 but with $.PackageDetails.AvailablePackageVersion = 'v1' — replay reports '$.PackageDetails.AvailablePackageVersion: type_mismatch (expected None, got 'v1')'. The emulator appears to treat package creation itself as minting an available version 'v1' and projects it into the delete response. (Hypothesis: the package state initialises the available-version counter at creation rather than on the first version promotion, and the DeletePackage PackageDetails projection reads that counter unconditionally.)
Why: AvailablePackageVersion is the value a client pins when it associates a package with a domain or when it records what was deleted. A client reading this response is told a version 'v1' was available for a package for which AWS never made one available, so a retry/rollback flow that re-creates the package and associates the version it read back names a version that does not exist on AWS, and a client that distinguishes 'no version yet' (null) from 'a version exists' takes the wrong branch. Because the member is typed as present rather than null, strict deserialisers and null-checks on the response also diverge.
Fix: the package-version bookkeeping in the es service crate's package state (an available version must only exist once a version has been promoted, not at CreatePackage time) and the DeletePackage handler's PackageDetails projection, which must leave AvailablePackageVersion unset when no version is available.
Traces: es-create-package-bucket-name-length-bounds#task#7, es-package-description-length-bound#task#6.

Not covered by an open issue: the replay marked this cluster with an empty owned_by and no blocking stub. Open es issue 20261212T031317Z-es-domain-and-package-write-responses-report-values.md (its cause 3) reports a RELATED but different DeletePackage AvailablePackageVersion fault — an over-advanced version on the create+update+delete lifecycle ('v2' where AWS reports 'v1', fixtures es-package-version-history-lifecycle#task#11 / opensearch-dictionary-package-revisions#task#11) — and carries none of this cluster's replay keys; this cluster is the create+delete lifecycle where AWS reports no available version at all. A fixer should reconcile both in the same package-version bookkeeping.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 28 fixtures replayed, 280 steps, 131 passed, 149 mismatched, score 46.8%).

Cause 1 — es-create-package-bucket-name-length-bounds#task#7, DeletePackage, expected status 200 / actual status 200, divergence_key 'service=es|DeletePackage|status=200->200|keys=$.PackageDetails.AvailablePackageVersion':
  $.PackageDetails.AvailablePackageVersion: type_mismatch (expected None, got 'v1')
Cluster affects 2 steps: es-create-package-bucket-name-length-bounds#task#7 and es-package-description-length-bound#task#6 — i.e. both recorded create-then-delete package sequences, so this is the lifecycle's behaviour and not one fixture's value.

Model evidence (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json): DeletePackage input PackageID (httpLabel, required), output PackageDetails, DELETE /2015-01-01/packages/{PackageID} code 200; structure PackageDetails member AvailablePackageVersion -> PackageVersion, undocumented and unconstrained (ErrorDetails is documented 'Null otherwise.', showing the model does leave such members null). Nothing in the model requires the member to be populated, so the recorded null is the requirement.

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus) and inspect fixture es-create-package-bucket-name-length-bounds, step task#7 (and es-package-description-length-bound, step task#6).
3. POST /2015-01-01/packages (CreatePackage) to create a package from an S3 source, WITHOUT any subsequent UpdatePackage or version promotion.
4. DELETE /2015-01-01/packages/{PackageID} (DeletePackage) for that package.
5. Read PackageDetails.AvailablePackageVersion from the 200 response: the emulator reports 'v1' where AWS reports the member as null/absent, because no package version had become available.
