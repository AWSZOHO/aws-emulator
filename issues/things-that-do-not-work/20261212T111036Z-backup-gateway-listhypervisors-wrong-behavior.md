Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 23311b69c27802df91cd3e31ec543c8f03c479c8

# ListHypervisors' own module doc says it lists "the hypervisors persisted in crate::state", while the handler under it lists only the records of the request's region

_Filed: 2026-12-12T11:10:36Z_
_Operation: ListHypervisors | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `23311b69c27802df91cd3e31ec543c8f03c479c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/list_hypervisors.rs` opens by stating, in one sentence, exactly which records the operation reports and how it narrows them: "Lists the hypervisors persisted in [`crate::state`], ordered by their ARNs, one `MaxResults`-sized page at a time". The handler 130 lines below does NOT do that: it reads the region the request was signed for and hands it to `page_of_hypervisors`, which drops every record of another region before the page is cut — so the listing reports the hypervisors of ONE region, not "the hypervisors persisted in crate::state".

The region scope is not an accident of this handler: `src/state.rs`'s own module doc states it as a rule spanning every listing of this service, `page_of_hypervisors`' doc says it shares `page_of_gateways`' contract "region scope included", and `tests/all/regional_listing_scope.rs` pins it for all three listings. The sibling listing handler states the rule correctly in the very same opening position — `src/ops/list_gateways.rs:4` reads "Lists the gateways of the region the request was addressed to, persisted in [`crate::state`]" — so the two files describe one rule two different ways, and only one of them matches the code.

The consequence is concrete for a maintainer: the @op summary is the first thing read to learn what a listing reports, and this one says a scope-free listing where the handler implements a regional one. The code side is pinned by a test suite, so the doc sentence is the stale half and should name the region scope the way `list_gateways.rs` does.

The identical sentence is in `src/ops/list_virtual_machines.rs:4-12`, which enumerates the one filter it does mention (`HypervisorArn`) and likewise omits the region, so a fix should correct both opening summaries.

## Evidence

The doc that claims the whole store — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/list_hypervisors.rs:3-8`:
```
//! @op ListHypervisors
//! Lists the hypervisors persisted in [`crate::state`], ordered by their ARNs, one
//! `MaxResults`-sized page at a time. @readonly: it writes nothing — each record's
//! `State` is READ off the activation instant the import stored
//! ([`crate::state::StoredHypervisor::state_as_of`]), so listing never moves a
//! hypervisor's state. This is the ONLY file to touch for this operation.
```

The handler under it, which narrows to one region — `src/ops/list_hypervisors.rs:142-146`:
```
        // A hypervisor is REGIONAL — its ARN carries the region the import that minted it
        // was signed for — so, exactly as for every other listing of this service, the
        // region the listing request was addressed to is what decides which records are
        // part of it: one store serves every region a client addresses.
        let region = crate::state::request_region(ctx.parts());
```
and `src/ops/list_hypervisors.rs:178`:
```
        let page = store.page_of_hypervisors(&region, after.as_deref(), limit);
```

The store's own statement of the rule — `src/state.rs:106-110`:
```
//! Every resource of this service is REGIONAL — its region is a segment of the
//! ARN it is minted and keyed under — so every listing reports only the records of the
//! region the listing request itself was addressed to ([`arn_is_in_region`], applied
//! before the page is cut), whichever resource it lists: one store serves every region a
//! client addresses, and a listing is an account-and-region listing, never a listing of
//! every region at once.
```
and `src/state.rs:2583-2585` (`page_of_hypervisors`):
```
    /// One page of the hypervisors of `region`, in ARN order — the order `ListHypervisors`
    /// reports them in. Same contract as [`Self::page_of_gateways`], whose implementation
    /// it shares, region scope included.
```

The sibling handler doc that states it correctly — `src/ops/list_gateways.rs:3-6`:
```
//! @op ListGateways
//! Lists the gateways of the region the request was addressed to, persisted in
//! [`crate::state`], one `MaxResults`-sized page at a time. @readonly: it writes nothing.
//! This is the ONLY file to touch for this operation.
```

The same omission in the third listing — `src/ops/list_virtual_machines.rs:3-12`:
```
//! @op ListVirtualMachines
//! Lists the virtual machines persisted in [`crate::state`], ordered by their ARNs, one
//! `MaxResults`-sized page at a time, holding only the machines of the hypervisor the
//! request names when it names one.
```

Test coverage of the behaviour the doc misdescribes — `tests/all/regional_listing_scope.rs:3-4`:
```
//! End-to-end tests for the REGION scope of this service's listings: `ListGateways`,
//! `ListHypervisors` and `ListVirtualMachines`.
```
with the driven table at `tests/all/regional_listing_scope.rs:270-278` (`"ListGateways"`, `"ListHypervisors"`, `"ListVirtualMachines"`).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/list_hypervisors.rs:3-8` and read the @op summary: "Lists the hypervisors persisted in [`crate::state`], ordered by their ARNs, one `MaxResults`-sized page at a time" — no region named.
2. Read the handler in the same file at `:142-146` and `:178`: it reads `crate::state::request_region(ctx.parts())` and passes it to `store.page_of_hypervisors(&region, ...)`.
3. Open `src/state.rs:2583-2593`: `page_of_hypervisors` delegates to `page_of_in_region`, whose doc says "A record of another region is not part of the listing at all ([`arn_is_in_region`]): the filter is applied before the page is cut" — so the records of other regions are never reported.
4. Compare `src/ops/list_gateways.rs:3-6`, whose summary names the scope in the same position: "Lists the gateways of the region the request was addressed to".
5. Confirm the code side is pinned, so the doc is the stale half: `tests/all/regional_listing_scope.rs:3-4` and its table at `:270-278` drive `ListHypervisors` from two regions and assert each endpoint reports only its own records.
6. Note `src/ops/list_virtual_machines.rs:3-12` carries the identical scope-free sentence while enumerating its one `HypervisorArn` filter, so both summaries need the region scope stated.
