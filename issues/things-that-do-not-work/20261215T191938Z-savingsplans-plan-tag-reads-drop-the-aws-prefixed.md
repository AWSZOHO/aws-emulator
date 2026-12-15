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
Issue-Commit: 2197e13f65f40666257da391d0b4bdd164ffd5d8

# savingsplans plan tag reads drop the aws:-prefixed system tag the recorded plan carries

> _Note: this issue was identified against the code base at commit `2197e13f65f40666257da391d0b4bdd164ffd5d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Two read paths of the savingsplans store report a Savings Plan's tag map WITHOUT the aws:-prefixed system tag the recorded plan holds. Both causes are the one tag store seen through two serializers, but they are two distinct response bodies a client reads, so both must be closed.

Cause 1 of 2: ListTagsForResource omits the plan's aws:* system tag.
  AWS: Smithy (com.amazonaws.savingsplans) ListTagsForResource -> ListTagsForResourceResponse.tags : TagMap (map<TagKey,TagValue>), HTTP 200 on POST /ListTagsForResource; the model constrains neither the key syntax nor which keys are reportable, so for the aws: prefix this is recorded behavior only: the recording answers 200 with the plan's tag map CONTAINING an aws:-prefixed system tag (key of the form aws:tag:<name>, value taken from the plan's state). AWS treats an aws:-prefixed tag as a system tag: it is reported on every tag read of the resource and a caller cannot edit or remove it. No error is involved on this path - both sides answer 200 - so the requirement is the CONTENT of the tags map: every tag the plan holds, system tags included, keyed exactly as stored.
  Emulator: answers 200 with a tags map that is missing the aws:-prefixed entry entirely (replay detail: "$.tags.aws:tag:domain: missing (expected 'prod', got None)"). The key and value shown are this recording's values filling the template; the requirement is that an aws:* system tag the plan carries is reported at all.
  Why: a client that reads a plan's tags to drive cost allocation, a tag-based filter, or a reconciliation against its own inventory sees a plan with no system tag and concludes the tag is absent - it will try to (re)apply it, mis-group the plan's cost, or report drift that does not exist. The divergence is silent: the status is 200 either way.
  Fix: the plan tag store and the paths that mutate it in services/service-com-amazonaws-savingsplans-awssavingsplan - the tag state must retain system (aws:*) tags and keep them out of reach of caller mutation. Hypothesis: UntagResource removes ANY key handed to it, including an aws:* system tag AWS refuses to let a caller remove, so a tag read after an untag in the same flow reports the system tag gone.
  Traces: savingsplans-queued-plan-delete-lifecycle#task#5 (representative) and the same fixture's task#7 - two ListTagsForResource reads of the same plan, both missing the entry.

Cause 2 of 2: DescribeSavingsPlans reports savingsPlans[].tags as an EMPTY map for the same plan.
  AWS: Smithy DescribeSavingsPlans -> DescribeSavingsPlansResponse.savingsPlans : SavingsPlanList of SavingsPlan, whose member tags : TagMap is documented "One or more tags"; HTTP 200 on POST /DescribeSavingsPlans. Recorded behavior only for the aws: prefix: the recording answers 200 with the queued-deleted plan carrying the same aws:-prefixed system tag in SavingsPlan.tags, i.e. the plan listing agrees with ListTagsForResource.
  Emulator: answers 200 with the plan element carrying "tags": {} - no entries at all - while every other substantive member of the element (savingsPlanId, savingsPlanArn, offeringId, description, state queued-deleted, savingsPlanType, paymentOption, productTypes, currency, commitment, upfrontPaymentAmount, recurringPaymentAmount, termDurationInSeconds) matches.
  Why: the plan-listing call is how a client enumerates its estate; a tag map that is empty there makes the plan invisible to any tag-keyed selection, and it also disagrees with nothing else the client can consult, so the client cannot tell the tag was dropped rather than never set.
  Fix: the same plan tag state, read through the DescribeSavingsPlans projection (the SavingsPlan serializer in this crate's ops/describe_savings_plans.rs and the plan record in src/state.rs).
  Traces: savingsplans-queued-plan-delete-lifecycle#task#11.

NOT filed here, for the record: the same element's start / end / returnableUntil differ between the recording and the replay purely because the two ran at different wall-clock times (recorded 2026-09-08.. vs replayed 2027-04-04..). Those are per-run clock values, not a requirement, and no issue is filed for them.

No existing open issue names savingsplans; a search of the open issue list for "savingsplans" returns nothing, so this is net-new.

## Evidence
Replay of fixture savingsplans-queued-plan-delete-lifecycle (trace set simparity-wire-aws-v1), emulator up (/__admin/health 200):

Cause 1 - step task#5, operation ListTagsForResource, verdict mismatch, expected_status 200 / actual_status 200:
  detail: $.tags.aws:tag:domain: missing (expected 'prod', got None)
  divergence_key: service=savingsplans|ListTagsForResource|status=200->200|keys=$.tags.aws:tag:domain
  affected (same cluster): savingsplans-queued-plan-delete-lifecycle#task#5, savingsplans-queued-plan-delete-lifecycle#task#7
  Expected body: {"tags": {"aws:tag:domain": "prod"}}  Actual body: tags without that key.

Cause 2 - step task#11, operation DescribeSavingsPlans, verdict mismatch, expected_status 200 / actual_status 200:
  detail: $.savingsPlans[0]: missing
  expected element (abridged): {... 'savingsPlanId': '552ccca8-...', 'state': 'queued-deleted', 'tags': {'aws:tag:domain': 'prod'}, 'commitment': '0.00100000', 'upfrontPaymentAmount': '8.76000000', 'termDurationInSeconds': 31536000 ...}
  actual element  (abridged): {... 'savingsPlanId': '552ccca8-...', 'state': 'queued-deleted', 'tags': {}, 'commitment': '0.00100000', 'upfrontPaymentAmount': '8.76000000', 'termDurationInSeconds': 31536000 ...}
  Secondary observation only (not claimed as the requirement): the recorded element renders ec2InstanceFamily, region and properties as explicit nulls where the emulator omits the members.

Source read while classifying: src/ops/list_tags_for_resource.rs:163-165 serialises plan.tags verbatim; src/ops/tag_resource.rs:176 merges via Plan::merge_tags; src/state.rs:744-770 check_tags enforces only lengths/count (no aws: handling at all); src/ops/untag_resource.rs:159 + src/state.rs:2217 Plan::remove_tags delete any key the caller names, with no system-tag protection.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus (trace set simparity-wire-aws-v1).
2. Fixture savingsplans-queued-plan-delete-lifecycle, step task#5: POST /ListTagsForResource with the queued plan's ARN -> 200, but the response tags map has no aws:tag:<name> entry (the recording has aws:tag:domain = prod). Step task#7 repeats the same read with the same result.
3. Step task#11: POST /DescribeSavingsPlans for the same plan -> 200 with savingsPlans[0].tags == {} where the recording carries the aws:-prefixed tag.
4. Compare both bodies with the recorded responses: every other member of the plan matches; only the system tag is absent.
