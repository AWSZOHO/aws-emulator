Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ec2instanceconnect#AWSEC2InstanceConnectService
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# The account's serial-console grant is the one EC2 fact whose "answered, but no value" is still read as "EC2 could not be asked"

_Filed: 2026-12-16T23:50:52Z_
_Operation: SendSerialConsoleSSHPublicKey | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/ec2.rs` states, as the rule the whole module is held to, that a fact MISSING from an answer EC2 did give is not the absence of an answer: the answer EC2 gave stands, with that one fact unestablished, rather than being discarded in favour of this service's own stored state. Every other accessor in the file implements that rule explicitly — `reported_state`, `reported_zone`, `reported_instance_type` and `known_tags` each distinguish "EC2 answered without this member" from "the hop never reached a service that could answer", and each of them has its own table-driven unit test for the "answered without the member" row.

`serial_console_access_enabled` is the one accessor that does not. It is written as `…send().await.ok()?.serial_console_access_enabled()`, and `GetSerialConsoleAccessStatusOutput$SerialConsoleAccessEnabled` is an OPTIONAL member, so the `?` collapses two different outcomes into the same `None`:

* the hop failed — EC2 could not be asked (what its doc claims `None` means), and
* EC2 ANSWERED the hop, and its answer carried no value for the member.

For the second outcome the handler then decides the push from this service's OWN toggle (`state.serial_console_access_enabled`), which the crate deliberately starts at `false` and which no operation of this service ever sets — so an account EC2 answered for, without stating the grant, is refused with `SerialConsoleAccessDisabledException` and no key is stored, having been decided by this service's stored default instead of by the owner of the grant. That is exactly the reading the module rule above forbids, and exactly the reading a previous fix removed from the sibling lifecycle-state accessor in the same file.

Impact is bounded today: the emulator's own `GetSerialConsoleAccessStatus` handler always fills the member in (`serial_console_access_enabled: Some(enabled)`), so no in-process EC2 currently produces the second outcome — hence LOW. The defect is the surviving conflation itself, in the one accessor the file's own rule was not applied to.

## Evidence

The rule the module states for a fact missing from an answer EC2 DID give — services/service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice/src/state/ec2.rs:24-26:
```
//! A fact MISSING from an answer EC2 did give is not an answer that was never given: the
//! record EC2 reported is carried back with that one fact unestablished — which refuses
//! nothing — rather than discarded in favour of this service's own registry.
```

The accessor that breaks it, with its own doc naming only ONE of the two cases it answers `None` for — src/state/ec2.rs:313-327:
```
/// Whether the account may use the EC2 serial console, as EC2 reports it
/// (`GetSerialConsoleAccessStatus`, the status EC2's own `EnableSerialConsoleAccess` and
/// `DisableSerialConsoleAccess` move); `None` when EC2 did not answer, so the caller falls
/// back to the toggle this service keeps.
pub async fn serial_console_access_enabled(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Option<bool> {
    client(ctx, region)
        .get_serial_console_access_status()
        .send()
        .await
        .ok()?
        .serial_console_access_enabled()
}
```
(the trailing `.serial_console_access_enabled()` is itself an `Option<bool>`, so an answer EC2 DID give that carries no value for the member leaves the same `None` the failed hop leaves).

The sibling accessor in the same file that DOES keep the two apart — src/state/ec2.rs:214-231:
```
/// Both `Instance$State` and `InstanceState$Name` are optional members of EC2's own answer, and
/// a refusal taken on the state states, as a fact, which state the instance was found in — so
/// an answer carrying neither, or naming a value this service cannot read, establishes no
/// state rather than standing in for one. That leaves the rest of EC2's answer standing...
/// It is NOT [`InstanceLookup::Unanswered`], which is the absence of an answer
/// altogether and is the one case this service's own registry decides.
fn reported_state(reported: &::aws_sdk_ec2::types::Instance) -> Option<InstanceState> {
```

What the handler does with the collapsed `None` — src/ops/send_serial_console_ssh_public_key.rs:329-351:
```
        // The account-level toggle EC2's `EnableSerialConsoleAccess` sets, decided before
        // anything about the INSTANCE is reported...
        // Granting it is EC2's own `EnableSerialConsoleAccess`, so EC2's status is what
        // decides wherever EC2 can be asked; the toggle this service keeps answers only for
        // an emulator that mounts no EC2.
        if !owner_access.unwrap_or(state.serial_console_access_enabled) {
            return Err(
                SendSerialConsoleSSHPublicKeyErrorModeled::SerialConsoleAccessDisabledException(
```
(the comment's own claim — "the toggle this service keeps answers only for an emulator that mounts no EC2" — is false for an EC2 that answers without the member).

The toggle it falls back to, and its stated starting value — src/state.rs:609-618:
```
    /// The account-level EC2 serial console toggle (EC2's `EnableSerialConsoleAccess` /
    /// `DisableSerialConsoleAccess`), which the serial-console refusal reads when EC2
    /// cannot be asked for it ([`ec2::serial_console_access_enabled`]).
    ///
    /// Starts DISABLED, which is the account's own starting value...
    pub serial_console_access_enabled: bool,
```

Why impact is bounded today — services/service-com-amazonaws-ec2-amazonec2/src/ops/get_serial_console_access_status.rs:161-164:
```
        let enabled = store.lock().serial_console_access_enabled();
...
            serial_console_access_enabled: Some(enabled),
```

Test coverage: the unit tests in src/state/ec2.rs cover the "answered without the member" row for every OTHER fact — `a_lifecycle_state_is_established_only_where_ec2_named_one_this_service_knows` (ec2.rs:390-420, rows "a state carrying no name", "a state carrying an empty name"), `a_zone_is_established_only_where_ec2_reported_one` (ec2.rs:544-575, rows "a placement carrying no zone", "a placement carrying an empty zone") and `a_tag_set_is_known_only_where_every_tag_ec2_reported_is_a_pair` (ec2.rs:602-646, rows "a tag with no value", "a tag with no key") — and no test at all covers `serial_console_access_enabled`; the integration rows that drive the grant (tests/all/ec2_owned_instances.rs:579-636) only ever have EC2 answer with the member set.

## Steps to Reproduce

1. Read src/state/ec2.rs:24-26: the module states that a fact missing from an answer EC2 DID give leaves that fact unestablished rather than being replaced by this service's own stored state.
2. Read src/state/ec2.rs:214-231, :238-243, :256-262 and :275-280: `reported_state`, `reported_instance_type`, `reported_zone` and `known_tags` each apply that rule, and each has a unit-test row for an answer EC2 gave without the member.
3. Read src/state/ec2.rs:317-327: `serial_console_access_enabled` returns `Option<bool>` built as `…send().await.ok()?.serial_console_access_enabled()`, so a failed hop and an EC2 answer carrying no `SerialConsoleAccessEnabled` value both yield `None`, while its own doc describes `None` as only "when EC2 did not answer".
4. Read src/ops/send_serial_console_ssh_public_key.rs:338: `owner_access.unwrap_or(state.serial_console_access_enabled)` — the collapsed `None` is decided from this service's own toggle, which src/state.rs:613 starts at `false` and which no operation of this service sets.
5. Have an in-process EC2 answer `GetSerialConsoleAccessStatus` successfully but with `SerialConsoleAccessEnabled` unset (the member is optional in EC2's own model), then call `SendSerialConsoleSSHPublicKey` with a valid `InstanceId`, `SerialPort: 0` and an 80-character `SSHPublicKey`.
6. Observe `SerialConsoleAccessDisabledException` with nothing stored in `serial_console_keys`: the push was decided by this service's default toggle after EC2 had in fact answered the hop — the reading src/state/ec2.rs:24-26 forbids and that a prior fix already removed from the lifecycle-state accessor in the same file.
