Issue-Source: trace-sweep-divergence
Issue-Trace: drs-recovery-plan-lifecycle-and-tag-round-trip
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: drs-recovery-plan-lifecycle-and-tag-round-trip
Issue-Shape-Id: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Key: drs|CreateRecoveryPlan|2xx->2xx|$.recoveryPlan.recoveryPlanArn
Issue-Finder-Service: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Trace-Services: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Commit: c243a9943b66f069726801bf03573b64b3edec6e

# drs CreateRecoveryPlan still answers a 201 whose recoveryPlanArn is not the plan ARN the fixture's round trip binds

> _Note: this issue was identified against the code base at commit `c243a9943b66f069726801bf03573b64b3edec6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecoveryPlan

## Description
Cause 1 of 1: on this step the CreateRecoveryPlan response carries the right status (201) and every member of $.recoveryPlan matches EXCEPT $.recoveryPlan.recoveryPlanArn — the plan's identity. No other member of that body, and no other step of the corpus, diverges (this run: 140 steps, 117 passed, 1 net-new divergence cluster, score 83.6%).

AWS: Smithy (services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/smithy-model/com-amazonaws-drs-elasticdisasterrecoveryservice.json) — CreateRecoveryPlan is POST /CreateRecoveryPlan with success code 201 and required output member recoveryPlan (RecoveryPlan). RecoveryPlan$recoveryPlanArn is required, targets com.amazonaws.drs#StrictDRSARN, @length 20..2048, @pattern ^arn:aws(-[a-z0-9]+)*:drs:[a-z0-9-]+:[0-9]{12}:[a-zA-Z0-9_/.-]+$, documented "The ARN of the Recovery Plan."; its resource part follows the RecoveryPlanResource template recovery-plan/{recoveryPlanID}, and RecoveryPlanID is @length 22..64 @pattern ^plan-[0-9a-zA-Z]{17,59}$. That one member is the plan's ONLY handle: GetRecoveryPlanRequest$recoveryPlanArn is the same StrictDRSARN, and the tagging route addresses the plan by ARN alone (TagResource POST /tags/{resourceArn}, ListTagsForResource GET /tags/{resourceArn}, UntagResource DELETE /tags/{resourceArn}, all @httpLabel resourceArn). Beyond the ARN's FORM the model says nothing about WHICH ARN a given create must report: recorded behavior only — the corpus asserts no literal for this member, it binds it to the fixture's recovery_plan_arn correlation variable, so the requirement is that the ARN the 201 reports is the same ARN the rest of this lifecycle-and-tag round trip resolves for this plan (AWS mints one opaque per-plan recoveryPlanID and reports that plan's ARN, whether the call minted the plan or replayed an idempotent create under an already-spent clientToken).

Emulator: the step answers 201 and reports $.recoveryPlan.recoveryPlanArn built as arn:aws:drs:<signed region>:<canonical account>:recovery-plan/plan-<17 drawn base-62 characters>, which is NOT the value the step's recovery_plan_arn binding holds, so the replay records verbatim: "$.recoveryPlan.recoveryPlanArn: value_mismatch (expected '{{recovery_plan_arn}}', got 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-SaPyb6T97adwW9yKS')". In that literal the region (this run's SigV4 credential scope), the account (the framework's canonical 000000000000) and the 17-character id suffix are per-run values and are NOT themselves the requirement; the requirement is the ARN layout, the recovery-plan/ resource prefix, and above all that this is the SAME ARN the plan is addressable by for the remaining steps. The reported value is model-conformant in form — it matches StrictDRSARN and the id matches ^plan-[0-9a-zA-Z]{17,59}$ — so the divergence is about identity, not about formatting.

Hypothesis (the fixture bodies are not in the checkout, so this is labelled as such): either the create mints a fresh plan where the recorded service reported a plan the round trip already holds (the idempotent-replay path, which keys on the clientToken plus an exact comparison of name/description/tags, so a repeat that differs in any of those falls through to a brand-new mint instead of resolving the plan that token already created), or the ARN this handler composes is not the identity later steps resolve for the plan. The plan id is now DRAWN rather than counted — next_id_value seeds the cursor from rand::rng() on first mint and advances it by a drawn distance — so the reported ARN also differs on every boot and between two independently stated runs, and nothing but this response can tell a caller what it is.

Why: recoveryPlanArn is the plan's only handle. A client that creates a plan and then tags it, lists its tags, reads it, updates it or deletes it carries this exact string into the next call. An ARN that is not the one the service resolves for that plan makes the whole round trip inconsistent: the follow-up GetRecoveryPlan or TagResource then either addresses a different plan or is refused 404 ResourceNotFoundException ("Recovery plan '<recoveryPlanID>' not found."), even though the create reported success.

Fix: the CreateRecoveryPlan handler and the state that mints what it reports — services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs (the clientToken replay lookup, then the mint-and-insert that composes the reported ARN), together with next_id/next_id_value in src/state.rs and recovery_plans::arn in src/state/recovery_plans.rs, which are the one place a plan's id and ARN are composed. The serializer is not involved: RecoveryPlanRecord::to_wire copies the stored arn verbatim, so whatever the create stores is also what GetRecoveryPlan, ListRecoveryPlans and the tagging route report.

Traces: drs-recovery-plan-lifecycle-and-tag-round-trip#task#1 (CreateRecoveryPlan, expected 201 / actual 201, diverging key $.recoveryPlan.recoveryPlanArn; divergence_key service=drs|CreateRecoveryPlan|status=201->201|keys=$.recoveryPlan.recoveryPlanArn, affected_count 1).

Not covered by any open issue. The earlier issue on this same member, 20261201T002451Z-drs-createrecoveryplan-reports-a-recoveryplanarn-that-diverges-from.md, is RESOLVED (it sits in issues/things-that-now-work/) and therefore covers nothing: its fix replaced the old counter rendering — which made the first plan of every boot the constant plan-10000000000000000 — with the drawn cursor now in src/state.rs, so the id is opaque at last, but this step still diverges on exactly the same key. The other open DRS-adjacent issues are about other members or other operations and do not touch this one.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true; "/__admin/health answered 200 and the :33779 data listener accepts"); 18 fixtures replayed, 140 steps, 117 passed, 23 mismatched (22 of them blocked behind unimplemented-operation stubs and already filed), 0 errored, 0 blocked, 1 net-new divergence cluster, score 83.6%.

Cluster (net-new: stub_path empty, owned_by empty):
- fixture_id: drs-recovery-plan-lifecycle-and-tag-round-trip
- step_key: task#1 (index 1)
- service: drs, operation: CreateRecoveryPlan, verdict: mismatch
- expected_status 201 / actual_status 201 (the status is correct)
- detail: "$.recoveryPlan.recoveryPlanArn: value_mismatch (expected '{{recovery_plan_arn}}', got 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-SaPyb6T97adwW9yKS')"
- divergence_key: service=drs|CreateRecoveryPlan|status=201->201|keys=$.recoveryPlan.recoveryPlanArn
- affected: ["drs-recovery-plan-lifecycle-and-tag-round-trip#task#1"], affected_count 1

Expected: the value bound to the fixture's recovery_plan_arn correlation variable — an ARN of the modelled form arn:aws[-<partition-suffix>]:drs:<region>:<12-digit account>:recovery-plan/plan-<17..59 [0-9a-zA-Z]> that is the SAME ARN the rest of the round trip resolves for this plan. The fixed part of that requirement is the ARN layout and the recovery-plan/ resource prefix; the region, the account and the plan id are values taken from the request's credential scope and from the emulator's own state, which is exactly why the corpus asserts this member through a variable rather than as a literal.
Actual: arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-SaPyb6T97adwW9yKS — form-valid, but not the ARN the step's expectation resolves to.

No error code and no error message are in play: both sides are 201, so the divergence is confined to this one output member.

Code grounding in the checkout:
- services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs lines 190-288: the clientToken replay path (lines 197-220) resolves a stored plan only when the stored TokenedCreate equals the requested {token, name, description, tags} exactly, else 409; otherwise lines 258-288 mint id -> arn and report the stored record.
- services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/state.rs lines 427-478: drawn_bits() -> rand::rng(); next_id_value seeds id_cursor from a draw on the first mint and advances it by a drawn distance; next_id renders it as <prefix>-<17 base-62 chars>.
- services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/state/recovery_plans.rs lines 33-40 and 188-193: ID_PREFIX "plan", ARN_RESOURCE_PREFIX "recovery-plan/", arn(region, id) -> engine::emulator_arn("drs", region, "recovery-plan/<id>"); lines 156-168 (to_wire) copy the stored arn to the wire for every plan-reporting operation.
- vendor/server/src/lib.rs lines 152-172: EMULATOR_ACCOUNT_ID = "000000000000" and emulator_arn() — the account segment is the framework's canonical placeholder and is not what diverges here.
- Model: smithy_query(query="operation", operation="CreateRecoveryPlan,GetRecoveryPlan,TagResource,ListTagsForResource") and query="shape", shape="RecoveryPlan,RecoveryPlanID" on services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/smithy-model/com-amazonaws-drs-elasticdisasterrecoveryservice.json.

## Steps to Reproduce
1. Clone the repo, boot the emulator from this checkout and replay the corpus: replay_wire_corpus(). Fixture drs-recovery-plan-lifecycle-and-tag-round-trip diverges at step task#1 (CreateRecoveryPlan, 201 vs 201) on $.recoveryPlan.recoveryPlanArn, and on no other member of that body.
2. By hand against a freshly booted emulator: POST /CreateRecoveryPlan to the drs data listener with a SigV4 Authorization header (any region) and body {"name": "plan-under-test"}. The 201 reports $.recoveryPlan.recoveryPlanArn = arn:aws:drs:<signed region>:000000000000:recovery-plan/plan-<17 characters>.
3. Carry that exact ARN through the round trip the fixture performs and confirm every step resolves the SAME plan the create reported: POST /tags/<url-encoded ARN> (TagResource) with a tag map, GET /tags/<url-encoded ARN> (ListTagsForResource), POST /GetRecoveryPlan {"recoveryPlanArn": "<that ARN>"}. Any step that must use an ARN other than the one the create reported — or that is refused 404 ResourceNotFoundException "Recovery plan '<recoveryPlanID>' not found." — is the divergence this issue is about.
4. Exercise the idempotent path, the other way the reported ARN can disagree with the plan the round trip holds: POST /CreateRecoveryPlan {"name": "a", "clientToken": "t1"}, then repeat the identical request, then repeat it once more with the same token but an added "tags" map. Check that a repeat which AWS treats as the same create reports the FIRST plan's recoveryPlanArn rather than a freshly drawn one, and that it is not instead refused 409 ConflictException.
5. Restart the emulator and repeat step 2: the id is drawn per boot, so nothing outside the create's own response tells a caller the plan's ARN — confirm the fixture's recovery_plan_arn binding is resolved from that response and used unchanged by every later step.
6. Re-replay drs-recovery-plan-lifecycle-and-tag-round-trip#task#1 to confirm the fix.
