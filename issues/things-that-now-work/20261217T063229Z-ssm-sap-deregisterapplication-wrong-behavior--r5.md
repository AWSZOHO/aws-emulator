Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: a83e9cd94811d590299f9cf413c4496f08be31a6

# RegionState::is_empty's doc claims a partition returns to "holds nothing at all" once its last application is deregistered, which the same file's deregistration contract and the crate's own test both deny

_Filed: 2026-12-17T06:32:29Z_
_Operation: DeregisterApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a83e9cd94811d590299f9cf413c4496f08be31a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RegionState::is_empty` is the predicate `ComAmazonawsSsmsapSsmsapState::settle` reclaims a Region partition by. Its doc says the "holds nothing at all" state is "the one a partition returns to when its last application is deregistered".

The code under that sentence requires `operations` and `configuration_check_operations` to be empty as well, and `RegionState::deregister_application`'s doc — 70 lines above, in the same file — states in so many words that those records STAY after a deregistration. Every registration files one (`RegisterApplication` -> `record_operation_outcome`), and records only ever leave the store by eviction above `MAX_RETAINED_OPERATIONS`, so after deregistering the last application of a Region `is_empty()` is FALSE for every Region an application was ever registered in. The partition therefore never returns to the state the doc names, and the crate's own test asserts exactly the opposite of the doc ("a Region still holding the record of its calls must keep its partition").

So one of the two sentences in `src/state.rs` is wrong, and a reader who trusts `is_empty`'s will conclude that deregistering the last application frees a slot against `MAX_REGIONS` when it does not.

## Evidence

The false claim, `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2385-2393`:
```rust
    /// Whether this Region holds nothing at all — the state an unused partition is in,
    /// and the one a partition returns to when its last application is deregistered.
    pub fn is_empty(&self) -> bool {
        self.applications.is_empty()
            && self.operations.is_empty()
            && self.configuration_check_operations.is_empty()
            && self.tags_by_arn.is_empty()
            && self.resource_permissions.is_empty()
    }
```

The contract in the same file that denies it, `src/state.rs:2313-2317`:
```rust
    /// Its OPERATION records STAY, of both kinds: the `Operation`s `GetOperation` resolves
    /// and the `ConfigurationCheckOperation`s `GetConfigurationCheckOperation` resolves are
    /// alike the history of calls already made, which each reader resolves by the ids those
    /// calls handed out and [`MAX_RETAINED_OPERATIONS`] bounds ...
```
and the deregistration itself, `src/state.rs:2326-2331`, which removes only the application and the per-resource holdings:
```rust
    pub fn deregister_application(&mut self, application_id: &str) -> Option<StoredApplication> {
        let application = self.applications.remove(application_id)?;
        let destroyed = application.resource_arns(arn_region(&application.arn));
        self.forget_destroyed(destroyed);
        Some(application)
    }
```

The crate's own test asserts the opposite of the doc, `tests/all/region_partition_reclamation.rs:300-302` and `:340-345`:
```rust
    // "Holds something" is everything the partition holds, not its applications alone: a
    // deregistration that has completed takes the application with it and leaves the
    // record of the calls already made, so the Region is still one the store keeps.
...
    assert!(
        holds(&emulator, &planted[0]),
        "case \"the emptied-of-applications Region\": a Region still holding the record of \
         its calls must keep its partition, and {} is not held",
        planted[0]
    );
```
and the module doc of that same suite, `tests/all/region_partition_reclamation.rs:11-14`: "\"Holds something\" is everything a partition holds, not its applications alone: a Region whose application has been deregistered still holds the record of the calls already made in it, so it is kept."

The record every registration files, `src/ops/register_application.rs:499-505` (`record_operation_outcome`), is what makes the claim false in every realistic Region rather than only in some.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2385-2386`: `is_empty`'s doc names the "holds nothing at all" state as "the one a partition returns to when its last application is deregistered".
2. Read the body at `src/state.rs:2387-2392`: the predicate also requires `operations` and `configuration_check_operations` to be empty.
3. Read `src/state.rs:2313-2317`: the deregistration contract states those records STAY.
4. Register an application in a fresh Region (`POST /register-application`), which files a `REGISTER_APPLICATION` record (`src/ops/register_application.rs:499`), then `POST /deregister-application` for it.
5. Observe that `RegionState::is_empty()` is false and `ComAmazonawsSsmsapSsmsapState::settle`'s `retain` keeps the partition — pinned by `tests/all/region_partition_reclamation.rs:340-345` — so the partition never returns to the state `is_empty`'s doc names.
