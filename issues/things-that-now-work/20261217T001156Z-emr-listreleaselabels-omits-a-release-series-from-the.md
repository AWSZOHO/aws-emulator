Issue-Source: trace-sweep-divergence
Issue-Trace: emr-catalog-list-release-labels
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-catalog-list-release-labels
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr|ListReleaseLabels|2xx->2xx|$.ReleaseLabels[*]
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 0f2ab5ef8f2dbdad7d1044c17c171e0754898b69

# EMR ListReleaseLabels omits a release series from the catalog it serves

> _Note: this issue was identified against the code base at commit `0f2ab5ef8f2dbdad7d1044c17c171e0754898b69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReleaseLabels

## Description
Cause 1 of 1: ListReleaseLabels returns a catalog that is missing an entry real EMR serves, so the page it returns is short.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) ListReleaseLabels(Filters: ReleaseLabelFilter, NextToken, MaxResults @range 1..100) -> output ReleaseLabels: StringList, NextToken; errors InvalidRequestException (400), InternalServerException (500); @paginated(inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults). The catalog's CONTENTS are recorded behavior only: the recording's successful 200 response lists, in order, the release labels the filtered query matches, and the emulator must serve that same list for the same filter.
Emulator: HTTP 200, but the list it serves is shorter than the recorded one -- the element at the position the recording fills is absent (the recording's third entry, a label from the `emr-spark-*` series, has no counterpart in the emulator's list at all). The status is right; the payload is incomplete.
Why: ListReleaseLabels is the discovery call a client uses to choose a release label before RunJobFlow. A label that the emulator never lists cannot be discovered, so a client that enumerates the catalog and picks from it will never select that series, and a client that asserts a known label is present concludes the series does not exist in this partition. Because the operation is paginated on `MaxResults`, a short list also shifts every subsequent page boundary relative to AWS.
Fix: the EMR crate's release-label catalog data and the ListReleaseLabels handler that filters and pages over it -- the catalog must carry the full set of labels, including the `emr-spark-*` series, for the fixture's filter.
Traces: emr-catalog-list-release-labels#task#5.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: steps_total 856, steps_passed 772, steps_mismatched 82, score_pct 90.2, emulator_up true, bootstrap_signal false, divergence_count 54). This cluster is net-new: empty `stub_path`, empty `owned_by`.

1. emr-catalog-list-release-labels#task#5 ListReleaseLabels, 200->200: `$.ReleaseLabels[2]: missing (expected 'emr-spark-8.2.0', got None)`; divergence_key service=emr|ListReleaseLabels|status=200->200|keys=$.ReleaseLabels[2]; affected_count 1; service token reported as `emr`. The specific label string shows which series is missing; the requirement is that the emulator's catalog reproduce the recorded list for the fixture's filter, not that this one version string be hard-coded.

## Steps to Reproduce
Boot the emulator and replay this step from wire trace set simparity-wire-aws-v1 (service token `emr`):
1. emr-catalog-list-release-labels#task#5 -- ListReleaseLabels with the fixture's filter; assert 200 and that `ReleaseLabels` has the same length, order and members as the recording, including the `emr-spark-*` entry at index 2 that the emulator currently omits.
