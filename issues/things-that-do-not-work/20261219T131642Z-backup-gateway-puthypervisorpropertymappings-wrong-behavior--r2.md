Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 730cc24ffc7d60da8fd3acd120d6185223ec15e8

# A property-mappings put marks only the lowest-ARN of several gateways serving one hypervisor as reached

_Filed: 2026-12-19T13:16:42Z_
_Operation: PutHypervisorPropertyMappings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `730cc24ffc7d60da8fd3acd120d6185223ec15e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate deliberately lets SEVERAL gateways be associated with ONE hypervisor: `associate_gateway_to_server` checks only that the GATEWAY being associated is not already linked to a different server, and the association suite pins rows with two and three gateways associated with a single imported hypervisor.

But the serving-appliance lookup the property-mappings put is gated on, and the record it marks as reached, resolve that one-to-many relation with `Iterator::find` — i.e. the single lowest `gateway/<id>` ARN in the BTreeMap key order. So when two or three gateways serve one hypervisor, `PutHypervisorPropertyMappings` moves the `LastSeenTime` of exactly one of them and silently leaves the others standing, although `serves_hypervisor` says every one of them is "the appliance ASSOCIATED with the hypervisor" and the state module's own rule says the field is "moved by every call this service carries out ON that appliance … the property mappings it applies to the entities of the hypervisor it serves". A reader of `GetGateway` for the other serving gateways is told the appliance was never contacted by a call it must have applied.

The crate's appliance-reached census never exercises the case: its scene seeds exactly ONE serving gateway plus a "bystander" that serves no hypervisor at all, so the N-serving-gateways shape the association suite creates is pinned nowhere.

## Evidence

The relation is one-to-many by construction — `services/.../src/state.rs:2486-2492` only guards the gateway's own current link:
```
        if let Some(current) = &gateway.hypervisor_arn {
            if *current != server_arn {
                return Err(AssociationRefusal::AlreadyAssociated(current.clone()));
            }
        }
        gateway.hypervisor_arn = Some(server_arn);
```
and nothing consults the other gateway records (`state.rs:2469-2493`).

That shape is pinned as intended by `services/.../tests/all/gateway_server_association.rs:262-282`:
```
        Row {
            case: "two gateways sharing one FQDN host",
            name: "hv-two",
            host: "hypervisor-two.example.com",
            gateways: &["gw-two-a", "gw-two-b"],
```
```
        Row {
            case: "three gateways, each association sent twice",
            name: "hv-four",
            ...
            gateways: &["gw-four-a", "gw-four-b", "gw-four-c"],
```
with every gateway of a row associated to the same `server_arn` (`gateway_server_association.rs:296-302`).

Yet the lookup is singular — `services/.../src/state.rs:2698-2716`:
```
    /// The gateway ASSOCIATED with the hypervisor `hypervisor_arn` names, if any.
...
    pub fn gateway_for_hypervisor(&self, hypervisor_arn: &str) -> Option<&StoredGateway> {
        self.gateways
            .values()
            .find(|gateway| serves_hypervisor(gateway, hypervisor_arn))
    }
```
and `state.rs:1376-1377` makes every linked gateway satisfy that predicate:
```
fn serves_hypervisor(gateway: &StoredGateway, hypervisor_arn: &str) -> bool {
    gateway.hypervisor_arn.as_deref() == Some(hypervisor_arn)
}
```
The write marks only that one — `services/.../src/state.rs:2748-2757`:
```
    pub fn set_property_mappings(
        &mut self,
        arn: &str,
        mappings: StoredPropertyMappings,
        now: SystemTime,
    ) -> Option<StoredHypervisor> {
        self.hypervisors.get_mut(arn)?.property_mappings = Some(mappings);
        if let Some(gateway) = self.gateway_for_hypervisor_mut(arn) {
            gateway.mark_seen(now);
        }
```
against the rule it is said to honour, `services/.../src/state.rs:187-201`:
```
//! WHEN the appliance was last heard from ([`StoredGateway::last_seen_time`]) is stamped
//! when the record is minted and moved by every call this service carries out ON that
//! appliance ([`StoredGateway::mark_seen`], the one writer after the mint): a call whose
//! write the appliance itself applies — ... and the property mappings it applies to the
//! entities of the hypervisor it serves
//! ([`...::set_property_mappings`])
//! — takes effect only because the appliance was reached, which is the fact that field
//! states.
```
The handler reaches both through that single lookup — `services/.../src/ops/put_hypervisor_property_mappings.rs:295` (`if store.gateway_for_hypervisor(&input.hypervisor_arn).is_none()`) and `:315-319` (`store.set_property_mappings(...)`).

Test coverage: the appliance census seeds exactly one serving gateway and one non-serving bystander — `services/.../tests/all/appliance_reached_by_a_hypervisor_named_call.rs:242-250` ("a hypervisor carrying mappings, the gateway that serves it, and a second gateway that serves no hypervisor at all") and asserts only `:353-360` that the bystander stands. No case covers two gateways serving one hypervisor, so the divergence is unpinned.

## Steps to Reproduce

1. Issue two activation keys and `CreateGateway` twice to mint gateways G1 and G2 in one region.
2. `ImportHypervisorConfiguration` to mint hypervisor H in the same region.
3. `AssociateGatewayToServer` G1 -> H, then `AssociateGatewayToServer` G2 -> H; both answer 200 (the shape `tests/all/gateway_server_association.rs:262-282` pins).
4. `GetGateway` on G1 and on G2 and note both report H's `HypervisorId`, i.e. both serve H.
5. Wait a moment, then call `PutHypervisorPropertyMappings` for H with a valid `IamRoleArn` and mapping list; it answers 200.
6. `GetGateway` on G1 and on G2: only the gateway whose ARN sorts first has its `LastSeenTime` moved into the window of the put; the other still reports the instant it last stood at, although `serves_hypervisor` says it too is the appliance that applies H's mappings.
