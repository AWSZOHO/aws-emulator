Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-repository-created-time-epoch-ms
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-repository-created-time-epoch-ms
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|ListRepositories|2xx->2xx|$.repositories[*].createdTime
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 2eb4382510d43ca3b315ab9e1bcd624eda921cf7

# CodeArtifact ListRepositories createdTime serialized with sub-millisecond precision

> _Note: this issue was identified against the code base at commit `2eb4382510d43ca3b315ab9e1bcd624eda921cf7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRepositories

## Description
ONE cause.

Cause 1 of 1: ListRepositories emits $.repositories[*].createdTime (RepositorySummary.createdTime) as an epoch-seconds JSON number carrying the full precision of the host clock (seven fractional digits, i.e. microseconds). Fixture codeartifact-repository-created-time-epoch-ms, step task#4.

AWS: Smithy (services/service-com-amazonaws-codeartifact-codeartifactcontrolplaneservice): ListRepositories -> ListRepositoriesResult.repositories -> RepositorySummaryList -> RepositorySummary.createdTime targets shape `Timestamp` (type timestamp), documented as 'A timestamp that represents the date and time the repository was created.'; the service protocol is restJson1 with the default epoch-seconds timestamp format, so the member is a JSON number of epoch seconds. Recorded behavior: AWS emits epoch seconds with at most MILLISECOND precision, i.e. at most three fractional digits -- the same corpus records a non-asserted AWS timestamp, publishedTime 1796318537.046, with exactly three fractional digits. The corpus therefore asserts the SHAPE of this member ('<shaped-not-asserted>') rather than an absolute instant, because the instant differs per run while the fractional-digit budget does not.

Emulator: serializes the raw host clock, producing seven fractional digits (microsecond precision) for $.repositories[0].createdTime; the replayed step returned 200 with a createdTime of the form 1797192927.1949756. The fractional-digit count, not the particular instant, is the divergence.

Why: a client that round-trips the value through a millisecond-resolution timestamp type (the AWS SDKs' Instant/Date mapping) or that compares a stored createdTime from CreateRepository/DescribeRepository against the one ListRepositories returns sees a value AWS can never produce, and any shape/precision assertion on createdTime fails against the emulator while passing against AWS.

Fix: the codeartifact response-timestamp serializer path used when projecting a repository into a RepositorySummary for ListRepositories -- round or truncate every `Timestamp` member to millisecond precision before serializing, in the shared serializer rather than in the handler.

Related open issue: 20261209T220620Z-codeartifact-timestamp-members-are-serialized-with-sub-millisecond.md reports the same serializer fault, but its ten enumerated causes cover PackageGroupDescription/PackageGroupSummary (CreatePackageGroup, DescribePackageGroup, ListPackageGroups, DeletePackageGroup, UpdatePackageGroupOriginConfiguration, GetAssociatedPackageGroup, ListSubPackageGroups) and RepositoryDescription (CreateRepository, DescribeRepository, DeleteRepository). It does NOT cover RepositorySummary / ListRepositories, and the replay reports this cluster as unowned, so it is filed here.

Traces: codeartifact-repository-created-time-epoch-ms#task#4 (ListRepositories).

## Evidence
Replay of trace set simparity-wire-aws-v1, one mismatch cluster, status 200 -> 200 with only the timestamp member diverging:
- codeartifact-repository-created-time-epoch-ms#task#4 ListRepositories: $.repositories[0].createdTime expected '<shaped-not-asserted>' (epoch seconds with at most 3 fractional digits), got 1797192927.1949756 (7 fractional digits).
AWS reference precision from the same corpus (a recorded, non-asserted AWS timestamp): publishedTime 1796318537.046 -- exactly 3 fractional digits.
Expected: epoch-seconds JSON number with at most 3 fractional digits. Actual: 7 fractional digits.

## Steps to Reproduce
1. Replay fixture codeartifact-repository-created-time-epoch-ms against the emulator.
2. Inspect step task#4 (ListRepositories) response body: $.repositories[0].createdTime is an epoch-seconds number with 7 fractional digits.
3. Compare against the millisecond-precision epoch-seconds form AWS records (at most 3 fractional digits, e.g. 1796318537.046 elsewhere in the same corpus).
