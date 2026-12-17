Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.bcmrecommendedactions#AWSBillingAndCostManagementRecommendedActions
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# Single-home the stated enum value-set re-ordering: as_stated/stated_value_set hand-roll service_common::validation_message::in_stated_enum_order

_Filed: 2026-12-17T03:22:11Z_
_Operation: ListRecommendedActions | Class: maintainability_

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler carries its own copy of the workspace's one reader for "restate an enum violation's value set in the order THIS service lists that set in, matched by the value SET". `service_common::validation_message` already publishes exactly that rule as `StatedEnumValueSets` + `stated_enum_value_set` + `in_stated_enum_order`, and ~30 other service crates in this tree call it (directconnect, datazone, ssm, sagemaker, polly, redshift, kms, firehose, elasticloadbalancingv2, inspector2, glue, …). `service_common` is already a direct dependency of this crate — the very same function (`field_clause`) that consumes `as_stated`'s output calls `service_common::validation_message::requirement`.

The local copy is the same algorithm step for step: match on `ViolationKind::EnumValue`, look the declared values up as a SET, rebuild the violation with the service's listing and leave every other violation (and every set with no published order) untouched. Because the two copies implement one rule, they can drift: a fix to the shared reader's set-matching (for instance a published set that lists FEWER values than the model declares, which the shared doc calls out explicitly) reaches every other service in the tree and not this one.

The fix is data-only and response-preserving: keep `FilterName::VALUE_SET_ORDER` / `MatchOption::VALUE_SET_ORDER` where they are — the shared doc says "The values a row holds are the service's own data, so the rows live in the service crate; everything done WITH them is below" — express them as a `StatedEnumValueSets` row table and have `as_stated` delegate to `in_stated_enum_order`. `stated_value_set`, the `BTreeSet` set-equality search and the `member_strings` call on the refusal path all disappear; every emitted string stays byte-identical because the shared reader rebuilds the violation the same way.

## Evidence

LOCAL COPY — services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs:355-380:
```
fn as_stated(violation: &Violation) -> Violation {
    let ViolationKind::EnumValue(allowed) = &violation.kind else {
        return violation.clone();
    };
    match stated_value_set(allowed) {
        Some(stated) => Violation {
            kind: ViolationKind::EnumValue(stated),
            ..violation.clone()
        },
        None => violation.clone(),
    }
}

/// The order this service lists `allowed` in, when `allowed` is a value set one of
/// its enums closes; `None` for any other set.
fn stated_value_set(allowed: &[String]) -> Option<Vec<String>> {
    let allowed: BTreeSet<&str> = allowed.iter().map(String::as_str).collect();
    [
        member_strings(FilterName::VALUE_SET_ORDER),
        member_strings(MatchOption::VALUE_SET_ORDER),
    ]
    .into_iter()
    .find(|stated| {
        stated.iter().map(String::as_str).collect::<BTreeSet<&str>>() == allowed
    })
}
```
with its doc at :350-354 stating the rule: "Violations are matched by the value SET they name, so the re-listing reaches every enum member of every request shape at any depth … and a value set this service publishes no order for is stated exactly as it was found."

SHARED HOME ALREADY IN THE DEPENDENCY TREE — services/common/src/validation_message.rs:1270-1282:
```
pub fn stated_enum_value_set<'s>(
    declared: &[String],
    stated: &StatedEnumValueSets<'s>,
) -> Option<&'s [&'s str]> {
    let presented: BTreeSet<&str> = declared.iter().map(String::as_str).collect();
    stated
        .iter()
        .find(|(modelled, _)| {
            modelled.len() == presented.len()
                && modelled.iter().all(|value| presented.contains(value))
        })
        .map(|(_, service)| *service)
}
```
and services/common/src/validation_message.rs:1294-1309:
```
pub fn in_stated_enum_order(violation: &Violation, stated: &StatedEnumValueSets<'_>) -> Violation {
    let ViolationKind::EnumValue(declared) = &violation.kind else {
        return violation.clone();
    };
    let Some(service) = stated_enum_value_set(declared, stated) else {
        return violation.clone();
    };
    Violation { path: violation.path.clone(), kind: ViolationKind::EnumValue(...), value: violation.value.clone(), sensitive: violation.sensitive }
}
```
Its module doc names itself the home of this rule — services/common/src/validation_message.rs:125-127: "one instead: [`in_stated_enum_order`] over the rows it publishes ([`StatedEnumValueSets`]), recognised by the value SET so every member targeting one enum is stated alike, with the rows' DATA living in that service's own crate." And :1258-1259: "The values a row holds are the service's own data, so the rows live in the service crate; everything done WITH them is below."

THE CRATE ALREADY DEPENDS ON THAT MODULE — services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs:435-438:
```
    format!(
        "Value {value} failed to satisfy constraint: {}",
        service_common::validation_message::requirement(violation.kind.clone())
    )
```

SIBLING SERVICES THAT CALL THE SHARED READER INSTEAD (one line each):
- services/service-com-amazonaws-directconnect-overtureservice/src/service.rs:79-81 — `fn in_stated_enum_order(violation: &Violation) -> Violation { service_common::validation_message::in_stated_enum_order(violation, STATED_ENUM_VALUE_SETS) }`
- services/service-com-amazonaws-pricing-awspricelistservice/src/service/enum_value_set.rs:65 — `in_stated_enum_order(violation, STATED_ENUM_VALUE_SETS)`
- services/service-com-amazonaws-polly-parrot-v1/src/service/validation.rs:104 — `in_stated_enum_order(violation, STATED_ENUM_VALUE_SETS)`

THE DATA THE ROWS WOULD CARRY, unchanged, in services/.../src/state.rs:221 and :228:
```
    pub const VALUE_SET_ORDER: &'static [Self] = &[Self::Feature, Self::Type, Self::Severity];
...
    pub const VALUE_SET_ORDER: &'static [Self] = &[Self::NotEquals, Self::Equals];
```

TEST COVERAGE that must stay green and unchanged — services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/tests/all/validation_message_wording.rs:340 `an_enum_refusal_lists_the_value_set_in_the_order_the_service_states_it`, :889 `the_stated_value_set_is_a_re_ordering_of_the_published_members`, :1177 `the_order_a_refusal_lists_a_value_set_in_is_the_order_the_service_holds`, pinning `FILTER_NAME_SET = "[FEATURE, TYPE, SEVERITY]"` (:54) and `MATCH_OPTION_SET = "[NOT_EQUALS, EQUALS]"` (:61); plus src/state.rs:220 which already names that suite as the pin for the ordering data.

## Steps to Reproduce

1. Open services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs and read `as_stated` (lines 355-366) and `stated_value_set` (lines 370-380).
2. Open services/common/src/validation_message.rs and read `StatedEnumValueSets` (line 1260), `stated_enum_value_set` (lines 1270-1282) and `in_stated_enum_order` (lines 1294-1309): the same match on `ViolationKind::EnumValue`, the same set-equality lookup of the declared values, the same 'return the violation unchanged' fallbacks.
3. Confirm the shared crate is already a dependency of this crate: list_recommended_actions.rs:437 calls `service_common::validation_message::requirement` on the very refusal path that consumes `as_stated`.
4. Confirm the shared reader is the workspace's single home for this rule: `grep -rn in_stated_enum_order services/ --include=*.rs` lists ~30 service crates delegating to it (e.g. directconnect/src/service.rs:80, pricing/src/service/enum_value_set.rs:65, polly/src/service/validation.rs:104), and services/common/src/validation_message.rs:125-127 documents it as that home with the rows' data staying in the service crate.
5. Run `cargo test -p service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions` and observe tests/all/validation_message_wording.rs pins the stated orders `[FEATURE, TYPE, SEVERITY]` and `[NOT_EQUALS, EQUALS]` — the delegation must leave every one of those strings byte-identical.
