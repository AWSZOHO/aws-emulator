Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 525b6b641a1801a15e94bca70ab239082941b719

# GetPlanEvaluationStatus answers an unavailable store with a 400 ValidationException where all 20 sibling handlers answer the modelled InternalServerException

_Filed: 2026-12-14T16:39:16Z_
_Operation: GetPlanEvaluationStatus | Class: error-response_

> _Note: this issue was identified against the code base at commit `525b6b641a1801a15e94bca70ab239082941b719`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every implemented handler of this crate reaches its store through `crate::state::service_state` and, for the one condition where that returns `None`, answers with the SAME sentence: "the Region switch plan store is unavailable". Twenty handlers wrap that sentence in the modelled `InternalServerException` (HTTP 500), widening the shape in through `extra_errors` where their own operation does not list it — including `CreatePlan`, whose model declares NO errors at all. `GetPlanEvaluationStatus` is the single exception: it declares no `extra_errors`, and answers the same store failure as `Scaffolded::validation`, i.e. HTTP 400 with the wire code `ValidationException`, on the stated ground that "This operation models no server fault". That ground does not hold inside this crate — `CreatePlan` models no server fault either and still widens `InternalServerException` in "for an unreachable shared store" — and the channel it uses instead is documented in this crate as the refusal of a bad REQUEST, which a missing store is not. The result is that one server-side condition is reported to a client as two different classes (a retryable 500 for twenty operations, a non-retryable client error for this one).

## Evidence

The odd one out — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/get_plan_evaluation_status.rs:186-192:
```
        let Some(state) = crate::state::service_state(&*self.engine) else {
            // This operation models no server fault, so a store that is not there is a
            // refusal rather than a fabricated evaluation.
            return Err(crate::scaffolded::Scaffolded::validation(
                "the Region switch plan store is unavailable",
            ));
        };
```
...and get_plan_evaluation_status.rs:118 shows it declares no widened shape: `#[smithy_macros::operation_error("com.amazonaws.arcregionswitch#GetPlanEvaluationStatus")]`.

The sibling rule it breaks — src/ops/create_plan.rs:83-93 (an operation whose model declares NO errors, which still widens the shape in):
```
// The operation's MODELED errors. `CreatePlan` itself declares none, so three shapes the
// SERVICE models (and other operations declare) are widened in through `extra_errors`:
// `InternalServerException`, for an unreachable shared store,
```
and create_plan.rs:151-158 answers the identical condition with it:
```
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(CreatePlanErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the Region switch plan store is unavailable".to_string(),
                },
            )
            .into());
        };
```
A grep of `src/ops` for the sentence "the Region switch plan store is unavailable" returns 21 handlers: 20 of them construct `InternalServerException`, only get_plan_evaluation_status.rs:190 constructs the scaffold validation refusal.

What that channel is for — src/scaffolded.rs:207-213 and 188-189:
```
    /// Refuse the request as invalid, with HTTP 400 `ValidationException`.
    ///
    /// Reach for this when the request is wrong in a way the model cannot express,
    /// so the boundary validator passed it: a value outside a rule the service
    /// enforces but does not model, or a combination of members that cannot hold
    /// together.
```
```
    /// The request was refused as invalid. Renders as HTTP 400 with the error code
    /// `ValidationException`.
```
Test coverage: no test in tests/all exercises an engine without this service's store, so nothing pins the 400 — the two token-refusal cases in tests/all/pagination_token_refusal.rs:287 cover only this operation's `nextToken` refusal, which legitimately stays a 400.

## Steps to Reproduce

1. Read src/ops/get_plan_evaluation_status.rs:186-192 — the store-unavailable branch returns `crate::scaffolded::Scaffolded::validation(...)`, which src/scaffolded.rs:285-291 renders as HTTP 400 with `shape_name()` "ValidationException".
2. Read src/ops/create_plan.rs:83-93 and 151-158 — the same condition, with the same message, answered as the modelled `InternalServerException` (HTTP 500) after widening the shape in through `extra_errors`, in an operation whose own model declares no errors either.
3. grep -n "the Region switch plan store is unavailable" services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops — 20 hits construct `InternalServerException`; get_plan_evaluation_status.rs:190 is the only one that does not.
4. Conclusion: mount this service on an engine whose store is unreachable and call GetPlanEvaluationStatus — the client is told its REQUEST was invalid (400 ValidationException) for a server-side failure every other operation of the same service reports as InternalServerException.
