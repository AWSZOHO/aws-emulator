Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: e9eb9b301f49734a51123c244bd6567ab4549344

# State the request-region scope once: test_hypervisor_configuration open-codes arn_is_in_request_region instead of calling it

_Filed: 2026-12-16T08:18:13Z_
_Operation: TestHypervisorConfiguration | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e9eb9b301f49734a51123c244bd6567ab4549344`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` declares ONE function for the question "is this ARN one of the region the request was addressed to?" — `arn_is_in_request_region(arn, parts)`, whose whole body is `arn_is_in_region(arn, &request_region(parts))`. Its doc calls it "the question every operation of this service that resolves a single ARN answers before it reads or writes the record it names".

`src/ops/test_hypervisor_configuration.rs` needs exactly that question for the hypervisor half of the configuration under test (the hypervisor is named by `Host`, so it gets no `resolve_resource_arn` gate), and instead writes the composition out by hand: it reads `crate::state::request_region(ctx.parts())` into a local and then filters the host matches with `crate::state::arn_is_in_region(&record.arn, &region)`. That is the same two-step rule the state module already states, now written in two places, so a change to how a request's region is read (or how it is normalised against an ARN segment's spelling) has to be made twice or the handler silently drifts from the gate every other operation of this service goes through.

The duplication is visible from the call graph: `arn_is_in_request_region` has exactly one caller in the crate (`resolve_resource_arn`), and the only other place the composition appears is this handler, spelled out rather than called. Replacing lines 230 and 277 with a single `crate::state::arn_is_in_request_region(&record.arn, ctx.parts())` removes the second copy and changes no response — the predicate is byte-for-byte the same — so every existing assertion keeps passing.

## Evidence

The one place the crate states the rule — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:3950-3964`:
```
/// Whether the request `parts` describes resolves `arn` AT ALL — the question every
/// operation of this service that resolves a single ARN answers before it reads or writes
/// the record it names.
...
pub fn arn_is_in_request_region(arn: &str, parts: &::http::request::Parts) -> bool {
    arn_is_in_region(arn, &request_region(parts))
}
```

The second copy, written out in the handler — `src/ops/test_hypervisor_configuration.rs:230`:
```
        let region = crate::state::request_region(ctx.parts());
```
and `src/ops/test_hypervisor_configuration.rs:274-278`:
```
        let at_host: Vec<_> = store
            .hypervisors_for_host(&input.host)
            .into_iter()
            .filter(|record| crate::state::arn_is_in_region(&record.arn, &region))
            .collect();
```

That the helper has only one other caller, so the hand-rolled span is the whole second copy — `grep -n 'arn_is_in_request_region\|arn_is_in_region' src/ src/ops/`:
```
src/state.rs:3946: pub fn arn_is_in_region(arn: &str, region: &str) -> bool {
src/state.rs:3962: pub fn arn_is_in_request_region(arn: &str, parts: &::http::request::Parts) -> bool {
src/state.rs:4008:     if !arn_is_in_request_region(arn, parts) {
src/ops/test_hypervisor_configuration.rs:277:             .filter(|record| crate::state::arn_is_in_region(&record.arn, &region))
```

That the crate has already accepted this exact class of consolidation for the sibling handler — the FIXED issue `20261201T214453Z-backup-gateway-associategatewaytoserver-maintainability.md`, "State the region-scope rule once: associate_gateway_to_server re-applies the region filter its caller has already applied through resolve_resource_arn".

Test coverage that must stay unchanged (and does, the predicate being identical):
* `tests/all/regional_single_resource_scope.rs:673-744`, `async fn a_configuration_test_resolves_the_hosts_of_its_own_region()` — "a host configured only in the neighbour, from the owner" / "a host configured only in the owner, from the neighbour" rows, driving `TestHypervisorConfiguration` over the wire in two regions;
* `tests/all/missing_resource_refusal_has_one_constructor.rs:751-773` — the host rows of the missing-hypervisor census;
* `tests/all/hypervisor_configuration_test.rs` — the operation's own end-to-end suite.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:3962` and read `arn_is_in_request_region`, whose body is `arn_is_in_region(arn, &request_region(parts))` and whose doc (`:3950-3952`) calls it "the question every operation of this service that resolves a single ARN answers".
2. Open `src/ops/test_hypervisor_configuration.rs:230` and `:274-278` and read the same composition written out by hand: `request_region(ctx.parts())` into a local, then `arn_is_in_region(&record.arn, &region)` as the filter on the host matches.
3. Run `grep -rn 'arn_is_in_request_region\|arn_is_in_region' src/` — the helper has exactly one caller (`resolve_resource_arn`, `src/state.rs:4008`), and the handler is the only other place the two-step rule appears.
4. Substitute `crate::state::arn_is_in_request_region(&record.arn, ctx.parts())` for the filter and drop the now-unused `region` local; confirm `tests/all/regional_single_resource_scope.rs::a_configuration_test_resolves_the_hosts_of_its_own_region`, `tests/all/missing_resource_refusal_has_one_constructor.rs` and `tests/all/hypervisor_configuration_test.rs` still pass — the predicate is identical, so no response changes.
