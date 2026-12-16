Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 94b37930c3491c9734cd602a1696857fe6003a19

# A host is placed into a spread (or precision-time) placement group, although the operation's own documentation says the parameter specifies a cluster or partition placement group

_Filed: 2026-12-16T15:04:27Z_
_Operation: CreateEnvironmentHost | Class: validation_

> _Note: this issue was identified against the code base at commit `94b37930c3491c9734cd602a1696857fe6003a19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateEnvironmentHost`'s own documentation states which placement groups the `placementGroupId` parameter takes: "You can use the `placementGroupId` parameter to specify a cluster or partition placement group to launch EC2 instances into." The crate resolves that member against the account's Amazon EC2 store by EXISTENCE ONLY — it never reads the group's `strategy` — so a `pg-` id naming a group the caller created with `Strategy=spread` (or `precision-time`, the other two strategies EC2 mints) is accepted, the host is stored, the bare metal instance is launched into that group, and every later `ListEnvironmentHosts` reports the host as placed in a group of a strategy the operation documents the parameter as not taking.

The same helper serves `CreateEnvironment`'s `hosts` entries, so both create paths admit it; the fix belongs in the one helper.

This is also against the crate's own stated convention for exactly this kind of member. `crate::state` enforces documented value DOMAINS over and above the modelled shape wherever the documentation states one — a `vlanName` other than `hcx` is refused because "hcx is the only accepted VLAN name at this time", and an account setting name outside the documented list is refused because "the modelled `@length`/`@pattern` on the two members are the SHAPE of a setting, not the domain of one". `placementGroupId`'s modelled `^pg-[a-f0-9]{8}([a-f0-9]{9})?$` is likewise only the SHAPE of a placement group id; the documented domain (cluster or partition) is never applied.

The fact needed to apply it is already readable: the account's EC2 store keeps each group's strategy.

## Evidence

Smithy, `CreateEnvironmentHost` operation documentation (smithy_query(query="doc", shape="CreateEnvironmentHost")), verbatim:
> "You can use the `placementGroupId` parameter to specify a cluster or partition placement group to launch EC2 instances into."

Handler path — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment_host.rs:320-329 resolves the reference through the shared helper:
```
        if !placement_conflict {
            failures.extend(crate::state::ec2_resources::host_placement_failures(
                &*self.engine,
                &[crate::state::ec2_resources::HostPlacementReferences {
                    member_prefix: "host",
                    placement_group_id: input.host.placement_group_id.as_deref(),
```

The helper — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state/ec2_resources.rs:526-534 — tests membership of the id and nothing else; `strategy` is never read:
```
        if let Some(placement_group_id) = host
            .placement_group_id
            .filter(|id| !store.placement_groups.contains_key(*id))
        {
            failures.push(invalid_placement_group_clause(
                &format!("{}.placementGroupId", host.member_prefix),
                placement_group_id,
            ));
        }
```
Its doc (ec2_resources.rs:502-504) scopes itself to existence alone: "Every failure of the precondition that the EC2 resources a requested host is PLACED on exist in the account's own Amazon EC2 store".

The crate's own sibling enforcement of a documented domain — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:2177-2179 and 2193-2201:
```
    /// 1. `vlan_name` is [`HCX_FUNCTION`] — "hcx is the only accepted VLAN name at this
    ///    time" (`vlanName` doc) — so every other VLAN of the environment, and every
    ///    name that is no VLAN at all, is refused;
...
        if vlan_name != HCX_FUNCTION {
            return Err(field_validation_error(
```
and state.rs:3077-3082:
```
/// So the modelled `@length(1..128)` and `@pattern ^[a-zA-Z0-9]+$` on the two members are
/// the SHAPE of a setting, not the domain of one: a name outside this list, ... are each inside
/// that shape and outside the documented domain, and are refused with
/// `PutAccountSettings`'s modelled `ValidationException`
```

The strategy is available to read: services/service-com-amazonaws-ec2-amazonec2/src/ops/types/shared_types.rs:2308 `pub strategy: Option<String>,` on `PlacementGroup`, and services/service-com-amazonaws-ec2-amazonec2/src/ops/create_placement_group.rs:77 documents `Strategy (PlacementStrategy, one of: cluster | partition | precision-time | spread)`, with create_placement_group.rs:196 storing the resolved value — so a caller can mint a spread group over the wire and hand its id to Amazon EVS.

Test coverage: services/service-com-amazonaws-evs-amazonelasticvmwareservice/tests/all/host_placement_references.rs:300-301 says the table carries "a placement group of each strategy the account holds", and its rows (lines 313-328) mint only `cluster` and `partition` groups, both `Expected::Accepted`:
```
    let cluster_group = emulator.placement_group("evs-cluster", "cluster").await;
    let partition_group = emulator.placement_group("evs-partition", "partition").await;
```
No row exercises a `spread` or `precision-time` group, so nothing pins the current acceptance, and no comment or test in the crate states a reason for admitting a strategy the operation doc excludes.

Not covered by the existing (fixed) 20261024T022127Z-evs-createenvironmenthost-validation, which added the EXISTENCE resolution only ("a request naming a placement group, Dedicated Host or key pair the account does not hold is refused") and says nothing about strategy.

## Steps to Reproduce

1. Mount the Amazon EVS and Amazon EC2 emulators on one shared engine.
2. Register a VPC, a service access subnet and a key pair in EC2, then call CreateEnvironment and wait for environmentState=CREATED.
3. Call EC2 CreatePlacementGroup with GroupName=evs-spread and Strategy=spread; note the returned pg- id.
4. Call CreateEnvironmentHost with host={hostName:"esx-9", keyName:<the registered key>, instanceType:"i4i.metal", placementGroupId:<the spread group id>}.
5. Observe HTTP 200 with the host in CREATING, instead of a ValidationException whose fieldList names host.placementGroupId for a group that is neither a cluster nor a partition placement group.
6. Call ListEnvironmentHosts: the host is reported carrying that placementGroupId, and EC2 DescribeInstances reports the instance placed in the spread group.
7. Repeat the same with Strategy=precision-time for the same outcome, and through CreateEnvironment's hosts entries, which resolve the member through the same helper.
