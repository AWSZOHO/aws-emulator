Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 40e26d195716d73fcf0334a0692b66bbe429b1bc

# StartPlanExecution drops latestVersion: it is read only as idempotency-fingerprint bytes, never stored or honoured

_Filed: 2026-12-12T16:08:26Z_
_Operation: StartPlanExecution | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `40e26d195716d73fcf0334a0692b66bbe429b1bc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`latestVersion` is a documented member of StartPlanExecutionRequest that selects WHICH version of the plan the execution runs. The handler reads it in exactly one place — as opaque bytes inside the client-token fingerprint — and nowhere else: it is not stored on the execution record, it is not reported by GetPlanExecution/ListPlanExecutions, and it does not influence `plan_version`, which is unconditionally the plan's CURRENT revision. A request that says it does not want the latest version is accepted and silently executed against the latest version, and the crate's own comment treats the member as free-form text ("may contain ANY byte") rather than as the value the model documents it to be.

Every other member of this request is persisted on the record (`plan_arn`, `target_region`, `action`, `mode`, `comment`, `recovery_execution_id`); this one is the single input the operation silently drops.

## Evidence

The model states what the member is for — smithy_query(query="doc", shape="StartPlanExecutionRequest", member="latestVersion"):

    "A boolean value indicating whether to use the latest version of the plan. If set to false, you must specify a specific version."

(the same sentence is mirrored into the handler's own modeled-contract block, services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/start_plan_execution.rs:80-81:

    //! * `latestVersion` (String) — A boolean value indicating whether to use the latest version
    //!   of the plan. If set to false, you must specify a specific version.)

The only read of it in the whole crate — src/ops/start_plan_execution.rs:136-154:

    fn request_fingerprint(input: &StartPlanExecutionInput) -> String {
        // Length-prefixed, so the encoding is unambiguous however a caller fills the
        // free-form members: `comment` and `latestVersion` may contain ANY byte, separator
        // included, ...
        for field in [
            input.plan_arn.as_str(),
            ...
            input.latest_version.as_deref().unwrap_or_default(),

`grep -rn 'latest_version' services/service-com-amazonaws-arcregionswitch-arcregionswitch/src` returns only `src/ops/types/start_plan_execution_types.rs:22` (the deserialized field) and that one fingerprint line — the stored record has no field for it at all (`StoredExecution`, src/state.rs:1133-1169), and the version the execution is pinned to is taken from the plan unconditionally, src/ops/start_plan_execution.rs:314:

            let plan_version = plan.version();

Test coverage: tests/all/plan_lifecycle.rs:1477-1531 uses `latestVersion` only as arbitrary separator bytes for the client-token fingerprint ("In each row the bytes move between `comment` and `latestVersion`"); no test asserts any effect of the member's value on the execution, so nothing pins the current drop.

## Steps to Reproduce

1. CreatePlan with name `versioned`, regions [us-east-1, us-west-2], recoveryApproach `activePassive`, one workflow — note `plan.version` ("1").
2. UpdatePlan the same plan once (same workflows/executionRole) — `plan.version` becomes "2".
3. StartPlanExecution with {planArn, targetRegion: "us-west-2", action: "activate", latestVersion: "false"} — observe HTTP 200 whose `planVersion` is "2" (the latest), with no refusal and nothing recorded about the request's `latestVersion`.
4. GetPlanExecution for that executionId — the response carries no trace of the requested `latestVersion`; `version` is again the plan's current revision.
5. Repeat with latestVersion: "true" — byte-identical behaviour, confirming the member changes nothing but the client-token fingerprint.
