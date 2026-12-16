Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.uxc#AWSAccountUXSetting
Issue-Commit: 0da006147db271bbcb7aa7f0263a9295be19e80c

# The fieldList member-path reading is implemented twice in two test suites instead of once in the crate's shared-expectation module

_Filed: 2026-12-15T20:44:26Z_
_Operation: ListServices | Class: maintainability_

> _Note: this issue was identified against the code base at commit `0da006147db271bbcb7aa7f0263a9295be19e80c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states its shared test expectations in ONE module, `tests/all/support.rs` ("What a suite EXPECTS, in one place"), and the two suites below both already import from it. Yet each of them carries its own private copy of the SAME computation — read the refusal body's `fieldList`, require it to be an array, pull each entry's `path`, sort the paths, and answer `None` when the member is absent. The two copies are character-for-character the same logic (they differ only by the word "a" in one panic message), so the rule the two suites judge a `ValidationException`'s `fieldList` by is written down twice and the copies can drift: a change to how this crate reads or orders the reported member paths has to be made in two places, and the suite left behind keeps passing against a reading the other no longer makes. A third suite, `member_constraint_field_list.rs`, reads the same `fieldList` structure through its own `field_list` helper, so the structure's reading now lives in three files and in none of the shared module.

This is exactly the shape of duplication this crate has already consolidated twice before (the shared `pagination_token_message`/`assert_well_formed_token` and `advertised_pattern` now live in `support.rs` for the same reason, each stated there as "Stated here once, beside the other shared expectations"). The fix is to state this reading once beside them: every response and every existing assertion stays byte-for-byte identical, because the helper is only how a suite reads what the service already answers.

## Evidence

Copy 1 — services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/one_constraint_refusal_path.rs:159-178:
```
/// The member paths an answer's `fieldList` names, or `None` when it carries none.
fn reported_members(case: &str, body: &Value) -> Option<Vec<String>> {
    let entries = body.get("fieldList")?.as_array().unwrap_or_else(|| {
        panic!("case {case:?}: fieldList must be an array, got {body}")
    });
    let mut paths: Vec<String> = entries
        .iter()
        .map(|entry| {
            entry
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a fieldList entry requires path, got {entry}")
                })
                .to_string()
        })
        .collect();
    paths.sort();
    Some(paths)
}
```

Copy 2 — services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/shared_front_door_readings.rs:188-209:
```
/// The member paths an answer's `fieldList` names, sorted, or `None` when it
/// carries none.
fn reported_members(case: &str, body: &Value) -> Option<Vec<String>> {
    let entries = body
        .get("fieldList")?
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: fieldList must be an array, got {body}"));
    let mut paths: Vec<String> = entries
        .iter()
        .map(|entry| {
            entry
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a fieldList entry requires a path, got {entry}")
                })
                .to_string()
        })
        .collect();
    paths.sort();
    Some(paths)
}
```

The module both suites already import from, which is where the crate says such a rule belongs — services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/support.rs:1-9:
```
//! What a suite EXPECTS, in one place: how a list setting reads back, how a page
//! token a listing issues is shaped, how a refusal quotes the `@pattern` a value
//! failed, and how a body this service refuses at its front door is answered.
//!
//! The harness that drives requests is `crate::wire`; this module holds only the
//! expectation helpers the suites share, so none of them re-derives the rule it is
//! asserting in its own words.
```
and the precedent for consolidating exactly this way, support.rs:124-127: "Stated here once, beside the other shared expectations, because the implementation side states its half of this rule once too".

The imports proving both suites already reach that module: one_constraint_refusal_path.rs is a sibling of `shared_front_door_readings.rs:36 use crate::support::{...}` and `member_constraint_field_list.rs:164 fn field_list(case: &str, body: &Value) -> Vec<(String, String)>` reads the same `fieldList` entries a third time.

Test coverage that must stay unchanged: `one_front_door_refuses_every_modelled_member_constraint` (one_constraint_refusal_path.rs:184), `every_refusal_is_placed_by_the_models_binding_and_quotes_the_advertised_pattern` (shared_front_door_readings.rs:214), and `a_member_constraint_refusal_reports_every_refused_member_in_the_field_list` / `a_refusal_that_breaks_no_member_constraint_reports_no_field_list` (member_constraint_field_list.rs:212, 287).

## Steps to Reproduce

1. Open services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/one_constraint_refusal_path.rs and read `reported_members` at lines 159-178.
2. Open services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/shared_front_door_readings.rs and read `reported_members` at lines 188-209 — the same computation (get `fieldList`, require an array, map each entry's `path`, sort, `None` when absent), differing only in one panic-message word.
3. Open services/service-com-amazonaws-uxc-awsaccountuxsetting/tests/all/support.rs:1-9 and confirm it is the module the crate states shared suite expectations in, and that both suites above already import from it (e.g. shared_front_door_readings.rs:36).
4. Observe member_constraint_field_list.rs:164 reads the same `fieldList` structure a third time, so no single statement of the reading exists.
5. Change how a reported member path is read or ordered in one copy only: that suite's assertions move while the other keeps passing against the old reading.
