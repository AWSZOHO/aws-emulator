Issue-Source: trace-sweep-divergence
Issue-Trace: es-package-version-history-lifecycle
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-package-version-history-lifecycle opensearch-dictionary-package-revisions
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|DeletePackage|2xx->2xx|$.PackageDetails.AvailablePackageVersion
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: f4f8dad1fe807d66c4d27b7cc0ae2e99f33295ef

# es DeletePackage reports the wrong AvailablePackageVersion in the deleted package's PackageDetails

> _Note: this issue was identified against the code base at commit `f4f8dad1fe807d66c4d27b7cc0ae2e99f33295ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeletePackage

## Description
1 cause.

Cause 1 of 1: the PackageDetails DeletePackage echoes carries a later AvailablePackageVersion than the one the package actually had.
  AWS: Smithy: DeletePackage DELETE /2021-01-01/packages/{PackageID}, code 200, output PackageDetails (which carries AvailablePackageVersion); modeled errors ResourceNotFoundException (409), ConflictException (409), ValidationException (400), AccessDeniedException (403), BaseException (400), InternalException (500). Recorded behavior only for the member's value: the deletion response echoes the package's state as the service held it, so AvailablePackageVersion is the version the package was actually serving at delete time — in the recorded version-history lifecycle that is the package's first available version ('v1'), not the highest version id ever minted while the history was being built.
  Emulator: it answers 200 but reports the next/highest version id instead ('v2' where AWS reports 'v1'), i.e. AvailablePackageVersion is taken from a monotonically incremented version counter rather than from the package record's available version. The same divergence appears on the dictionary-package revision lifecycle, so it is not specific to one fixture's package.
  Why: a client that records the deletion response — to log which version was in service when the package was removed, or to re-create the package at that version — stores a version the package never made available, and a test that asserts the echoed version against its own CreatePackageVersion bookkeeping fails.
  Fix: the es DeletePackage handler — project AvailablePackageVersion from the stored package record being deleted rather than from the version counter/latest-version field.
  Traces: es-package-version-history-lifecycle#task#11, opensearch-dictionary-package-revisions#task#11.

No open issue owns this step (the replay reports owned_by empty); the open package-related issue 20261219T193258Z-opensearch-2-net-new-causes-updatepackage-no-longer.md covers UpdatePackage's COPYING refusal only.

## Evidence
Replay of trace set simparity-wire-aws-v1:
- es-package-version-history-lifecycle#task#11 — DeletePackage, expected status 200 / actual 200, '$.PackageDetails.AvailablePackageVersion: value_mismatch (expected \'v1\', got \'v2\')'.
- Cluster member on the same cause: opensearch-dictionary-package-revisions#task#11 (affected_count 2).
- divergence_key: service=es|DeletePackage|status=200->200|keys=$.PackageDetails.AvailablePackageVersion
(The literals 'v1'/'v2' are the recording's values; the requirement is that the echoed AvailablePackageVersion is the deleted package's own available version.)

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Replay fixture es-package-version-history-lifecycle up to step task#11 (create the package, add its version history, then DELETE /2021-01-01/packages/{PackageID}).
3. Compare PackageDetails.AvailablePackageVersion in the DeletePackage response with the recorded response: AWS echoes the package's available version, the emulator echoes the latest minted version id.
4. Same check at step task#11 of fixture opensearch-dictionary-package-revisions.
