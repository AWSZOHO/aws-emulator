Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: a0cdeca4dfb007ba5891fc0295cf65c2928471bf

# UpdateLifecyclePolicy hand-rolls the record's own MultiAvailabilityZone-class derivation, twice, instead of LifecyclePolicyRecord::multi_availability_zone

_Filed: 2026-12-12T10:31:12Z_
_Operation: UpdateLifecyclePolicy | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a0cdeca4dfb007ba5891fc0295cf65c2928471bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`LifecyclePolicyRecord` carries one accessor for the fact "this stored policy carries the class that creates a MultiAvailabilityZone policy": `LifecyclePolicyRecord::multi_availability_zone()`, whose own doc says it is a fact about the RECORD rather than about any request addressing it, and which every other reader of that fact inside `state.rs` calls (`effective_policy_details`, `policy_language`, `replacement_configuration_kind`).

The `UpdateLifecyclePolicy` handler does not call it. It writes the accessor's body out inline — `crate::state::multi_availability_zone_policy(policy.policy_class.as_deref())` — twice in the same function, once to build `DefaultPolicyOnlyRequest` and once, byte-identically, to build `MultiAvailabilityZoneOnlyRequest` seven lines later. So the derivation of one fact about one record exists in three places in this crate: the accessor, and two copies in this handler.

The copies can drift from the accessor the READ path uses. The two inline copies decide which configuration members the update ADMITS; the accessor decides which language/kind the same record REPORTS and is materialized with. If the class derivation is ever widened (for example when `PolicyClassValues` gains a second class, or as part of the open work on what a policy of that class may state), changing `multi_availability_zone()` silently fixes the read and the materialization and leaves the update's two admission gates behind — a policy whose reads call it a MultiAvailabilityZone policy while its own update refuses the members of that class.

This is the same defect shape as the already-fixed `UpdateLifecyclePolicy` maintainability issues r2 ("computes the policy's PolicyKind (and its default resource type) twice in one handler") and r3 ("the either-place configuration member→record-field mapping is implemented a second time, inline in UpdateLifecyclePolicy's body-member write block") — the remaining inline copy of a per-record derivation in the same handler.

The fix replaces both inline expressions with `policy.multi_availability_zone()` (an immutable borrow of the `&mut` the handler already holds, exactly as the sibling calls in `state.rs` take it). No response and no existing test changes.

## Evidence

THE SINGLE-HOMED RULE — services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1284-1295:
```
    /// Whether this policy carries the class that creates a
    /// MultiAvailabilityZone policy, which is a kind of policy in its own right:
    /// ...
    /// The class is fixed when the policy is created
    /// (`UpdateLifecyclePolicyRequest` declares no `PolicyClass` member), so this
    /// is a fact about the record rather than about any request addressing it.
    pub fn multi_availability_zone(&self) -> bool {
        multi_availability_zone_policy(self.policy_class.as_deref())
    }
```

COPY 1 — services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs:267-275:
```
        if let Some(refusal) = (crate::state::DefaultPolicyOnlyRequest {
            default_policy: policy.default_policy,
            body: input.default_policy_only_body_parameters(),
            details: input.policy_details.as_ref(),
            // The class of the policy ADDRESSED: an update declares no
            // `PolicyClass` member, so the class is the one the create fixed.
            multi_availability_zone: crate::state::multi_availability_zone_policy(
                policy.policy_class.as_deref(),
            ),
```

COPY 2, byte-identical expression — services/service-com-amazonaws-dlm-dlm-20180112/src/ops/update_lifecycle_policy.rs:295-301:
```
        if let Some(refusal) = (crate::state::MultiAvailabilityZoneOnlyRequest {
            multi_availability_zone: crate::state::multi_availability_zone_policy(
                policy.policy_class.as_deref(),
            ),
            body: input.cross_region_copy_configuration.is_some(),
            details: input.policy_details.as_ref(),
        })
```

THE READERS THAT DO USE THE ACCESSOR — services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1075 (`if self.multi_availability_zone() {` inside `effective_policy_details`), :1310 (`policy_language_for(self.default_policy, self.multi_availability_zone())`), :1161 (`multi_availability_zone: self.multi_availability_zone(),` inside `replacement_configuration_kind`).

TEST COVERAGE that pins both call sites' behaviour, and so would catch a regression of the fix — services/service-com-amazonaws-dlm-dlm-20180112/tests/all/configuration_member_own_sentence_admission.rs:546-577, which PATCHes a stored MultiAvailabilityZone policy and requires the refusal plus an unchanged stored configuration:
```
        // The same member patched onto a stored policy of the class is refused
        // too, and changes nothing.
        ...
        let patched = patch(&router, &id, replacement).await;
        assert_eq!(
            patched.status, INVALID_REQUEST_STATUS,
```
and services/service-com-amazonaws-dlm-dlm-20180112/tests/all/either_place_configuration_request_body_half.rs:586 / either_place_configuration_one_mapping.rs:457 / cross_region_copy_destinations.rs:303, each creating `"PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY` and then writing it, which is the second call site's gate.

## Steps to Reproduce

1. Open services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:1293 and read `LifecyclePolicyRecord::multi_availability_zone()` and the doc above it (state.rs:1284-1292) declaring it the derivation of that fact for a stored record
2. grep -n 'multi_availability_zone_policy(' services/service-com-amazonaws-dlm-dlm-20180112/src — observe the two inline call sites in ops/update_lifecycle_policy.rs (lines 273-275 and 296-298), both passing `policy.policy_class.as_deref()` from the record the handler already holds
3. grep -n 'self.multi_availability_zone()' services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs — observe that the read projection (:1075), the language derivation (:1310) and the replacement-kind derivation (:1161) all go through the accessor instead
4. Confirm the drift surface: change `multi_availability_zone()` alone (e.g. to admit a second class) and note that the read path and the materialization follow it while the update handler's two admission gates keep the old derivation
5. Run the suites that cover both call sites (tests/all/configuration_member_own_sentence_admission.rs, tests/all/either_place_configuration_request_body_half.rs) and confirm they pass unchanged after replacing both inline expressions with `policy.multi_availability_zone()`
