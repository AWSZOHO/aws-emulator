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
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# drs: a repeated CreateRecoveryPlan mints a second plan instead of reporting the one already created

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecoveryPlan

## Description
Cause 1 of 1: CreateRecoveryPlan answers a create that repeats a plan the fixture has already created with a brand-new plan identity instead of the plan that already exists, so the `recoveryPlan.recoveryPlanArn` the 201 reports is not the plan ARN the rest of the lifecycle addresses.

AWS: Smithy (services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/smithy-model/com-amazonaws-drs-elasticdisasterrecoveryservice.json): CreateRecoveryPlan POST /CreateRecoveryPlan, success code 201; input member `clientToken` (ClientIdempotencyToken, @length 0..64) carries @idempotencyToken, documented as "A unique string provided to ensure request idempotency"; output member `recoveryPlan` (RecoveryPlan) is required and its `recoveryPlanArn` (StrictDRSARN, @length 20..2048, @pattern ^arn:aws(-[a-z0-9]+)*:drs:[a-z0-9-]+:[0-9]{12}:[a-zA-Z0-9_/.-]+$) is required; modelled errors include ConflictException (409). Because the member is @idempotencyToken, a request that repeats an earlier create is THE SAME request: AWS reports the Recovery Plan that create already minted and mints nothing new, so the plan's ARN (and therefore its `recoveryPlanID`) is stable across the repeat. Recorded behavior for this step confirms it: the recorded 201 reports the SAME Recovery Plan ARN the fixture is already bound to from the create earlier in the lifecycle (the fixture carries it as the variable the replay substitutes, `{{recovery_plan_arn}}`), and every later step of the fixture — the read, the tag round trip and the delete — addresses that one ARN.

Emulator: the step is answered 201 (the status matches) but `$.recoveryPlan.recoveryPlanArn` is a freshly minted plan identity rather than the plan already created: the replay reports expected '{{recovery_plan_arn}}' (the already-bound plan ARN), got 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-4FyLA3F4Fjg6KaVZS'. The value is itself wire-valid — partition, service, region, 12-digit account, `recovery-plan/` resource prefix and a `^plan-[0-9a-zA-Z]{17,59}$` id — so this is NOT an ARN-format defect and the particular id/region/account in that string is a per-run generated value, not a requirement. What diverges is the plan IDENTITY the create reports: a second plan where AWS reports the first.

Hypothesis: the handler recognizes a repeat only when it finds a stored plan of the SAME Region whose recorded `TokenedCreate` (token plus name, description and tag set, as the minting request stated them) is equal to the incoming request, and otherwise falls through to minting (services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs, the `recovery_plan_created_with` branch, and crate::state::recovery_plans::ComAmazonawsDrsElasticdisasterrecoveryserviceState::recovery_plan_created_with). A repeat whose token the store did not associate with the existing plan — or whose other parameters the store compares unequal — therefore mints a second plan instead of reporting the existing one, which is what the replay observes.

Why: a client that retries CreateRecoveryPlan — which SDKs do on a timeout or a retriable failure, auto-filling `clientToken` precisely so the retry is idempotent — ends up with TWO Recovery Plans in the account where AWS gives it one, and the ARN the retry hands back is not the plan the first call created. Everything the client then does with the returned ARN (GetRecoveryPlan, the tagging route, CreateRecoveryPlanStep, StartRecoveryPlanExecution, DeleteRecoveryPlan) operates on a duplicate empty plan, while the plan it actually created is left orphaned and still holds its name; a caller that then re-creates under that name is refused instead. Nothing in the API lets the client detect that the plan it was handed is not the plan it created.

Fix: the idempotency branch of the CreateRecoveryPlan handler (services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs) together with the store lookup it rests on (services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/state/recovery_plans.rs): a create that repeats one the store already minted a plan for must report THAT plan unchanged — same `recoveryPlanArn`, same `createdAt` — and must mint neither a new id nor a new record.

Traces: drs-recovery-plan-lifecycle-and-tag-round-trip#task#1 (CreateRecoveryPlan, verdict mismatch, expected 201 / actual 201, divergence key service=drs|CreateRecoveryPlan|status=201->201|keys=$.recoveryPlan.recoveryPlanArn).

## Evidence
Replay of fixture `drs-recovery-plan-lifecycle-and-tag-round-trip`, step `task#1`, operation CreateRecoveryPlan, verdict `mismatch`.

Expected (recorded AWS response, 201): $.recoveryPlan.recoveryPlanArn == the Recovery Plan ARN already bound for this fixture's plan (the replay renders the binding as '{{recovery_plan_arn}}'), i.e. the repeat reports the plan the earlier create minted.

Actual (emulator, 201): $.recoveryPlan.recoveryPlanArn == 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-4FyLA3F4Fjg6KaVZS' — a different, newly minted plan id. Replay detail: "$.recoveryPlan.recoveryPlanArn: value_mismatch (expected '{{recovery_plan_arn}}', got 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-4FyLA3F4Fjg6KaVZS')". No other member of the response diverged and the HTTP status matched, so the divergence is confined to which plan the create reports.

The emulator's own handler documents the contract it is missing here: services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs lines 10-18 state that "A create that repeats a `clientToken` an earlier create carried reports THAT plan again rather than minting a second one", and the branch implementing it (lines 197-220) reports the stored plan only when `recovery_plan_created_with(&region, token)` finds one whose stored `TokenedCreate` compares equal; otherwise execution falls through to the mint at lines 258-284, which is the newly drawn id observed on the wire (ids are drawn per run — src/state.rs `next_id` / `next_id_value`).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (`replay_wire_corpus`), trace set simparity-wire-aws-v1.
2. Fixture `drs-recovery-plan-lifecycle-and-tag-round-trip` replays its lifecycle: a Recovery Plan is created, and step `task#1` issues the CreateRecoveryPlan that repeats that create.
3. Compare `$.recoveryPlan.recoveryPlanArn` of the `task#1` response with the plan ARN the fixture bound from the earlier create.
4. Observed: the two differ — the emulator reports a newly minted plan ('arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-<fresh id>') instead of the existing plan's ARN. Equivalent by hand: POST /CreateRecoveryPlan twice with the same `clientToken` and the same `name`/`description`/`tags`, signed for the same Region, and observe that the two 201s report different `recoveryPlanArn` values (and that ListRecoveryPlans then enumerates two plans) where AWS reports one plan twice.
