Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ec2instanceconnect#AWSEC2InstanceConnectService
Issue-Commit: 881bbe7136c554917b305d4ccc17722eb405c5f1

# State the not-found refusal once for both key pushes, as the sibling refusals already are

_Filed: 2026-12-22T03:14:55Z_
_Operation: SendSSHPublicKey | Class: maintainability_

> _Note: this issue was identified against the code base at commit `881bbe7136c554917b305d4ccc17722eb405c5f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate centralises every refusal rule that both key pushes answer the same way in `src/state/push_refusal.rs`, with the per-operation difference (which enum carries a modelled shape) supplied by the `PushRefusal` trait. Two of the three such refusals follow that design — the IAM-gate refusal (`refused`) and the lifecycle-state refusal (`connect_refused`). The THIRD one, "the id its owner holds no instance under is refused with `EC2InstanceNotFoundException` carrying `Instance not found.`", is instead written out twice, once in each handler, even though the serial-console handler's own comment states it is the same rule as the sibling's. The two copies can drift: a change to the shape or the sentence in one handler silently leaves the other answering differently for the identical condition, which is precisely the drift `push_refusal` exists to prevent. The fix is mechanical and behaviour-preserving: add an `ec2_instance_not_found` arm to the `PushRefusal` trait (beside `auth_exception`, `ec2_instance_unavailable` and `ec2_instance_state_invalid`, each already implemented next to both operations' error enums) and a single `not_found_refused` helper in `push_refusal`, then have both handlers map `found == None` through it. Every response, every wire code, every status and every existing test stays byte-for-byte the same.

## Evidence

Copy 1 — `services/service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice/src/ops/send_ssh_public_key.rs:332-340`:
```
        // The instance must exist: `EC2InstanceNotFoundException`, for an id its owner holds
        // no instance under.
        let instance = found.ok_or_else(|| {
            SendSSHPublicKeyErrorModeled::EC2InstanceNotFoundException(
                EC2InstanceNotFoundException {
                    message: Some("Instance not found.".to_string()),
                },
            )
        })?;
```
Copy 2 — `services/service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice/src/ops/send_serial_console_ssh_public_key.rs:351-359` (the comment itself names it as the same rule):
```
        // The instance must exist: `EC2InstanceNotFoundException`. Same rule, and the same
        // hop into the owner of the instance, as `SendSSHPublicKey`.
        let instance = found.ok_or_else(|| {
            SendSerialConsoleSSHPublicKeyErrorModeled::EC2InstanceNotFoundException(
                EC2InstanceNotFoundException {
                    message: Some("Instance not found.".to_string()),
                },
            )
        })?;
```
The crate's own stated design for such rules — `src/state/push_refusal.rs:3` and `:17-21`:
```
//! The two refusals both key pushes answer the same way, each stated once.
...
//! Each rule is one decision of this service, so it is stated once here rather than once per
//! handler: a change to either — a further outcome, or a different answer for one of them —
//! is then made in the one place both pushes read it from
```
and the seam that makes it possible, `src/state/push_refusal.rs:48-59`:
```
pub trait PushRefusal: Sized {
    fn auth_exception(error: AuthException) -> Self;
    fn ec2_instance_unavailable(error: EC2InstanceUnavailableException) -> Self;
    fn ec2_instance_state_invalid(error: EC2InstanceStateInvalidException) -> Self;
}
```
`src/state/ec2.rs:57-59` names this exact mapping as a per-handler leftover: "Both operations map the `None` to their own `EC2InstanceNotFoundException`, so the rule lives here rather than once per handler".

Test coverage that pins the current answers (and must stay green unchanged): `tests/all/ec2_owned_instances.rs:379-409` (`an_instance_ec2_does_not_hold_is_refused_as_not_found`, asserting `error_code == "EC2InstanceNotFoundException"` and `message == "Instance not found."`), `tests/all/instance_connect_key_push.rs:536` (`a_push_to_an_unregistered_instance_is_not_found`), and `tests/all/error_status_and_input_constraints.rs:733-742` (the serial-console path's not-found answer).

## Steps to Reproduce

1. Open `src/state/push_refusal.rs` and read lines 3 and 17-21: the crate states that a refusal both pushes answer the same way is stated once there, not once per handler, and the `PushRefusal` trait (lines 48-59) carries the three shapes such a refusal can take.
2. Open `src/ops/send_ssh_public_key.rs:332-340` and `src/ops/send_serial_console_ssh_public_key.rs:351-359`: the `EC2InstanceNotFoundException` refusal (shape choice plus the sentence "Instance not found.") is written out in both handlers instead, with the serial-console copy's own comment calling it the same rule.
3. Change the sentence or the shape in one of the two handlers and run `cargo test -p service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice`: only the suites touching that one operation fail, so the two operations now answer the identical condition differently — the drift the single-statement design prevents for the other two refusals.
