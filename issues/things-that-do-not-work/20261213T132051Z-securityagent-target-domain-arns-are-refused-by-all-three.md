Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-target-domain-tagging-and-errors
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-target-domain-tagging-and-errors
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|ListTagsForResource|2xx->4xx|$.tags
Issue-Key: securityagent|ListTagsForResource|2xx->4xx|status
Issue-Key: securityagent|TagResource|2xx->4xx|status
Issue-Key: securityagent|UntagResource|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 9764d5d3c11de80f5a96d815b50c5f7c4b19b23d

# Target-domain ARNs are refused by all three tagging operations

> _Note: this issue was identified against the code base at commit `9764d5d3c11de80f5a96d815b50c5f7c4b19b23d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
THREE causes, one shared root: the `resourceArn` -> record resolution behind the `/tags/{resourceArn}` surface resolves ONLY agent-space ARNs, so every tagging call that addresses a TARGET DOMAIN is refused with HTTP 400 instead of being served. All three must be closed.

Shared root cause (the thing to fix): `services/service-com-amazonaws-securityagent-securityagent/src/state/tags.rs` resolves a `resourceArn` through `addressed_agent_space_id`, which matches only `AGENT_SPACE_TAGGING_ARN_KINDS` (`agent-instance` / `agent-space`) and looks the id up in `self.agent_spaces`. A target-domain ARN (`arn:aws:securityagent:<region>:<account>:target-domain/<targetDomainId>`) matches no kind, so `resource_tags` / `resource_tags_mut` hand back `None` and each of the three handlers returns the shared tagging layer's refusal via `crate::scaffolded::Scaffolded::Tagging` (HTTP 400). The module's own doc comment states the gap: "The other records of this store keep the tags their create persisted, but carry no ARN of their own and report none" — but target domains DO have a caller-visible ARN (the recordings address them by it, and the same fixture family shows the service reporting `arn:aws:securityagent:<region>:<account>:target-domain/<id>`), and `CreateTargetDomain` accepts a `tags` map, so a target domain is a taggable resource whose tags must be reachable. The target-domain records must join the resolution in `state/tags.rs` (resolve a `target-domain` ARN to the stored target-domain record and hand back the `tags` map ON that record, exactly as is done for an agent space, with the same partition/vendor/region/account agreement check).

Cause 1 of 3: ListTagsForResource on a target-domain ARN is refused instead of returning the resource's tags.
AWS: Smithy: `ListTagsForResource` GET `/tags/{resourceArn}`, success code 200, `@readonly`, output member `tags` (TagMap), and the operation declares NO errors; `ResourceArn` is documented as "ARN of a taggable resource". `CreateTargetDomain` input carries `tags` (TagMap), so a target domain is one of those taggable resources. Recorded behavior: a GET on a freshly created target domain's ARN answers 200 with the tag map the create persisted (`{"purpose": "pentest"}` in this recording — the key/value are the request's values, the requirement is that the create's tags are read back), and the same read reflects a later TagResource merge and UntagResource removal.
Emulator: answers HTTP 400 with the resource-tagging layer's refusal; `$.tags` is absent entirely.
Why: a client that reads a target domain's tags (for cost allocation, ownership attribution, or to decide whether a domain is in scope) gets a hard client error for a resource that exists and is tagged, and cannot distinguish "this ARN is wrong" from "this emulator does not resolve this resource class". Because the status is 4xx, SDK retry classifiers do not retry, so the call simply fails.
Fix: the ARN resolution in `state/tags.rs` (`addressed_agent_space_id` / `resource_tags`) — it must resolve target-domain ARNs; the `ListTagsForResource` handler itself already projects an empty map correctly once resolution succeeds.
Traces: securityagent-target-domain-tagging-and-errors#task#2 (also #task#4 and #task#6, the reads after the tag and the untag — all three expected 200 with `tags`, all three got 400).

Cause 2 of 3: TagResource on a target-domain ARN is refused instead of merging the tags.
AWS: Smithy: `TagResource` POST `/tags/{resourceArn}`, success code 204 with an empty output shape, required members `resourceArn` (httpLabel) and `tags`; no errors declared. Recorded behavior: tagging a target domain answers 204 with no body and MERGES the request's keys into the tags already on the resource (a key already present takes the new value; keys the request does not name are left as they were).
Emulator: answers HTTP 400 from the tagging layer and writes nothing, so the subsequent read shows no new tag.
Why: a client cannot tag a target domain at all — tag-on-write workflows and tag-based access/cost policies silently have nothing to match, and the 400 makes it look like the client built a bad ARN.
Fix: same resolution in `state/tags.rs` — `resource_tags_mut` must hand back the target-domain record's own `tags` map so the handler's existing merge (and its `MAX_RESOURCE_TAGS` pre-check) applies to it.
Traces: securityagent-target-domain-tagging-and-errors#task#3 (expected 204, got 400).

Cause 3 of 3: UntagResource on a target-domain ARN is refused instead of removing the named keys.
AWS: Smithy: `UntagResource` DELETE `/tags/{resourceArn}`, success code 204 with an empty output shape, `@idempotent`, required members `resourceArn` (httpLabel) and `tagKeys` (httpQuery `tagKeys`); no errors declared. Recorded behavior: untagging a target domain answers 204 and removes ONLY the keys named in `tagKeys`, leaving every other tag on the resource; a key that is not present is not an error (the operation is idempotent).
Emulator: answers HTTP 400 from the tagging layer and removes nothing.
Why: a client cannot clean up tags on a target domain, so a tag that controls scope or access can never be withdrawn — the inverse of cause 2 and the more dangerous direction.
Fix: same resolution in `state/tags.rs`, reached by the `UntagResource` handler through `resource_tags_mut`.
Traces: securityagent-target-domain-tagging-and-errors#task#5 (expected 204, got 400).

Note on neighbouring open issues: `20261108T133019Z-securityagent-verifytargetdomain-stays-pending-and-omits-arn-ownerid-verificationstatus.md` reports that target-domain responses omit `arn`; it is about response projection on VerifyTargetDomain and does not cover the tagging-surface resolution reported here. `20261210T082209Z-securityagent-createagentspace-awsresources-response-omits-the-name-and-arn.md` concerns agent-space resources, not the tagging resolution. Neither covers these three causes.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture securityagent-target-domain-tagging-and-errors (setup#1 creates a target domain with tags):
- task#2 ListTagsForResource: expected status 200 with `$.tags` = {"purpose": "pentest"}; actual status 400, `$.tags` missing. Cluster also covers task#4 and task#6 (the same read repeated after the tag and the untag), identical verdict.
- task#3 TagResource: expected status 204; actual status 400.
- task#5 UntagResource: expected status 204; actual status 400.
All three responses are the shared resource-tagging refusal this crate routes through `crate::scaffolded::Scaffolded::Tagging` (status 400), reached because `state/tags.rs::addressed_agent_space_id` matched no agent-space ARN kind for a `target-domain/<id>` ARN and so `resource_tags`/`resource_tags_mut` returned `None` (see `src/ops/list_tags_for_resource.rs:168`, `src/ops/tag_resource.rs:168`, and `src/state/tags.rs:44-119`).
The tag key/value, the target-domain id, region and account in the recording are per-run values; the requirement is that a target-domain ARN resolves and that the three operations answer 200 / 204 / 204 as the model's http codes state.

## Steps to Reproduce
1. Replay the wire corpus (trace set simparity-wire-aws-v1) against the emulator.
2. Fixture securityagent-target-domain-tagging-and-errors, step setup#1: call CreateTargetDomain with a `tags` map (e.g. one key) and note the target domain's id.
3. Step task#2: call ListTagsForResource with resourceArn = arn:aws:securityagent:<region>:<account>:target-domain/<targetDomainId>. Expect HTTP 200 and `tags` equal to the map the create persisted; the emulator answers HTTP 400 with the tagging layer's refusal and no `tags` member.
4. Step task#3: call TagResource on the same ARN with an additional key. Expect HTTP 204 and an empty body; the emulator answers HTTP 400 and stores nothing. Re-read with ListTagsForResource (task#4) to confirm the merge.
5. Step task#5: call UntagResource on the same ARN with `tagKeys` naming one key. Expect HTTP 204 and only that key removed; the emulator answers HTTP 400. Re-read with ListTagsForResource (task#6) to confirm only the named key went away.
