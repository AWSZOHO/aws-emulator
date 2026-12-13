Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: fed1d93d12afe3d784d7025b389a0bff46301f5d

# GetPlanEvaluationStatus echoes the caller's credential-scope text into the modelled `region` member without reading it as a Region

_Filed: 2026-12-13T09:29:15Z_
_Operation: GetPlanEvaluationStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `fed1d93d12afe3d784d7025b389a0bff46301f5d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The response member `region` targets the `Region` shape, whose pattern is `^[a-z]{2}-[a-z-]+-\d+$`. The handler fills it with `crate::state::request_region(ctx)`, which takes the region field of the request's SigV4 credential scope and only checks that it is NON-EMPTY before reporting it. Any other text a caller puts in its credential scope (`local`, `test`, `us_east_1`, a 300-byte string) is therefore serialised into that member verbatim, so the service emits a `Region` value its own model says is not one — and it does so even though `request_region` already has a fallback for a scope value it cannot use (it returns `DEFAULT_REGION` when the field is empty). The crate elsewhere refuses to treat caller-supplied region text as a Region without reading it under that grammar first: `is_region_label` implements exactly `^[a-z]{2}(-[a-z]+)+-[0-9]+$` for `recoveryExecutionId`, and `custom_action_lambda` passes a region through `service_common::arn::region_label` before using it. The one path that fills a modelled `Region` member consults neither.

## Evidence

Smithy, `GetPlanEvaluationStatusResponse$region` (smithy_query operation): `"region": {"target": "Region", "pattern": "^[a-z]{2}-[a-z-]+-\\d+$"}`.

The handler fills it from the request — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/get_plan_evaluation_status.rs:254-256:
```
            // Region switch is a regional API: the evaluation reported is the one held by
            // the Region the request reached.
            region: Some(crate::state::request_region(ctx)),
```

and the only screening that value gets is emptiness — src/state.rs:2613-2618:
```
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}
```

The crate already owns a reader for precisely this grammar, used for another member — src/state.rs:462-470:
```
/// Whether `value` is a Region label of the form `RecoveryExecutionId`'s pattern requires:
/// two lowercase letters, one or more lowercase-letter segments, and a trailing number.
fn is_region_label(value: &str) -> bool {
```
and the sibling path that has to put a Region somewhere it matters reads it under the shared grammar helper instead of as text — src/state/custom_action_lambda.rs:196-199:
```
                    let region = function_region(&function)
                        .or_else(|| ::service_common::arn::region_label(&region_to_run))
```
with the stated rule at src/state/custom_action_lambda.rs:21-24: "so it is read under the Region grammar every model states for the field ([`::service_common::arn::region_label`]) rather than as arbitrary text: no part of a caller's request is a destination."

Test coverage: tests/all/plan_evaluation_status.rs:570-575 pins `body["region"] == "us-east-1"` for a request signed with a well-formed scope only; no test signs with a scope region that is not a Region label, so nothing pins the echo.

## Steps to Reproduce

1. CreatePlan with regions [us-east-1, us-west-2].
2. Call GetPlanEvaluationStatus for that plan ARN, signing the request with a SigV4 credential scope whose region field is not a Region label (e.g. `Credential=AKID/20240101/local/arc-region-switch/aws4_request`).
3. Observe the 200 response carries `"region": "local"` — a value outside the `Region` shape's declared pattern `^[a-z]{2}-[a-z-]+-\d+$` — instead of the fallback `request_region` already applies to a scope field it cannot use.
