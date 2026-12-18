Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-image-lifecycle
Issue-Step: task#18
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-image-lifecycle
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda|UpdateMicrovmImageVersion|2xx->2xx|$.tags
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 7a528766828a32bb0abb56f967f9f18e5b577ee5

# MicroVM image version projections omit the version's tags member

> _Note: this issue was identified against the code base at commit `7a528766828a32bb0abb56f967f9f18e5b577ee5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateMicrovmImageVersion

## Description
Shared fault: a MicroVM image VERSION record in this emulator is defined to carry its own, always-empty tag set, so every projection of a version omits the `tags` member entirely. AWS reports the tag set the version's resource actually carries on that projection. One cause observed here.

Cause 1 of 1: UpdateMicrovmImageVersion 200 response member `$.tags`.
  AWS: Smithy: UpdateMicrovmImageVersion (PATCH /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}, success 200); output member `UpdateMicrovmImageVersionResponse$tags` (target `Tags`, a map of `TagKey` @length 1..128 pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$ to `TagValue` @length 0..256, OPTIONAL) — documented "Key-value pairs associated with the version." The model does not say WHERE that tag set comes from, so for the sourcing rule: recorded behavior only. The recording shows the 200 answer to a status publish carrying a non-empty `tags` map — the tag set associated with the MicroVM image resource the version belongs to (the only resource this API's tagging operations can address, since a version has no ARN of its own and `MicrovmImageVersionSummary` declares none). Status 200 and the rest of the body agree on both sides; only `tags` diverges.
  Emulator: answers 200 and omits `tags` from the body altogether. The handler does project the member (`payload_of` writes `tags: crate::state::wire_map(&version.tags)`), and `wire_map` omits an empty map rather than serializing `{}` — but `MicrovmImageVersion::tags` is never populated: the state deliberately treats a version's tag set as disjoint from its image's and documents that "a minted version starts with none and every projection of it reports no `tags` member until something tags the version itself", while the tagging operations accept image ARNs only. So the map is empty for every version that ever exists and the member is never written.
  Why: `tags` on a version projection is how a client reads the tag set governing that version — cost allocation, ownership, environment and tag-based access-control decisions are all made from it. A client that publishes a version status and then reads `tags` off the response (the documented way to observe the record the service accepted) sees no tags at all, so it concludes the resource is untagged: it re-tags an already-tagged image, fails a "must be tagged" deployment gate, or drops the version out of a tag-filtered inventory. Against AWS the same code sees the real tag set.
  Fix: the version record's tag projection in this service's state — the tag set a version projection resolves (the `MicrovmImageVersion::tags` field and the rule that fills it from the image resource holding the version), not the UpdateMicrovmImageVersion handler's serializer, which already writes the member whenever the stored map is non-empty.
  Traces: lambda-microvms-image-lifecycle#task#18 (expected `$.tags` present, got the member absent; status 200 both sides). Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs lines 1661-1668 (`MicrovmImageVersion::tags` and the comment fixing it empty) and 2952-2960 (`wire_map`, which omits an empty map); services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/update_microvm_image_version.rs line 356.

Not covered by the open lambda-microvms issues: 20261209T005606Z-lambda-microvms-microvm-image-base-image-pedigree-resolves-to-a.md (stale `baseImageVersion` pedigree) and 20261209T130605Z-lambda-microvms-version-absence-and-port-range-refusals-answer-the.md (wrong status/message on version-absence and port-range refusals) concern unrelated faults and carry neither this replay key nor the `$.tags` key. 20261107T201003Z (MicroVM endpoint TLS certificate) and 20261109T152104Z (CloudFormation resource type) are unrelated.

## Evidence
Replay of trace set simparity-wire-aws-v1 (150 steps, 142 passed, 8 mismatched, score 94.7%), fixture `lambda-microvms-image-lifecycle`, step task#18 UpdateMicrovmImageVersion — verdict mismatch, expected status 200, actual status 200; detail: `$.tags: missing (expected {'purpose': 'probe'}, got None)`.

Expected (AWS, recorded): the 200 body carries a `tags` map holding the tag set associated with the version's MicroVM image resource (in this recording a single key/value pair; the pair itself is this run's data, the requirement is that the associated tag set is reported).
Actual (emulator): the 200 body has no `tags` member at all, for every version, because the stored version tag map is always empty.

No HTTP status, error code or error message diverges on this step — both sides answer 200 with a success body; the divergence is the absent response member.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `lambda-microvms-image-lifecycle` of trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Reach step task#18: PATCH /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} (UpdateMicrovmImageVersion) with the fixture's `status`, against an image that carries a non-empty tag set at that point in the lifecycle.
3. Read the 200 response body: the emulator writes no `tags` member, where the recording has a `tags` map holding the image's tag set.
4. Equivalently by hand: create a MicroVM image with tags (or TagResource its ARN), wait for its version's build to settle, then call UpdateMicrovmImageVersion on that version and inspect `tags` in the 200 body.
5. After the fix, re-replay lambda-microvms-image-lifecycle#task#18; the 200 body must report the version's associated tag set.
