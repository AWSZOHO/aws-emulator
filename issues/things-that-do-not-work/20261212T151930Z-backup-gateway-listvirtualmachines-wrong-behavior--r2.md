Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 189f52edbc55b000cf1952d6aced96c27e4b7244

# ListVirtualMachines' module doc says it lists the machines persisted in crate::state, while the handler 145 lines below lists only the region's

_Filed: 2026-12-12T15:19:30Z_
_Operation: ListVirtualMachines | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `189f52edbc55b000cf1952d6aced96c27e4b7244`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/list_virtual_machines.rs` states its contract twice and the two statements disagree about the SCOPE of the listing.

The module doc (the first thing a reader of the file sees, and the sentence the `@op` marker introduces) says the operation lists "the virtual machines persisted in [`crate::state`] … holding only the machines of the hypervisor the request names when it names one" — the only narrowing it admits is the optional `HypervisorArn` filter. The handler in the same file then applies a SECOND, unconditional narrowing the doc never mentions: the region the request was addressed to, so a machine of another region is not part of the listing at all whatever `HypervisorArn` says.

The sibling listing in the same crate words the same rule correctly — `src/ops/list_gateways.rs:4` says "Lists the gateways of the region the request was addressed to, persisted in [`crate::state`]" — so this crate describes one shared rule (`crate::state::arn_is_in_region`, applied before the page is cut, for all three listings) two different ways, and the file whose doc omits it is the one whose handler comment spells it out most fully.

Consequence: a reader (or a later edit) taking the module doc at its word would expect `ListVirtualMachines` to report every machine the store holds, which is exactly the behaviour `tests/all/regional_listing_scope.rs` exists to forbid. Nothing on the wire is wrong today; the defect is that the file's own stated contract contradicts the code under it.

## Evidence

Module doc, `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/list_virtual_machines.rs:3-12`:

    //! @op ListVirtualMachines
    //! Lists the virtual machines persisted in [`crate::state`], ordered by their ARNs, one
    //! `MaxResults`-sized page at a time, holding only the machines of the hypervisor the
    //! request names when it names one. @readonly: it writes nothing — …

The handler in the SAME file, `list_virtual_machines.rs:149-153`:

    // A virtual machine is REGIONAL — its ARN carries the region of the hypervisor
    // whose inventory discovered it — so, exactly as for every other listing of this
    // service, the region the listing request was addressed to is what decides which
    // records are part of it: one store serves every region a client addresses.
    let region = crate::state::request_region(ctx.parts());

and `list_virtual_machines.rs:196-202` passes that `region` into the page cut:

    let page = store.page_of_virtual_machines(
        &region,
        input.hypervisor_arn.as_deref(),
        after.as_deref(),
        limit,
        ::std::time::SystemTime::now(),
    );

The store applies it as a hard filter, `src/state.rs:2905-2914`:

    page_of_where(
        &self.virtual_machines,
        after,
        limit,
        &[hypervisor_arn],
        |arn, machine| {
            arn_is_in_region(arn, region)
                && machine.discovered_as_of(now)
                && hypervisor_arn.is_none_or(|filter| machine.hypervisor_arn == filter)
        },
    )

The sibling listing states the rule in its module doc, `src/ops/list_gateways.rs:3-6`:

    //! @op ListGateways
    //! Lists the gateways of the region the request was addressed to, persisted in
    //! [`crate::state`], one `MaxResults`-sized page at a time. @readonly: it writes nothing.

Test coverage of the behaviour the doc omits: `tests/all/regional_listing_scope.rs:24` — "asserted on all three listings, unpaged and at a page size that truncates" — and `src/state.rs:106-110`, which states the rule for every listing of this service.

## Steps to Reproduce

1. Read `src/ops/list_virtual_machines.rs:3-12`: the module doc names exactly one narrowing of the listing, the optional `HypervisorArn` filter.
2. Read `src/ops/list_virtual_machines.rs:149-153` and `196-202` in the same file: the handler reads `crate::state::request_region(ctx.parts())` and passes it into `page_of_virtual_machines`, which drops every machine of another region (`src/state.rs:2911`).
3. Compare with the sibling `src/ops/list_gateways.rs:3-6`, whose module doc does say "the gateways of the region the request was addressed to" — one rule, two descriptions.
4. Reconcile the module doc with the handler (and with `src/state.rs:106-110` and `tests/all/regional_listing_scope.rs`), leaving every response and every existing test unchanged.
