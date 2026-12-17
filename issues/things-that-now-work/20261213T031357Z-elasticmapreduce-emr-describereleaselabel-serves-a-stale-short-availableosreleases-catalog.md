Issue-Source: trace-sweep-divergence
Issue-Trace: elasticmapreduce-release-label-and-instance-type-catalog
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticmapreduce-release-label-and-instance-type-catalog
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->2xx|$.AvailableOSReleases[*]
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 3567652d9fcb55c5aeb3e23903421ca877ec88c1

# EMR DescribeReleaseLabel serves a stale, short AvailableOSReleases catalog

> _Note: this issue was identified against the code base at commit `3567652d9fcb55c5aeb3e23903421ca877ec88c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReleaseLabel

## Description
Cause 1 of 1: DescribeReleaseLabel returns 200 with an AvailableOSReleases list whose contents and length do not match the OS-release catalog AWS publishes for the requested release label. The whole tail of the list is shifted and short, so every element from the 13th onward names a different OS release than AWS returns, and the last element AWS returns is absent entirely.

AWS: Smithy (com-amazonaws-emr-elasticmapreduce) DescribeReleaseLabel -> DescribeReleaseLabelOutput with members ReleaseLabel: String, Applications: SimplifiedApplicationList, AvailableOSReleases: OSReleaseList, NextToken: String; errors InvalidRequestException (400) and InternalServerException (500). The model does not enumerate the catalog contents, so for the catalog itself this is recorded behavior only: the recording shows a single 200 page whose AvailableOSReleases list is the full, current set of Amazon Linux OS-release labels for that release label, ordered newest-first, and it runs to a final element at offset 45. AWS keeps that catalog current: the recorded list's newest entries are 2025-dated labels (the first divergent slot holds a 2025 label), and each slot below it holds the next-older published label with no gaps.

Emulator: the response status and envelope are right (200, ReleaseLabel and Applications compare equal), but AvailableOSReleases carries an older and shorter catalog. From offset 12 on, the emulator's element is a 2024-or-older label where AWS has a 2025 label (offset 12: emulator serves a 2024-12 label where AWS serves a 2025-08 one), and the mismatch continues down the list at offsets 12-26, 28, 30, 31, 33-35, 37, 39. The emulator's list also ends early: the element AWS returns at offset 45 has no counterpart at all. The pattern is a whole block of newer labels missing from the front-middle of the catalog, which shifts every later element up by that block's size and truncates the tail; it is not a per-element formatting difference, since offsets 0-11 compare equal.

Why: a client uses DescribeReleaseLabel to discover which OS releases it may pin for a cluster — typically to pick the newest supported OS release, or to validate an operator-supplied one before RunJobFlow. Against this emulator, that client is handed a catalog in which the newest OS releases do not exist. Code that selects AvailableOSReleases[0..n] and then asserts a specific label, or that rejects a user-supplied current OS release as unsupported, takes a branch it would never take against AWS; code that walks the list to a fixed offset reads an entirely different label than AWS returns there, silently pinning a cluster to an older OS release.

Fix: the DescribeReleaseLabel handler's backing catalog data — the static OS-release table it reads AvailableOSReleases from in the EMR service crate — is stale and missing the newest block of labels, and its tail is one element short of the published list. The handler's serializer and pagination are not implicated (status, envelope and the leading entries are correct). The table needs to be refreshed from the OS-release set AWS serves for the requested release label, preserving newest-first ordering and full length, rather than one recording's literal label strings being hardcoded for the single label this fixture requests.

Traces: elasticmapreduce-release-label-and-instance-type-catalog#task#2 (DescribeReleaseLabel, 200 vs 200, $.AvailableOSReleases[12..45]). No other open EMR issue covers this operation: the open EMR issues cover DescribeCluster projection, instance/fleet/group reads, Spark Connect session reads, identifier-refusal messages, four over-accepted inputs and security-configuration name patterns.

## Evidence
Fixture elasticmapreduce-release-label-and-instance-type-catalog, step task#2, service elasticmapreduce, operation DescribeReleaseLabel. Verdict mismatch; expected_status 200, actual_status 200 — the divergence is entirely in the response body, member $.AvailableOSReleases.

Diverging offsets reported by the replay: $.AvailableOSReleases[12], [13], [14], [15], [16], [17], [18], [19], [20], [21], [22], [23], [24], [25], [26], [28], [30], [31], [33], [34], [35], [37], [39], [45].

Examples of the shift (expected = recorded AWS response, got = emulator):
  [12] expected {'Label': '2.0.20250818.2'}  got {'Label': '2.0.20241217.0'}
  [13] expected {'Label': '2.0.20250808.1'}  got {'Label': '2.0.20241113.0'}
  [14] expected {'Label': '2.0.20250721.2'}  got {'Label': '2.0.20241031.0'}
  [20] expected {'Label': '2.0.20250414.0'}  got {'Label': '2.0.20240620.0'}
  [26] expected {'Label': '2.0.20250116.0'}  got {'Label': '2.0.20240223.0'}
  [31] expected {'Label': '2.0.20241001.0'}  got {'Label': '2.0.20231206.0'}
  [45] expected a further element, emulator list has none (list is short)

Offsets 0-11 compare equal, and ReleaseLabel / Applications compare equal, which localizes the defect to the catalog table backing AvailableOSReleases rather than to the serializer. The specific label strings above are this recording's values and are not themselves the requirement; the requirement is that the list be the current, gap-free, newest-first OS-release set of the published length for the requested release label.

## Resolution

The catalog no longer skips a stretch of a generation's history. The per-generation tables in
`services/service-com-amazonaws-emr-elasticmapreduce/src/state/release_catalog.rs` jumped from the
Amazon Linux 2 generation's 2025-09 release straight to its 2024-12 one, which is what shifted every
slot below that stretch; the releases of that stretch are now in the table (and two releases of the
Amazon Linux 2023 generation's own thin stretch with them), so the Amazon Linux 2 answer carries a
release of every quarter from the release `OSRelease$Label`'s doc names up to the generation's
current one, newest first, in the slot each release's own date gives it. The suite
`tests/all/amazon_linux_catalog_stretches.rs` pins that: it fails on the pre-fix table because
2025 Q1 and Q2 carried no release at all.

What is NOT resolved, so a later reading of this record is not misled: the replayed step still
diverges. Its first divergence moved from `$.AvailableOSReleases[12]` to `[15]` — every label this
report's evidence names is now served — and the remaining slots are recorded Amazon Linux release
labels this emulator holds no published label for (the rest of the 2025 stretch and a few of 2024).
They are not derivable: the model does not enumerate the catalog, so each one is a release-note
label that has to be read from a published source. The Amazon Linux 2023 table is likewise still
thinner than the Amazon Linux 2 one across 2026. Both are catalog-data gaps, not defects in the
handler, the ordering or the serializer, which derive the answer from these tables.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture elasticmapreduce-release-label-and-instance-type-catalog, step task#2: an EMR DescribeReleaseLabel call for the fixture's release label.
3. Observe HTTP 200 with ReleaseLabel and Applications matching the recording.
4. Compare the AvailableOSReleases list element-by-element against the recorded response: elements 0-11 agree; from element 12 onward the emulator serves an older label in each slot (e.g. 2.0.20241217.0 where AWS serves 2.0.20250818.2), the mismatch recurs through element 39, and the emulator's list has no element at the offset where the recorded list still has one (45), i.e. the emulator's list is short.
