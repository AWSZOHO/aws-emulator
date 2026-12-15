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
Issue-Commit: 871198f180af7bc12808ad88a1ef6d7718e180a2

# CreateRecoveryPlan mints a new plan ARN instead of reporting the plan the flow already holds

> _Note: this issue was identified against the code base at commit `871198f180af7bc12808ad88a1ef6d7718e180a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecoveryPlan

## Description
Cause 1 of 1: CreateRecoveryPlan answers 201 with a freshly minted recoveryPlanArn at a step where the recorded service reports the recovery plan the same flow already established, so the create yields a SECOND plan identity instead of resolving to the existing one.

AWS: Smithy (services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/smithy-model/com-amazonaws-drs-elasticdisasterrecoveryservice.json): CreateRecoveryPlan is POST /CreateRecoveryPlan with success code 201; input member clientToken targets ClientIdempotencyToken (@idempotencyToken, @length 0..64); input name targets RecoveryPlanName (@length 1..256, @pattern ^[a-zA-Z0-9][a-zA-Z0-9 _-]*$); output recoveryPlan is required and RecoveryPlan$recoveryPlanArn targets StrictDRSARN (required, @length 20..2048, @pattern ^arn:aws(-[a-z0-9]+)*:drs:[a-z0-9-]+:[0-9]{12}:[a-zA-Z0-9_/.-]+$); modelled errors include ConflictException (409) and ValidationException (400). Because clientToken is modelled @idempotencyToken, a create that repeats a request AWS has already served reports the plan that request already produced rather than minting a second one. Recorded behavior for this step: HTTP 201 whose $.recoveryPlan.recoveryPlanArn is the plan ARN the fixture already holds for this flow (the fixture's bound recovery_plan_arn), i.e. the create resolved to the plan already created in the flow; every other member of the 201 body matched.

Emulator: HTTP 201 whose $.recoveryPlan.recoveryPlanArn is a newly minted ARN of the form arn:aws:drs:<region>:<account>:recovery-plan/plan-<17 base-62 characters> (the replayed run produced arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-H3jY1nxaleXUxsqbI — a per-run value, not a requirement). The value is model-conformant in FORM (it satisfies StrictDRSARN and the embedded id satisfies RecoveryPlanID ^plan-[0-9a-zA-Z]{17,59}$); what diverges is its IDENTITY: it is not the plan ARN the flow already holds, so the emulator created an additional plan where the service reported the existing one. No status or error-code divergence accompanies this (expected 201, actual 201), so there is no error message to quote for this cause.

Why: a client that creates a recovery plan and then re-issues that create — an SDK retry, a re-run of a provisioning step, any call carrying a clientToken already spent — gets back a DIFFERENT recoveryPlanArn than the one it is already holding. Everything the client subsequently addresses by ARN (GetRecoveryPlan, UpdateRecoveryPlan, the tag round trip, DeleteRecoveryPlan, plan steps and executions) then operates on the wrong plan or on a plan the client believes it replaced; the first plan is orphaned, ListRecoveryPlans reports two plans where AWS reports one, and the account's plan budget is consumed twice. Idempotent create is the one guarantee that makes retrying a provisioning step safe, and it does not hold here.

Fix: the CreateRecoveryPlan handler's idempotency/identity resolution, i.e. the lookup it performs BEFORE it mints an id and ARN, and the store lookup that backs it. Hypothesis (neither the model nor the recording states the cause): the handler only treats a create as a repeat when the stored TokenedCreate compares equal to the whole incoming parameter set (token + name + description + tags), so a repeat that differs in how an absent description or an absent tag map is represented (None vs Some(""), absent vs empty map), or one whose credential-scope region is read differently from the region the first create was signed for, misses the stored plan entirely and falls through to minting a second plan; AWS keys the repeat on the token. The second candidate is that the token is not being carried/stored for this create at all, so the repeat lookup finds nothing. Both live in the handler's pre-mint path and the state lookups it calls, not in the serializer — the ARN is serialized correctly, it just names the wrong plan.

Traces: drs-recovery-plan-lifecycle-and-tag-round-trip#task#1 (CreateRecoveryPlan, verdict mismatch, divergence key service=drs|CreateRecoveryPlan|status=201->201|keys=$.recoveryPlan.recoveryPlanArn).

## Evidence
Replay of fixture drs-recovery-plan-lifecycle-and-tag-round-trip, step task#1 (index 1), operation CreateRecoveryPlan, service drs, verdict mismatch.

Expected: HTTP 201; $.recoveryPlan.recoveryPlanArn == the plan ARN the fixture holds for this flow (bound as {{recovery_plan_arn}}) — the recorded service reported the already-established plan.
Actual:   HTTP 201; $.recoveryPlan.recoveryPlanArn == 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-H3jY1nxaleXUxsqbI' — a newly minted plan identity (region/account/id are per-run values).
Replay detail, verbatim: "$.recoveryPlan.recoveryPlanArn: value_mismatch (expected '{{recovery_plan_arn}}', got 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-H3jY1nxaleXUxsqbI')".
All other response members for the step matched; the status matched (201 -> 201); affected_count 1; stub_path empty; owned_by empty (no open issue carries this replay key — the only other open issue in the repo is the unrelated ec2 GetIpamDiscoveredResourceCidrs stub).

Relevant emulator code (for orientation only): services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs lines 190-232 (the clientToken repeat lookup and its whole-parameter TokenedCreate equality, then the name-collision check) and services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/state/recovery_plans.rs lines 188-193 and 286-307 (arn() and recovery_plan_created_with()).

## Steps to Reproduce
1. Build and boot the emulator from this checkout (cargo run -p aws-emulator-router).
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1) against it, or replay fixture drs-recovery-plan-lifecycle-and-tag-round-trip on its own.
3. Observe step task#1: CreateRecoveryPlan answers 201, but $.recoveryPlan.recoveryPlanArn is a newly minted recovery-plan ARN rather than the plan ARN the flow already holds, which the recorded service returned.
4. Equivalently by hand against a booted emulator: POST /CreateRecoveryPlan with a name and a clientToken, note the returned recoveryPlan.recoveryPlanArn; then POST /CreateRecoveryPlan again with the SAME clientToken and the same logical request. AWS reports the first plan's recoveryPlanArn again; the emulator either mints a second plan with a different ARN or refuses with ConflictException instead of reporting the plan the token already produced. Repeat with the description and tags members omitted on the retry to exercise the absent-vs-empty representations.
