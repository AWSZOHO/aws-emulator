Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: d0882eb375c42051e0a06f739c966042ffb1cc1d

# GetProtectionStatus can never report an attack: it reads a second, never-written copy of the Shield Advanced attack log the shield crate in the same engine already owns

_Filed: 2026-12-18T06:43:50Z_
_Operation: GetProtectionStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d0882eb375c42051e0a06f739c966042ffb1cc1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetProtectionStatus` serves its documented `Data` document out of `ComAmazonawsFmsAwsfms20180101State::shield_attacks`, a BTreeMap that NO code path in this crate (or any other) ever inserts into — the only three mentions in `src/` are the field declaration, the read in the handler, and the `retain` that deletes entries in `delete_policy`. Every live request therefore answers 200 with `"Data": "[]"`, an empty JSON array, whatever the emulator holds. That is a hollow 200: the handler pages, filters by member account and by the queried period, and mints `NextToken`s over a collection that is permanently empty.

The crate already states the rule this breaks, and already implements it for the OTHER inventory it reports. `crate::state::discovered_resources` / `held_resources` read the EC2, Elastic Load Balancing (v1 and v2), CloudFront, API Gateway and Network Firewall stores through the one shared engine precisely so that Firewall Manager never keeps "a second copy kept here, which nothing would write" (state.rs:4418-4424), and the `shield_attacks` field's own neighbour comment repeats it (state.rs:1516-1519). `shield_attacks` is exactly that second copy.

The justification the field's doc offers — "this emulator stands in for no attack detector" — is contradicted by the workspace: `service-com-amazonaws-shield-awsshield-20160616` holds the Shield Advanced attack log (`pub attacks: Vec<AttackRecord>`), which `DescribeAttack`, `DescribeAttackStatistics` and `ListAttacks` all answer from, and whose record carries exactly the fields this crate projects into the `ProtectionData` entry (`attack_id`, `resource_arn`, `start_time`, `end_time`, `attack_vectors`). The account this crate needs beside them is already derivable from the resource ARN through its own `crate::state::arn_owner_account`. So an attack seeded into the Shield Advanced emulator — the service that OWNS it — is invisible to Firewall Manager, and an attack seeded into Firewall Manager's private map is invisible to Shield Advanced: the two copies cannot agree, which is the exact failure mode the crate's own comment says the cross-service read exists to prevent.

This is the same defect already recorded and fixed for the discovery inventory (`ListDiscoveredResources can never report a resource: no code path ever populates the discovery inventory`), applied to the one remaining inventory this crate keeps for which the workspace does hold the owning service. The third-party firewall policy inventory is NOT this case — no vendor service is emulated — so it is out of scope here.

## Evidence

The rule this crate states for an inventory it reports, `services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:4418-4424`:
```
// Firewall Manager does not keep a registry of the organisation's resources: it
// DISCOVERS them from the accounts of the organisation, where the service that
// owns each kind of resource holds it. This emulator stands in for those
// services, so the inventory is read from THEIR stores through the one shared
// engine (the same cross-service read `ListS3Buckets` does for S3's buckets) —
// never from a second copy kept here, which nothing would write and which would
// disagree with the owning service the moment a resource was created or deleted.
```
and the same rule restated right beside the field at issue, `src/state.rs:1516-1519`:
```
    /// The organisation's DISCOVERABLE RESOURCES are deliberately not a field
    /// beside this one: Firewall Manager discovers them from the services that
    /// own them, so [`discovered_resources`] reads those services' stores
    /// through the shared engine rather than a copy kept here.
```

The field that breaks it, `src/state.rs:1527-1532` and `:1539`:
```
    /// This is an INVENTORY, not a cache: Shield Advanced detects attacks and
    /// Firewall Manager reports what it detected, and this emulator stands in
    /// for no attack detector, so the inventory is empty unless something put an
    /// attack in it —
    /// `GetProtectionStatus` reports what is here, filtered by the request's
    /// policy, member account and time period, and never an attack it made up.
    pub shield_attacks: BTreeMap<String, ShieldAttackRecord>,
```

The owning service IS emulated in this workspace — `services/service-com-amazonaws-shield-awsshield-20160616/src/state.rs:753-755`:
```
    /// Every DDoS attack Shield has detected against a resource of the account: the log
    /// `DescribeAttackStatistics` aggregates. Empty for an account no attack has hit.
    pub attacks: Vec<AttackRecord>,
```
with the fields this crate projects — `.../shield.../src/state.rs:561-584`: `pub attack_id: String`, `pub resource_arn: String`, `pub start_time: SystemTime`, `pub end_time: Option<SystemTime>`, `pub attack_vectors: Vec<String>` — and `.../shield.../src/state.rs:556-559`: "the attack log is the single place every attack reader of this service (`DescribeAttack`, `DescribeAttackStatistics` and `ListAttacks`) derives its answer from".

Nothing in this crate's `src/` ever writes the FMS copy. `grep -n 'shield_attacks' services/service-com-amazonaws-fms-awsfms-20180101/src` returns only doc references, the field, the read in `src/ops/get_protection_status.rs:328` (`.shield_attacks.range(lower..)`), and the DELETE in `src/state.rs:2690-2691` (`self.shield_attacks.retain(...)`). Every insert lives in tests (`tests/all/protection_status.rs:318` — `store.shield_attacks.insert(record.key(), record);`).

The helper the cross-service read would reuse already exists in this crate: the cross-service readers `discovered_resources` / `discoverable_accounts` (`src/state.rs:4887`, `:4919`) with the declared dependencies in `Cargo.toml:35-40`, and `arn_owner_account` (`src/state.rs:3768`) for the owner of a resource known only by URI.

Precedent in this crate's own backlog: `20261024T000557Z-fms-listdiscoveredresources-wrong-behavior.md` — "ListDiscoveredResources can never report a resource: no code path ever populates the discovery inventory" — filed and FIXED by switching that inventory to the owning services' stores.

Test coverage of the current shape: `tests/all/protection_status.rs`, `tests/all/protection_status_page_token_scoping.rs`, `tests/all/protection_status_policy_scope_page.rs` and `tests/all/policy_resource_cleanup.rs` all seed `store.shield_attacks` directly; none of them states a reason for Firewall Manager keeping its own copy rather than reading Shield Advanced's.

## Steps to Reproduce

1. Start the emulator with both services mounted on the one engine.
2. POST `/` with `X-Amz-Target: AWSFMS_20180101.AssociateAdminAccount` and `{"AdminAccount": "<the emulator account>"}`.
3. POST `/` with `X-Amz-Target: AWSFMS_20180101.PutPolicy` and a policy whose `SecurityServicePolicyData.Type` is `SHIELD_ADVANCED` and whose `ResourceType` is `AWS::CloudFront::Distribution`; keep the returned `PolicyId`.
4. Create a CloudFront distribution, then record a DDoS attack against it in the Shield Advanced emulator's own attack log (the store `ListAttacks` / `DescribeAttackStatistics` answer from) and confirm `shield.ListAttacks` reports it.
5. POST `/` with `X-Amz-Target: AWSFMS_20180101.GetProtectionStatus` and `{"PolicyId": "<PolicyId>"}`.
6. Observe 200 with `"Data": "[]"` and no `NextToken`: the attack Shield Advanced holds for a resource in this policy's scope is not reported, because `GetProtectionStatus` reads Firewall Manager's own `shield_attacks` map, which nothing in the emulator ever writes.
7. Compare with `ListDiscoveredResources`, which reports the same CloudFront distribution because it reads CloudFront's store through the shared engine — the cross-service read `src/state.rs:4418-4424` says this crate uses "never from a second copy kept here, which nothing would write".
