Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-app-version-draft-composition
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-app-version-draft-composition resiliencehub-app-version-publish resiliencehub-grouping-recommendation-task-refusals
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|ResolveAppVersionResources|2xx->2xx|$.resolutionId
Issue-Key: resiliencehub|StartResourceGroupingRecommendationTask|4xx->4xx|$.__type
Issue-Key: resiliencehub|DescribeApp|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: 53cdd77a4aa0759062cec9805a6d0fece2b36958

# resiliencehub response-shape divergences: resolutionId token form and error __type discriminator

> _Note: this issue was identified against the code base at commit `53cdd77a4aa0759062cec9805a6d0fece2b36958`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveAppVersionResources

## Description
THREE net-new causes, all in service `resiliencehub`, all of the same family: a value the emulator serves on the wire has a different SHAPE from the value the recorded AWS response carries at the same JSON path, while the HTTP status is right. The replay reports each as `value_mismatch` against a shape-asserted (redacted) recorded value, so the status matched and only the served token's form diverged. Three causes must be closed before this issue is submitted.

Cause 1 of 3 — ResolveAppVersionResources: `resolutionId` is minted in the unhyphenated 32-hex form, not the form the recorded wire carries. Fixture `resiliencehub-app-version-draft-composition`, step `task#12` (same cause also recorded at `resiliencehub-app-version-publish#task#6`).
  AWS: Smithy: ResolveAppVersionResources output member `resolutionId` -> String255, required, @length 1..255; the model states NO format, so this is recorded behavior only. The recorded 200 response's `resolutionId` is shape-asserted by the replay and the emulator's token fails that assertion, i.e. the handle AWS hands out for a resource resolution is not spelled the way the emulator spells it. Hypothesis: the recorded form is the canonical hyphenated 8-4-4-4-12 UUID spelling — the same spelling this service's own ARN id segments use — rather than a separator-less token.
  Emulator: serves HTTP 200 with `$.resolutionId` = a 32-character unhyphenated hex token (replay: got '0ee0825d235c4915b1daf98d778b078e'); every other asserted member of the response matched.
  Why: `resolutionId` is the handle a client carries back into DescribeAppVersionResourcesResolutionStatus and the resolution-scoped reads. A client (or a test, or any consumer that round-trips the handle through a UUID type, a regex, or a stored column shaped for the hyphenated form) that accepts the handle AWS returns rejects or re-spells the handle this emulator returns, so a flow that works against AWS fails here on a value that is supposed to be opaque-but-well-shaped.
  Fix: the resolution handle minter in this service's state — the single writer of this field — so every operation that reports a resolution handle reports the same form. Traces/citations: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs:1570 `mint_resolution_id()` returns `Uuid::new_v4().simple().to_string()`, and state.rs:140 `RESOLUTION_ID_CHARACTERS = 32` records the choice as deliberate 'recorded wire' behavior — the replay contradicts that comment, so the comment is part of the defect. Handler: src/ops/resolve_app_version_resources.rs:199.
  Traces: resiliencehub-app-version-draft-composition#task#12 (representative); resiliencehub-app-version-publish#task#6.

Cause 2 of 3 — StartResourceGroupingRecommendationTask: the 404 refusal body carries a `__type` discriminator whose value does not match the recorded response. Fixture `resiliencehub-grouping-recommendation-task-refusals`, step `task#2`.
  AWS: Smithy: StartResourceGroupingRecommendationTask declares ResourceNotFoundException (client error, HTTP 404) — 'This exception occurs when the specified resource could not be found.' resiliencehub is `restJson1` (smithy_query service_info: protocols [restJson1]). On restJson1 the error is discriminated by the `X-Amzn-Errortype` response header and the body serializes the ERROR SHAPE'S OWN members (`message`, `resourceId`, `resourceType`); the recorded response's value at `$.__type` is shape-asserted and the bare shape name the emulator writes is refused. The requirement that is firm: status 404, error code `ResourceNotFoundException`, and the message text (fixed text plus the request's `appArn` value) — the emulator's `message` already matched, only the body discriminator diverged. Hypothesis: the body-level `__type` key is an awsJson convention leaking into the restJson1 error envelope; AWS either omits it on restJson1 or writes the absolute shape id (`com.amazonaws.resiliencehub#ResourceNotFoundException`) rather than the bare name.
  Emulator: HTTP 404 with body member `$.__type` = 'ResourceNotFoundException' (the bare shape name).
  Why: a client that discriminates errors on the body (as awsJson clients and many hand-written clients do) reads a discriminator AWS never sent in that form, so error handling written against the recorded wire either misses the match or matches on a key that should not be there; a byte-exact or body-shape comparison of the refusal fails.
  Fix: the restJson1 error-envelope serializer in the shared server runtime — the component that renders `OperationError::shape_name()` into the response body — not this operation's handler. Traces/citations: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/scaffolded.rs:269-279 documents `shape_name()` as 'the wire error code (`__type` on JSON/CBOR, `<Code>` on XML)', i.e. the same bare name is written for every modeled error of every JSON-family protocol, restJson1 included.
  Traces: resiliencehub-grouping-recommendation-task-refusals#task#2.

Cause 3 of 3 — DescribeApp: the same error-body divergence on the deleted-application refusal. Fixture `resiliencehub-grouping-recommendation-task-refusals`, step `teardown#10`.
  AWS: Smithy: DescribeApp declares ResourceNotFoundException (client error, HTTP 404). Same restJson1 rule as Cause 2: the error type travels in `X-Amzn-Errortype` and the body carries the modeled members; the recorded body's value at `$.__type` is shape-asserted and refuses the bare name. Status 404, code `ResourceNotFoundException` and the message — fixed text with the request's `appArn` substituted (the emulator builds it from state.rs:1940 `app_not_found_message`) — are the requirements and they already matched.
  Emulator: HTTP 404 with body member `$.__type` = 'ResourceNotFoundException'.
  Why: identical client impact to Cause 2, on the read path a client uses to confirm a deletion — the most common place a client inspects a 404 body at all.
  Fix: same component as Cause 2 (the restJson1 error-envelope serializer). Listed as its own cause because it is a distinct recorded fixture step on a distinct operation and must be re-replayed separately to confirm the fix.
  Traces: resiliencehub-grouping-recommendation-task-refusals#teardown#10.

Not covered by anything already filed: the only open resiliencehub-adjacent issues are '20261109T124145Z-cloudformation-resiliencehubv2-4-net-new-causes-every-aws' and '20261113T163326Z-resiliencehubv2-tagresource-empty-response-omits-the-content-length', both for `resiliencehubv2`/`cloudformation`, neither of which carries any of these replay keys. No cluster here reported a `stub_path` or an `owned_by`.

## Evidence
Replay of trace_set_id simparity-wire-aws-v1 (emulator_up=true, bootstrap_signal=false, 99 steps, 87 passed, score 87.9%, 3 divergence clusters / 4 diverged steps; the other 8 mismatches are not_implemented stubs already filed).

Cause 1 — divergence_key `service=resiliencehub|ResolveAppVersionResources|status=200->200|keys=$.resolutionId`, verdict mismatch, expected_status 200 / actual_status 200.
  detail: `$.resolutionId: value_mismatch (expected '<shaped-not-asserted>', got '0ee0825d235c4915b1daf98d778b078e')`
  fixture resiliencehub-app-version-draft-composition step task#12; affected_count 2 (resiliencehub-app-version-draft-composition#task#12, resiliencehub-app-version-publish#task#6).
  Expected: `resolutionId` in the form the recorded AWS response carries (shape-asserted). Actual: a 32-character separator-less hex token; the hex digits themselves are per-run and are NOT the requirement — the token's FORM is.

Cause 2 — divergence_key `service=resiliencehub|StartResourceGroupingRecommendationTask|status=404->404|keys=$.__type`, verdict mismatch, expected_status 404 / actual_status 404.
  detail: `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`
  fixture resiliencehub-grouping-recommendation-task-refusals step task#2; affected_count 1.
  Expected: the recorded restJson1 404 body for ResourceNotFoundException (modeled members only; error type in `X-Amzn-Errortype`). Actual: body additionally carries `"__type": "ResourceNotFoundException"`. Status and message matched.

Cause 3 — divergence_key `service=resiliencehub|DescribeApp|status=404->404|keys=$.__type`, verdict mismatch, expected_status 404 / actual_status 404.
  detail: `$.__type: value_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`
  fixture resiliencehub-grouping-recommendation-task-refusals step teardown#10; affected_count 1.
  Expected/Actual as Cause 2.

Model evidence (smithy_query, services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json): service AwsResilienceHub, sdkId resiliencehub, version 2020-04-30, protocols [restJson1]; ResolveAppVersionResources POST /resolve-app-version-resources, output `resolutionId` -> String255 required @length 1..255 (no format trait); DescribeApp and StartResourceGroupingRecommendationTask both declare ResourceNotFoundException with httpError 404.

Source evidence: state.rs:1570 mint_resolution_id -> `Uuid::new_v4().simple().to_string()`; state.rs:134-140 RESOLUTION_ID_CHARACTERS = 32 with a comment claiming the compact form is the recorded wire; scaffolded.rs:269-279 renders the bare shape name as the JSON `__type`.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. replay_wire_corpus() over trace_set_id simparity-wire-aws-v1.
3. Cause 1: replay fixture `resiliencehub-app-version-draft-composition` to step `task#12` (CreateApp -> draft app-version composition -> ResolveAppVersionResources on appVersion `draft`) and inspect `$.resolutionId` in the 200 body: it is 32 hex characters with no separators instead of the form the recording carries. Re-check with `resiliencehub-app-version-publish#task#6` (resolve against the published version).
4. Causes 2 and 3: replay fixture `resiliencehub-grouping-recommendation-task-refusals`. At step `task#2`, call StartResourceGroupingRecommendationTask with an `appArn` no application is stored under; at step `teardown#10`, call DescribeApp with the `appArn` of the application the fixture just deleted. Both answer 404 and both bodies contain `"__type": "ResourceNotFoundException"`, which the recorded restJson1 404 body does not carry in that form (the error type belongs in the `X-Amzn-Errortype` header; the body carries `message` / `resourceId` / `resourceType`).
5. After the fix, re-replay all three bindings: resiliencehub-app-version-draft-composition#task#12, resiliencehub-grouping-recommendation-task-refusals#task#2, resiliencehub-grouping-recommendation-task-refusals#teardown#10.
