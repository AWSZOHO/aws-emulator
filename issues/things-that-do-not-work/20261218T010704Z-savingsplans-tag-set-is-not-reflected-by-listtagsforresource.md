Issue-Source: trace-sweep-divergence
Issue-Trace: savingsplans-queued-plan-delete-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: savingsplans-queued-plan-delete-lifecycle
Issue-Shape-Id: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Key: savingsplans|ListTagsForResource|2xx->2xx|$.tags.aws:tag:domain
Issue-Key: savingsplans|DescribeSavingsPlans|2xx->2xx|$.savingsPlans[*]
Issue-Finder-Service: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Trace-Services: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Commit: 3622d3dbd60a55e5fe8b9696d6f352617f7386df

# savingsplans tag set is not reflected by ListTagsForResource or DescribeSavingsPlans

> _Note: this issue was identified against the code base at commit `3622d3dbd60a55e5fe8b9696d6f352617f7386df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Two divergences in the savingsplans wire corpus, both on the same root cause: the tag set a Savings Plan carries is not reported back on either of the two surfaces that expose it. Both are read-back failures on a plan the fixture has tagged; the write itself answers 200.

Cause 1 of 2: ListTagsForResource returns a tag map that omits the plan's tags.
AWS: ListTagsForResource answers 200 with `tags` (TagMap: map<TagKey,TagValue>) holding EVERY tag currently associated with the named savingsplan ARN — the tags supplied in CreateSavingsPlan.tags, the ones merged by TagResource, minus the keys removed by UntagResource, and including the service-generated keys in the reserved `aws:` namespace. Smithy: ListTagsForResource.output.tags -> TagMap; input resourceArn -> SavingsPlanArn @pattern ^arn:aws:[a-z]+:([a-z]{2}-[a-z]+-\d{1}|):(\d{12}):savingsplan/<uuid>$; errors ResourceNotFoundException (404), ValidationException (400). The recorded response for this step is a 200 whose `tags` map carries the key `aws:tag:domain` with the value the plan was tagged with (`prod` in the recording — the key/value pair comes from the fixture's own tagging request, not from this one run).
Emulator: answers 200 but with that key absent from `$.tags` — the replayed step reports `$.tags.aws:tag:domain: missing (expected 'prod', got None)`. It recurs on the second read of the same plan later in the fixture (task#7), so this is a persistent empty/partial tag set, not a timing artefact.
Why: a client that tags a plan and then reads the tags back — cost-allocation tooling, a Terraform/CDK refresh, any tag-driven inventory — sees the tag it just wrote as absent, so it re-applies it forever or concludes the resource is untagged and skips it. Tag-based policy decisions are made on a tag set the emulator says is empty.
Fix: the tag persistence/projection path for a savings plan: the plan record's `tags` field in service state and whichever write populates it (CreateSavingsPlan.tags on purchase, TagResource's merge) — the per-operation read handlers themselves simply clone `plan.tags`, so the gap is upstream of them, in what is stored. Hypothesis: a tag key in the reserved `aws:`-prefixed namespace is dropped (or never applied) on the write side, since nothing in the read path filters keys.
Traces: savingsplans-queued-plan-delete-lifecycle#task#5 (representative), same cluster also at savingsplans-queued-plan-delete-lifecycle#task#7.

Cause 2 of 2: DescribeSavingsPlans reports the plan with an empty `tags` map.
AWS: DescribeSavingsPlans answers 200 with `savingsPlans` (SavingsPlanList), and each SavingsPlan member carries `tags` (TagMap) holding the plan's current tag set — the same set ListTagsForResource returns for that plan's ARN. Smithy: DescribeSavingsPlans output savingsPlans -> SavingsPlanList, SavingsPlan.tags -> TagMap. The recorded response shows the queued-deleted plan with `tags` containing `aws:tag:domain`.
Emulator: answers 200 and returns the plan with `tags: {}`. Every other field of the record that is a requirement matches (savingsPlanId, savingsPlanArn, offeringId, description, state `queued-deleted`, savingsPlanType, paymentOption, productTypes, currency, commitment, upfrontPaymentAmount, recurringPaymentAmount, termDurationInSeconds). The only other differences in that object are `start`, `end` and `returnableUntil`, which are clock-derived per-run instants and are NOT part of this report.
Why: the describe surface is where a client enumerates plans and partitions them by tag; with `tags` always empty, tag filters and cost attribution over DescribeSavingsPlans results match nothing.
Fix: same component as Cause 1 — the stored tag set on the plan record; DescribeSavingsPlans' serializer renders whatever the record holds, so fixing the write fixes both surfaces. Verify both reads after the change.
Traces: savingsplans-queued-plan-delete-lifecycle#task#11.

Not covered by the one open savingsplans issue (20261216T055402Z-savingsplans-describesavingsplanrates-serves-a-seeded-rate-card-whose.md), which is about the DescribeSavingsPlanRates rate card and carries no tag-related replay key.

## Evidence
Replay of trace set simparity-wire-aws-v1 (6 fixtures, 27 steps, 23 passed, 4 mismatched, score 85.2%).

Cause 1 — fixture savingsplans-queued-plan-delete-lifecycle, step task#5, operation ListTagsForResource, verdict mismatch, expected_status 200 / actual_status 200:
  detail: "$.tags.aws:tag:domain: missing (expected 'prod', got None)"
  affected: savingsplans-queued-plan-delete-lifecycle#task#5, savingsplans-queued-plan-delete-lifecycle#task#7
  Expected body shape: {"tags": {"aws:tag:domain": "<value the plan was tagged with>"}}
  Actual body shape:   {"tags": {}}  (key absent)

Cause 2 — fixture savingsplans-queued-plan-delete-lifecycle, step task#11, operation DescribeSavingsPlans, verdict mismatch, expected_status 200 / actual_status 200:
  detail: "$.savingsPlans[0]: missing (expected {... 'state': 'queued-deleted', 'tags': {'aws:tag:domain': 'prod'} ...}, got {... 'state': 'queued-deleted', 'tags': {} ...})"
  Expected savingsPlans[0].tags: a map carrying the plan's tag key(s)
  Actual savingsPlans[0].tags:   {}
  Excluded from this finding as per-run clock values: start, end, returnableUntil.

Status and error code: both steps answer the modelled success status 200, so no status or error-code divergence is claimed; the divergence is in the body's tag map only. No stub_path and no owned_by on either cluster.

## Steps to Reproduce
1. git clone the emulator repo and boot the emulator built from it.
2. Replay fixture savingsplans-queued-plan-delete-lifecycle from trace set simparity-wire-aws-v1.
3. The fixture purchases a Savings Plan, tags it, and queues it for deletion.
4. Step task#5 (ListTagsForResource on the plan ARN) answers 200 with an empty `tags` map instead of the map containing the tag the fixture applied; step task#7 repeats the same read with the same result.
5. Step task#11 (DescribeSavingsPlans) answers 200 with savingsPlans[0].tags == {} instead of the plan's tag map.
6. Equivalent by hand: CreateSavingsPlan (or TagResource) with tags {"aws:tag:domain": "prod"} on the plan ARN, then ListTagsForResource and DescribeSavingsPlans for that plan — both come back with no tags.
