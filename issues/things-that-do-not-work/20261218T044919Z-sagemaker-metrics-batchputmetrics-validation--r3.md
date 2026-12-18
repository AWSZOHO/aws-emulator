Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Commit: 054acc58e1365a80ba43375bc68a3d1efbd12f8f

# Reconcile the contradictory statements about whether TrialComponentName's modelled grammar refuses a BatchPutMetrics call

_Filed: 2026-12-18T04:49:19Z_
_Operation: BatchPutMetrics | Class: validation_

> _Note: this issue was identified against the code base at commit `054acc58e1365a80ba43375bc68a3d1efbd12f8f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states the rule for `BatchPutMetrics.TrialComponentName` two incompatible ways. The types module asserts that the member's modelled grammar (`@length 1..120`, `@pattern ^[a-z0-9](-*[a-z0-9]){0,119}$`) is judged by the handler and that the handler REFUSES THE WHOLE CALL for a value outside it. The handler does no such thing: it only asks whether the request STATES a name at all (`names_a_trial_component`, i.e. `member_text::states_no_value`), and both its own module doc and the envelope module doc say in so many words that a name the grammar does not admit is served and ingested as sent. An integration test pins the serving behaviour with a stated reason, so the code and two of the three prose statements agree; the types comment is the side that is false. Left as it is, the comment invites a future change that would add a whole-call refusal for e.g. an uppercase name and break the pinned behaviour, and it misdescribes which layer judges that member for anyone reading `skip_validation`.

## Evidence

FALSE CLAIM — services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/types/batch_put_metrics_types.rs:14-20: "`skip_validation` names both members: `ExperimentEntityName`'s `@length 1..120` and `@pattern`, and `RawMetricDataList`'s `@length 1..10`. Neither is judged at the request boundary — ... the name's own modelled grammar is judged by the handler, which refuses the whole call for a value outside it (`crate::ops::batch_put_metrics`) ..."

CODE — services/.../src/ops/batch_put_metrics.rs:295-299 is the handler's ONLY judgement of that member: `if !names_a_trial_component(&input.trial_component_name) { return Err(crate::scaffolded::Scaffolded::validation(crate::service::envelope::INVALID_RESOURCE)); }`, where batch_put_metrics.rs:241-243 is `fn names_a_trial_component(name: &str) -> bool { !crate::service::member_text::states_no_value(name) }` — no length and no pattern check anywhere in the file for `trial_component_name`.

HANDLER DOC — batch_put_metrics.rs:293-294: "A name the member's modelled grammar does not admit is still a name: it is ingested under as sent, since this operation models no error to refuse it with."

SIBLING LAYER — services/.../src/service/envelope.rs:17-20: "The NAME a batch of metrics is associated with is not: a request that states one is served whatever its member's modelled grammar says about the value, and only a request that states NONE earns the refusal below (`crate::ops::batch_put_metrics`)."

TEST PINNING THE BEHAVIOUR — tests/all/modelled_input_constraints.rs:246-250 ("RULE: a `BatchPutMetrics` that STATES a `TrialComponentName` is served and ingests its points under that name exactly as sent, whatever `ExperimentEntityName`'s modelled grammar says about the value") with rows `("an uppercase letter", "tc-A", true)` and `("entirely uppercase", "TC", true)` at lines 281-282 asserting HTTP 200.

## Steps to Reproduce

1. Read services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/types/batch_put_metrics_types.rs:14-20 — it says the handler refuses the whole call for a TrialComponentName outside the modelled grammar.
2. Read src/ops/batch_put_metrics.rs:241-243 and 295-299 — the handler's only check is whether the name states a value; no `@length`/`@pattern` check exists.
3. Read src/service/envelope.rs:17-20 and src/ops/batch_put_metrics.rs:293-294 — both state the opposite of the types comment.
4. Run tests/all/modelled_input_constraints.rs::a_trial_component_name_is_an_opaque_key_and_only_a_stated_name_is_required — `TrialComponentName="TC"` is served HTTP 200 with an empty `Errors` list, so no whole-call refusal happens.
5. Conclude that the two sides cannot both hold: the comment must be corrected to the rule the code, the envelope doc and the test state.
