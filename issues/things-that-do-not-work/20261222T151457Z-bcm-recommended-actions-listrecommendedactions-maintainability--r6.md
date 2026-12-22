Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.bcmrecommendedactions#AWSBillingAndCostManagementRecommendedActions
Issue-Commit: b0d6b23264f0ff2e23986d469ce347fc63d7fdce

# The "did this member send a value" predicate is decided twice, by two different tests, in the two halves of one refusal

_Filed: 2026-12-22T15:14:57Z_
_Operation: ListRecommendedActions | Class: maintainability_

> _Note: this issue was identified against the code base at commit `b0d6b23264f0ff2e23986d469ce347fc63d7fdce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A refused member of this input is stated twice — once as the summary clause and once as its own `fieldList` entry — and both halves have to agree on ONE fact: whether the request sent a value in that member at all. The crate's own test models it as exactly one predicate (a single `Sent` enum drives both `summary_clause` and `entry_message`), but the two production sites each decide it their own way:

* `without_echoed_value` (the summary half) decides it from `violation.value.is_none()`;
* `field_clause` (the entry half) decides it from `violation.kind == ViolationKind::MissingRequiredMember`.

The two tests are not equivalent, and the framework that supplies the violations says so: `Violation::value` is documented as `None` both for an absent member AND for a `@sensitive` member, whose `kind` is whatever constraint it failed. So a violation carrying no value under any kind other than `MissingRequiredMember` is stated as "no value arrived" by the summary half and as "a value arrived and was withheld" (`[redacted]`) by the entry half — the two halves of one refusal contradicting each other about the shape of the request.

The copies can drift for the same reason: `field_clause`'s own comment asserts it writes "the same word the framework writes into the summary's clause for it", which is a claim about the OTHER site's predicate that nothing ties the two sites to. Deciding the fact once (from the violation's value, which is what both docs describe) and feeding both halves from it keeps every response and every existing test byte-identical, because no member of this input is `@sensitive` and the only value-less violations reachable today are `MissingRequiredMember` ones, where the two predicates already agree.

## Evidence

Copy 1 — the SUMMARY half keys on the value, services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs:373-381:
```
/// What is withheld is the value the request SENT. A violation that carries none —
/// a member the request left out — has nothing to withhold and is handed on
/// untouched, so its clause keeps saying that the member arrived with no value at
/// all, which is the fact that violation states and is not a value this refusal
/// could echo.
fn without_echoed_value(violation: &Violation) -> Violation {
    if violation.value.is_none() {
        return violation.clone();
    }
```

Copy 2 — the ENTRY half keys on the KIND, same file, src/ops/list_recommended_actions.rs:410-418:
```
fn field_clause(violation: &Violation) -> String {
    // A member the request LEFT OUT is the one violation with no value to withhold:
    // its absence is a fact of the request's shape, and is the very requirement it
    // failed, so it is stated as the `null` it arrived as — the same word the
    // framework writes into the summary's clause for it.
    let value = match violation.kind {
        ViolationKind::MissingRequiredMember => ABSENT_VALUE,
        _ => WITHHELD_VALUE,
    };
```
Both docs describe the SAME fact ("a member the request left out" / "a member the request LEFT OUT"), and :414 asserts agreement with the other site's wording.

Why the two predicates are not the same test — vendor/smithy-schema-server/src/constraints.rs:61-70:
```
    /// The offending value as displayed, or `None` when there was no value —
    /// i.e. the member was absent.
    ...
    pub value: Option<String>,
    /// The member is `@sensitive`: `value` is `None` and the message names only the path, so the
    /// value never reaches a response or an author's refusal override.
    pub sensitive: bool,
```
so `value.is_none()` covers a strictly larger set than `kind == MissingRequiredMember`, and the framework's own summary renderer branches on `sensitive` first (vendor/smithy-schema-server/src/constraints.rs:169-185: `if self.sensitive { return format!("Value at '{}' failed to satisfy constraint: {requirement}", self.path); }` ... `None => format!("Value null at '{}' ...")`).

The test that proves the two halves are meant to share ONE predicate — tests/all/validation_message_wording.rs:503-547:
```
enum Sent {
    /// The member carried this value.
    Value(String),
    /// The member was absent, so there is no value to withhold.
    Nothing,
}
...
    fn summary_clause(&self) -> String {
        let value = match self.sent {
            Sent::Value(_) => "Value",
            Sent::Nothing => "Value null",
        };
...
    fn entry_message(&self) -> String {
        let value = match &self.sent {
            Sent::Value(_) => WITHHELD,
            Sent::Nothing => "null",
        };
```

Test coverage that must stay unchanged: tests/all/validation_message_wording.rs cases "a filter with no key" (:714-722) and "the second filter has no matchOption" (:723-734) exercise `Sent::Nothing`; "both enum members of one filter are outside their sets" (:735-752), "an empty values list" (:688-701) and "a token one character past the published maximum length" (:702-713) exercise `Sent::Value`; tests/all/stated_value_sets.rs (src/state/stated_value_sets.rs:163-229) and tests/all/list_recommended_actions.rs:745 `every_refused_member_is_stated_with_a_reason_and_a_field_list` pin the same strings over the wire.

## Steps to Reproduce

1. Open services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs and read `without_echoed_value` (lines 378-387): it decides "the member sent nothing" from `violation.value.is_none()`.
2. Read `field_clause` in the same file (lines 410-423): it decides the same fact from `matches!(violation.kind, ViolationKind::MissingRequiredMember)`, and its comment at :414 claims the result is "the same word the framework writes into the summary's clause".
3. Read vendor/smithy-schema-server/src/constraints.rs:61-70: `Violation::value` is `None` both for an absent member and for a `@sensitive` member, whose `kind` is the constraint it failed — so the two predicates are different tests of one fact.
4. Construct (or imagine a future model revision marking one of this input's members `@sensitive`) a violation with `value: None`, `sensitive: true`, `kind: ViolationKind::EnumValue(..)`: the summary half hands it on untouched and the framework renders `Value at 'filter.actions.1.member.key' failed to satisfy constraint: ...` (no value word), while the entry half renders `Value [redacted] failed to satisfy constraint: ...` — one refusal stating both that nothing arrived and that something was withheld.
5. Read tests/all/validation_message_wording.rs:503-547: the suite derives BOTH halves from one `Sent` value, which is the single predicate the production code splits in two.
