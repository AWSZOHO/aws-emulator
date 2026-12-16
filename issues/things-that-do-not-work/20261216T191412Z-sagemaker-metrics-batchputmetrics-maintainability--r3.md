Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Commit: 13c2401b214af345850673f5aff6c95fe05295cb

# The put input's skip_validation note claims the handler refuses a TrialComponentName outside ExperimentEntityName's grammar, which the handler, the store and the envelope all contradict

_Filed: 2026-12-16T19:14:12Z_
_Operation: BatchPutMetrics | Class: maintainability_

> _Note: this issue was identified against the code base at commit `13c2401b214af345850673f5aff6c95fe05295cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/types/batch_put_metrics_types.rs` carries the crate's statement of WHY `TrialComponentName` is excluded from the boundary constraint walk, and that statement names a rule the code does not implement: it says the member's modelled grammar is judged by the handler and that the handler "refuses the whole call for a value outside it". The handler does no such thing. `BatchPutMetrics::handle` asks only whether the request STATES a name (`names_a_trial_component` == `!states_no_value`), stores it as sent, and holds it to no part of `ExperimentEntityName`'s `@length 1..120` / `@pattern ^[a-z0-9](-*[a-z0-9]){0,119}$`; the handler's own module doc, the envelope module header and the store's `MAX_NAME_BYTES` doc each state the opposite rule ("a value that grammar does not admit is not a refusal this service answers" / "refuses no call of this service and a name is an opaque key"), and an integration test pins the opaque-key behaviour for uppercase, underscore, dot, separator, leading/trailing hyphen and over-length names.

So one rule — what happens to a TrialComponentName the modelled grammar does not admit — is stated twice in this crate and the two copies disagree. The copy in `batch_put_metrics_types.rs` sits directly above the `skip_validation` attribute a maintainer reads to learn which layer owns each skipped constraint, so it is the copy most likely to be acted on: a reader following it would re-add a whole-call refusal that a FIXED trace issue (`issues/things-that-now-work/20261206T233410Z-sagemaker-metrics-batchputmetrics-refuses-the-whole-batch-with-http-400.md`) explicitly removed.

The defect is the stale statement, not the behaviour: the fix is to make the note say what the code does (the name is an opaque key; only a name stating no value is refused, and that refusal is the envelope's `INVALID_RESOURCE`, re-asked by the handler). No response and no existing test changes.

## Evidence

The stale copy — services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/types/batch_put_metrics_types.rs:14-20:
```
// `skip_validation` names both members: `ExperimentEntityName`'s `@length 1..120` and
// `@pattern`, and `RawMetricDataList`'s `@length 1..10`. Neither is judged at the request
// boundary — a call that names no trial component and one that carries no data point are
// this service's own envelope refusals (`crate::service::envelope`), the name's own modelled
// grammar is judged by the handler, which refuses the whole call for a value outside it
// (`crate::ops::batch_put_metrics`), and everything else about a batch is reported per data
// point inside a 200 response.
```

The handler it points at — src/ops/batch_put_metrics.rs:22-27:
```
//! * the trial component the whole batch names is an OPAQUE KEY. A request that STATES a
//!   name is served and its points are ingested under that name exactly as sent, whatever
//!   its member's modelled grammar (`ExperimentEntityName`, the member whose documentation
//!   states "The Trial Component name must be entirely lowercase.") says about the value:
//!   this operation models no error at all, so a value that grammar does not admit is not a
//!   refusal this service answers.
```
and the only check it performs — src/ops/batch_put_metrics.rs:241-243 and 295-299:
```
fn names_a_trial_component(name: &str) -> bool {
    !crate::service::member_text::states_no_value(name)
}
...
        if !names_a_trial_component(&input.trial_component_name) {
            return Err(crate::scaffolded::Scaffolded::validation(
                crate::service::envelope::INVALID_RESOURCE,
            ));
        }
```
No `ExperimentEntityName` pattern or length is applied anywhere in `src/` (grep for `ExperimentEntityName` matches only doc text in state.rs:45, batch_put_metrics_types.rs:14 and batch_put_metrics.rs:24/110).

Two further statements of the implemented rule:
- src/service/envelope.rs:17-20: "The NAME a batch of metrics is associated with is not: a request that states one is served whatever its member's modelled grammar says about the value, and only a request that states NONE earns the refusal below (`crate::ops::batch_put_metrics`)." and envelope.rs:153: "A value the member's modelled grammar does not admit is a value, and is not refused here."
- src/state.rs:44-46: "for a `TrialComponentName` it is the ONLY line, since that member's modelled grammar (`ExperimentEntityName`, `@length 1..120`) refuses no call of this service and a name is an opaque key."

Test coverage that pins the implemented rule (so correcting the comment changes no assertion) — tests/all/modelled_input_constraints.rs:246-295, `a_trial_component_name_is_an_opaque_key_and_only_a_stated_name_is_required`:
```
/// RULE: a `BatchPutMetrics` that STATES a `TrialComponentName` is served and ingests its
/// points under that name exactly as sent, whatever `ExperimentEntityName`'s modelled
/// grammar says about the value; only a name that states no value names no trial component,
...
        ("one character past the modelled maximum length", &past_max_length, true),
        ("an uppercase letter", "tc-A", true),
        ("entirely uppercase", "TC", true),
        ("an underscore", "tc_1", true),
```

## Steps to Reproduce

1. Read services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/types/batch_put_metrics_types.rs:14-20 — it states the handler "refuses the whole call" for a TrialComponentName outside ExperimentEntityName's modelled grammar.
2. Read src/ops/batch_put_metrics.rs:241-243 and 295-299 — the only check on that member is `!states_no_value(name)`; no length or pattern is applied, and grep for `ExperimentEntityName` across src/ finds only doc text.
3. Read src/service/envelope.rs:17-20 and src/state.rs:44-46 — both state the opposite rule (the grammar refuses no call; the name is an opaque key).
4. Run `cargo test -p service-com-amazonaws-sagemakermetrics-sagemakermetricsservice a_trial_component_name_is_an_opaque_key_and_only_a_stated_name_is_required` — it passes with `TC`, `tc_1` and a 121-character name all answered HTTP 200 and ingested, which is what the three other statements describe and the quoted comment denies.
5. Correct the comment in batch_put_metrics_types.rs to state the implemented rule (opaque key; only a name stating no value is refused, with `INVALID_RESOURCE`); do NOT reinstate a grammar refusal, which would reverse the fixed issue 20261206T233410Z.
