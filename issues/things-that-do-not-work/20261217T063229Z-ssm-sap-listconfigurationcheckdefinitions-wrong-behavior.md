Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: a83e9cd94811d590299f9cf413c4496f08be31a6

# ListConfigurationCheckDefinitions takes the store guard without settling, so it is the one request of this service that does not run the store's clock pass or reclaim an empty Region partition

_Filed: 2026-12-17T06:32:29Z_
_Operation: ListConfigurationCheckDefinitions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a83e9cd94811d590299f9cf413c4496f08be31a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsSsmsapSsmsapState::settle` is this crate's single store-maintenance pass: it materialises every change the clock already owes in EVERY Region and then drops every Region partition that holds nothing. Its own doc states that it "runs for every Region on every request", and `RegionState::settle`'s doc states "Every handler calls this first". The crate's reclamation test restates the rule as "A partition that holds nothing is dropped by the next request, whichever operation and whichever regional endpoint that request is".

`ListConfigurationCheckDefinitions` is the only one of this service's 27 handlers that takes the store guard and never calls `state.settle(...)`: it locks the store solely to read `page_token_key()`. So a request to that operation is a request that does NOT run the pass the three sentences above claim every request runs — an empty Region partition (one left behind by a `RegisterApplication` whose `apply_tags` ceiling refusal fires after `region_entry` minted it) survives that request and keeps counting against `MAX_REGIONS`, where every sibling operation would have dropped it. Either the handler has to settle like its 26 siblings, or the three "every request / every handler / whichever operation" claims have to be narrowed to exclude it.

## Evidence

The handler, `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_configuration_check_definitions.rs:160-168` — the lock is taken and `settle` is never called:
```rust
        // The one thing the store decides about this listing: the secret its continuation
        // tokens are authenticated under, so a token names a position only in the store
        // that handed it out. Nothing else is read, and nothing is written.
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListConfigurationCheckDefinitionsErrorModeled::InternalServerException(
                crate::state::store_unavailable(),
            )
        })?;
        let page_tokens = state.lock().page_token_key();
```

The claim it breaks, `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:3111-3123`:
```rust
    pub fn settle(&mut self, now: SystemTime) {
        for region in self.regions.values_mut() {
            region.settle(now);
        }
        // Settling a Region can empty it (the last deregistration it held completed), and
        // a partition that holds nothing is not one this store has to keep. This is the ONE
        // place the store reclaims a partition: it runs for every Region on every request,
        // so there is nothing a per-Region reclamation could add, ...
        self.regions.retain(|_, region| !region.is_empty());
    }
```
and `src/state.rs:2132-2134`:
```rust
    /// Every handler calls this first, so each one reports the same thing about a
    /// resource at the same instant.
```

The test that states the same rule for every operation, `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/region_partition_reclamation.rs:6-9`:
```rust
//! RULE under test: the store keeps a Region partition exactly while that Region holds
//! something. A partition that holds nothing is dropped by the next request, whichever
//! operation and whichever regional endpoint that request is, ...
```
Its row table (`drives()`, lines 61-112) covers seven operations — a listing, a read, a tag read, a refused grant, a refused start, a refused deregistration, a listing of operations — and `ListConfigurationCheckDefinitions` is in none of them, so the one operation that breaks the rule is the one the census does not drive.

Every other handler settles (grep of `src/ops` for `state.settle`): `delete_resource_permission.rs:178`, `deregister_application.rs:156`, `get_application.rs:154`, `get_component.rs:158`, `get_configuration_check_operation.rs:154`, `get_database.rs:160`, `get_operation.rs:147`, `get_resource_permission.rs:158`, `list_applications.rs:153`, `list_components.rs:164`, `list_configuration_check_operations.rs:181`, `list_databases.rs:159`, `list_operation_events.rs:174`, `list_operations.rs:163`, `list_sub_check_results.rs:162`, `list_sub_check_rule_results.rs:161`, `list_tags_for_resource.rs:171`, `put_resource_permission.rs:172`, `register_application.rs:209`, `start_application.rs:169`, `start_application_refresh.rs:190`, `start_configuration_checks.rs:163`, `stop_application.rs:260`, `tag_resource.rs:176`, `untag_resource.rs:179`, `update_application_settings.rs:163`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:3115-3122`: the reclamation comment claims the pass "runs for every Region on every request", and `src/state.rs:2132-2134` claims "Every handler calls this first".
2. Read `tests/all/region_partition_reclamation.rs:6-9`: the rule is restated as dropping an empty partition "by the next request, whichever operation and whichever regional endpoint that request is".
3. Grep `src/ops` for `state.settle`: 26 handlers call it; `src/ops/list_configuration_check_definitions.rs` does not — line 168 takes the guard only for `page_token_key()`.
4. Plant an empty partition the way `tests/all/region_partition_reclamation.rs:123-129` does (`state.region_entry(region)`), then send `POST /list-configuration-check-definitions`.
5. Read `state.region_count()` / `state.holds_region(region)`: the empty partition is still held, where any of the seven operations the test drives would have reclaimed it.
