Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: f3e44793c7d0d1e29ca17a074d712bd3afad3e00

# update_gateway_software_now's own doc contradicts itself about a repeated trigger: one paragraph says LastSeenTime moves on the second trigger, a later one says the record is left "exactly as the call before it left it"

_Filed: 2026-12-12T09:50:14Z_
_Operation: UpdateGatewaySoftwareNow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f3e44793c7d0d1e29ca17a074d712bd3afad3e00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsBackupgatewayBackuponpremisesV20210101State::update_gateway_software_now` is the one writer `UpdateGatewaySoftwareNow` reaches, and its doc comment states two incompatible rules about a repeated trigger.

The second paragraph of that doc says the trigger moves the gateway's `last_seen_time` to `now` and says so explicitly "for the second trigger of one install as much as for the first". Four paragraphs later the same comment says that for an appliance already running the newest version, and for one already installing it, "in both cases the trigger leaves the record exactly as the call before it left it", and then "Nothing else on the record is touched".

The code under the comment implements the first rule: `mark_seen(now)` is the FIRST thing it does, before the install is settled and before the no-op branches are even reached, so a second trigger always changes the record — `last_seen_time` moves to the later instant. The later sentence is therefore false as written about the record; it is true only of `software_version` / `software_update`.

This reads as a remnant of the fix for the already-fixed issue `20261209T181704Z-backup-gateway-updategatewaysoftwarenow-wrong-behavior` ("LastSeenTime is written once at create and never moved again…"), which ADDED the `mark_seen` call: before that call existed, the "leaves the record exactly as the call before it left it" sentence was true. The remedy is to correct that sentence (scope it to the version and the pending install, as the crate's own test suite words it), NOT to remove `mark_seen` — every other statement of the rule in this crate, and the tests, say the trigger stamps `LastSeenTime`.

## Evidence

The two sentences of ONE doc comment that cannot both hold — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:2328-2332`:
```
    /// `None` — nothing written — when this store holds no gateway under `arn`. A trigger
    /// that reaches a stored record reaches the APPLIANCE it stands for, so the gateway's
    /// [`StoredGateway::last_seen_time`] is moved to `now`
    /// ([`StoredGateway::mark_seen`]) — for the second trigger of one install as much as
    /// for the first, because each is a call the appliance answered.
```
against `src/state.rs:2340-2345`:
```
    /// An appliance already running the newest version has nothing to install, and one
    /// already installing it is installing it: in both cases the trigger leaves the record
    /// exactly as the call before it left it, so the same request twice is one update and
    /// a second call neither restarts nor delays the install the first one started.
    /// Nothing else on the record is touched — an update is not an association, a window,
    /// a schedule or a tagging call.
```

The code under them, which moves the field on EVERY trigger — `src/state.rs:2350-2362`:
```
    ) -> Option<StoredGateway> {
        let gateway = self.gateways.get_mut(arn)?;
        gateway.mark_seen(now);
        gateway.settle_software_update(now);
        if gateway.software_update.is_none()
            && gateway.software_version != GATEWAY_UPDATED_SOFTWARE_VERSION
        {
```
and what `mark_seen` writes — `src/state.rs:1276-1278`:
```
    fn mark_seen(&mut self, now: SystemTime) {
        self.last_seen_time = self.last_seen_time.max(now);
    }
```

The handler's own module doc states only the first rule — `src/ops/update_gateway_software_now.rs:11-12`:
```
//! The trigger reaches the appliance, so it also moves the record's `LastSeenTime` to the
//! instant of the call (`crate::state::StoredGateway::mark_seen`).
```

Test coverage of the behaviour, which words the carve-out the stale sentence omits — `tests/all/gateway_software_update.rs:14-15`:
```
//! it and no read moves it along. Triggering it again is the same update, nothing else on
//! the record moves but the `LastSeenTime` every trigger stamps — the trigger is a call the
```
and `tests/all/gateway_software_update.rs:474-477` (`triggering_the_update_again_is_one_update`), whose assertions compare the reply with `split_last_seen` (`:544-556`, "a trigger on an up-to-date appliance is still a call it answered, so LastSeenTime …"); the `UpdateGatewaySoftwareNow` row of `tests/all/gateway_last_seen_time.rs:127` pins the same move.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:2324-2363` and read the whole doc comment of `update_gateway_software_now`.
2. Note the second paragraph (`:2328-2332`): the trigger moves `last_seen_time` to `now`, "for the second trigger of one install as much as for the first".
3. Note the fourth paragraph (`:2340-2345`): for an up-to-date appliance and for one already installing, "the trigger leaves the record exactly as the call before it left it" and "Nothing else on the record is touched".
4. Read the body at `:2351-2353`: `mark_seen(now)` runs before anything else, so both of those cases DO change the record — `last_seen_time` becomes the later instant.
5. Compare with `tests/all/gateway_software_update.rs:14-15` and `:544-556`, which state the rule correctly ("nothing else on the record moves but the `LastSeenTime` every trigger stamps") and assert exactly that over the wire.
6. Conclude the fourth paragraph is the stale half, left behind when `mark_seen` was added for the fixed issue `20261209T181704Z-backup-gateway-updategatewaysoftwarenow-wrong-behavior`: it should scope its claim to the appliance's version and its pending install, leaving the `mark_seen` behaviour untouched.
