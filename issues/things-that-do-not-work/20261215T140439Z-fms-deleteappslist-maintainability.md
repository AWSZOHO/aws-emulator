Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 299f0c5c7835b3d0c1a68fe349f03642163d004d

# The namespaced-list store rule is written twice in state.rs — one resolver and one deleter per list collection

_Filed: 2026-12-15T14:04:39Z_
_Operation: DeleteAppsList | Class: maintainability_

> _Note: this issue was identified against the code base at commit `299f0c5c7835b3d0c1a68fe349f03642163d004d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate keeps Firewall Manager MANAGED (default) lists and customer-created lists in two namespaces of one id space, and states that namespace rule in THREE places for the applications lists and the SAME three for the protocols lists.

The PAGE half of the rule was already single-homed: `crate::state::namespaced_list_page`, generic over the `NamespacedListRecord` trait, is "The ONE copy of the page rule both `DefaultLists`-selected listings follow, so neither can drift from the other", and `ListAppsLists` / `ListProtocolsLists` both call it.

The LOOKUP half and the DELETE half were not. `apps_list_in_namespace` and `protocols_list_in_namespace` are byte-for-byte the same expression over two different maps, and `delete_customer_apps_list` / `delete_customer_protocols_list` are the same four-step body (resolve in the customer namespace → remove the record → refresh the ARN-keyed tag index → report whether there was a list) written twice. Each second copy's own doc asserts an invariant two copies cannot enforce — "the same namespace rule, so the two deleters cannot disagree about what a customer may remove" — which is exactly the claim that made the page rule worth single-homing.

The two copies can drift: a change to which namespace a customer delete addresses, or to whether a delete drops the tag-index entry, has to be made twice, and nothing in the crate fails if only one copy is changed. The `NamespacedListRecord` trait the crate already defines is the seam: giving it the record's ARN alongside `default_list()` lets ONE generic resolver and ONE generic deleter serve both collections, exactly as `namespaced_list_page` already serves both pages.

The fix is internal to `crate::state`: the two public method names can stay as thin forwarders, so no handler, no response and no existing test changes.

## Evidence

Copy 1 of the namespace resolver — services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:2587-2595:

```
    pub fn apps_list_in_namespace(
        &self,
        list_id: &str,
        default_list: bool,
    ) -> Option<&AppsListRecord> {
        self.apps_lists
            .get(list_id)
            .filter(|record| record.default_list == default_list)
    }
```

Copy 2, with a doc that names it a copy — state.rs:2597-2608:

```
    /// [`Self::apps_list_in_namespace`] for protocols lists, whose namespaces
    /// `GetProtocolsList`'s `DefaultList` and `ListProtocolsLists`'
    /// `DefaultLists` split the same way.
    pub fn protocols_list_in_namespace(
        &self,
        list_id: &str,
        default_list: bool,
    ) -> Option<&ProtocolsListRecord> {
        self.protocols_lists
            .get(list_id)
            .filter(|record| record.default_list == default_list)
    }
```

Copy 1 of the customer-delete rule — state.rs:2619-2630:

```
    pub fn delete_customer_apps_list(&mut self, list_id: &str) -> bool {
        let Some(arn) = self
            .apps_list_in_namespace(list_id, false)
            .map(|record| record.list_arn.clone())
        else {
            return false;
        };
        self.apps_lists.remove(list_id);
        // The record is gone, so the single index writer drops its entry.
        self.refresh_tag_index(&arn);
        true
    }
```

Copy 2, whose doc claims the two cannot disagree — state.rs:2632-2646:

```
    /// [`Self::delete_customer_apps_list`] for protocols lists: the same
    /// namespace rule, so the two deleters cannot disagree about what a
    /// customer may remove.
    pub fn delete_customer_protocols_list(&mut self, list_id: &str) -> bool {
        let Some(arn) = self
            .protocols_list_in_namespace(list_id, false)
            .map(|record| record.list_arn.clone())
        else {
            return false;
        };
        self.protocols_lists.remove(list_id);
        // The record is gone, so the single index writer drops its entry.
        self.refresh_tag_index(&arn);
        true
    }
```

The crate ALREADY proved this generifiable for the other half of the same rule — state.rs:4296-4320 (the trait) and state.rs:4337-4343 (its doc):

```
pub trait NamespacedListRecord {
    /// Whether this list is a Firewall Manager MANAGED (default) list.
    fn default_list(&self) -> bool;
}

impl NamespacedListRecord for AppsListRecord { … }
impl NamespacedListRecord for ProtocolsListRecord { … }
```

```
/// The ONE copy of the page rule both `DefaultLists`-selected listings follow,
/// so neither can drift from the other: the page starts at the boundary
/// `next_token` names … holds only the lists of the selected namespace …
```

The two call sites that would be unaffected by the fix — src/ops/delete_apps_list.rs:189 (`if !store.delete_customer_apps_list(&input.list_id)`) and src/ops/delete_protocols_list.rs:190 (`if !store.delete_customer_protocols_list(&input.list_id)`).

Test coverage that pins the behaviour the refactor must preserve, asserting the rule across BOTH deletes — services/service-com-amazonaws-fms-awsfms-20180101/tests/all/managed_list_deletion.rs:7-12:

```
//! The rule asserted here, in one sentence: Firewall Manager keeps AWS-MANAGED
//! (default) lists and customer-created lists in separate namespaces, and an
//! operation whose request carries no namespace selector resolves a `ListId`
//! only among the CUSTOMER lists — so a delete removes a customer list and
//! answers the modelled `ResourceNotFoundException`, changing nothing, for an id
//! that names a managed list.
```

plus tests/all/apps_list_lifecycle.rs, tests/all/protocols_list_lifecycle.rs (the Get/Put namespace resolution) and tests/all/namespaced_list_page_single_rule.rs (the already-single-homed page half).

## Steps to Reproduce

1. Open services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs and read lines 2587-2646.
2. Observe `apps_list_in_namespace` (2587-2595) and `protocols_list_in_namespace` (2600-2608): the same `get(list_id).filter(|record| record.default_list == default_list)` expression, written once per collection.
3. Observe `delete_customer_apps_list` (2619-2630) and `delete_customer_protocols_list` (2635-2646): the same resolve → remove → `refresh_tag_index` → report body, written once per collection, the second doc-commented as "the same namespace rule, so the two deleters cannot disagree".
4. Compare with state.rs:4305-4320 and 4350-4379, where the PAGE half of the identical namespace rule is already written once, generic over the `NamespacedListRecord` trait both record types implement.
5. Change one copy only — e.g. make `delete_customer_apps_list` stop calling `refresh_tag_index` — and run `cargo test -p service-com-amazonaws-fms-awsfms-20180101`: the protocols-list copy still behaves the old way, so the two deleters now disagree about whether a deleted list's tags outlive it, which is precisely what the second copy's doc says cannot happen.
