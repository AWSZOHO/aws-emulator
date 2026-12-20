Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact__events.copy-naming-a-missing-source-version-rejected-and-emits-no-destination-event codeartifact__events.dispose-with-a-mismatched-expected-status-rejected-and-emits-no-event codeartifact__events.generic-version-create-archive-delete-each-emit-one-state-change-event
Issue-Key: codeartifact__events.copy-naming-a-missing-source-version-rejected-and-emits-no-destination-event|run#30|AssertionError|assert refused["successfulVersions"] == {}, (
Issue-Key: codeartifact__events.dispose-with-a-mismatched-expected-status-rejected-and-emits-no-event|run#29|AssertionError|assert mixed["successfulVersions"] == {}, (
Issue-Key: codeartifact__events.generic-version-create-archive-delete-each-emit-one-state-change-event|run#41|AssertionError|assert c["changes"] == {"assetsAdded": 1, "assetsRemoved": 0, "assetsUpdated": 0,
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# codeartifact__events: batch package-version writes ignore per-version preconditions and the Created event reports metadataUpdated false (3 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyPackageVersions

## Description
Cause 1 of 3: CopyPackageVersions copies a version the source repository does not hold.
AWS: recorded behavior only for the batch semantics (the model has no per-version precondition trait). A copy naming a version that does not exist in the source repository reports that version under failedVersions and leaves successfulVersions empty; nothing is written in the destination repository and no 'CodeArtifact Package Version State Change' event is emitted for it.
Emulator: the copy succeeds for the named version — successfulVersions contains ['3.1.0'] — so a version that was never in the source is materialized in the destination.
Failing check: codeartifact__events.copy-naming-a-missing-source-version-rejected-and-emits-no-destination-event

Cause 2 of 3: DisposePackageVersions ignores expectedStatus.
AWS: recorded behavior only. With expectedStatus given, a version whose current status differs is reported under failedVersions and is NOT disposed; successfulVersions is empty for that call and no state-change event is emitted for the mismatched version.
Emulator: the mismatched version is disposed anyway — 'one mismatched version still let ["3.9.0"] be disposed'.
Failing check: codeartifact__events.dispose-with-a-mismatched-expected-status-rejected-and-emits-no-event

Cause 3 of 3: the Created state-change event reports changes.metadataUpdated as false.
AWS: recorded behavior only. The 'CodeArtifact Package Version State Change' event for a newly published generic version carries changes == {assetsAdded: 1, assetsRemoved: 0, assetsUpdated: 0, metadataUpdated: true, statusChanged: true}; the later Archived and Deleted events carry metadataUpdated false with statusChanged true.
Emulator: the Created event carries metadataUpdated false, so a creation is indistinguishable from a pure status change.
Failing check: codeartifact__events.generic-version-create-archive-delete-each-emit-one-state-change-event

Why: causes 1 and 2 turn documented preconditions into no-ops, so a caller using expectedStatus as an optimistic lock, or copying a list of versions it believes exist, silently mutates state AWS would refuse — and consumers of the state-change events see events AWS never sends. Cause 3 makes event consumers that branch on changes.metadataUpdated mis-classify a brand-new version.

Fix: the CopyPackageVersions and DisposePackageVersions handlers (per-version precondition evaluation and the successfulVersions/failedVersions split), and the state-change event builder that populates `changes` on publish.

Traces: the three failing checks named above.

## Evidence
Cause 1 — Expected successfulVersions == {} (the missing version under failedVersions). Actual: AssertionError: a copy naming a missing version still copied ['3.1.0'].
Cause 2 — Expected successfulVersions == {} for the batch with a mismatched expectedStatus. Actual: AssertionError: one mismatched version still let ['3.9.0'] be disposed.
Cause 3 — Expected changes == {'assetsAdded': 1, 'assetsRemoved': 0, 'assetsUpdated': 0, 'metadataUpdated': True, 'statusChanged': True}. Actual: {'assetsAdded': 1, 'assetsRemoved': 0, 'assetsUpdated': 0, 'metadataUpdated': False, 'statusChanged': True}.

## Steps to Reproduce
Cause 1: publish version A in the source repository, then CopyPackageVersions naming A and a version that does not exist; inspect successfulVersions/failedVersions and the destination repository.
Cause 2: publish a version as Published, then DisposePackageVersions with expectedStatus='Archived' for it; inspect successfulVersions and the version's status.
Cause 3: publish a generic version with one asset, subscribe a queue to the CodeArtifact Package Version State Change rule, and read the Created event's detail.changes.
