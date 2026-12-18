Issue-Severity: LOW
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.ec2instanceconnect#AWSEC2InstanceConnectService
Issue-Commit: 29362664935adf2aa519680a64fad689be3968a2

# The pushed key is delivered to the instance's guest record after this service's store guard is released, so two pushes for the same (instance, OS user) can leave the machine holding the superseded key

_Filed: 2026-12-18T14:29:21Z_
_Operation: SendSSHPublicKey | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `29362664935adf2aa519680a64fad689be3968a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendSSHPublicKey` keeps the pushed key in TWO places: this service's own store (`pushed_keys`, keyed by instance id and OS user) and the instance's own record in Amazon EC2's store, which this crate states is "the one thing a program of the guest reads". Both copies are supposed to be the key that was pushed LAST — `push_ssh_key` is documented as "replacing any key already there", and the accessor it delivers through is documented as making "the machine publish the key that was pushed last".

The two writes, however, are taken under two different locks and the ordering lock is released between them: the handler writes `pushed_keys` under this service's store guard, then explicitly `drop(state)`s that guard, and only then calls `instance_guest::put_on_instance`, which takes Amazon EC2's guard. Nothing orders the second write with respect to the first, so for two pushes of different key material at the SAME (instance id, OS user) — ordinary input, nothing the model forbids, and the emulator serves requests concurrently — the guest write of the earlier push can land after the guest write of the later one. The result is a persistent disagreement between the two copies of one fact: this service's store (and therefore `active_ssh_key`) reports the key pushed last, while the record the guest actually reads holds the superseded key, with the superseded expiry, for the rest of its 60-second lifetime. The later push's documented effect — "the key is pushed TO the instance, so it also lands on the MACHINE" — is silently lost even though the caller was answered `Success: true`.

The handler's own comment names the reason the guard is given up (so no guard of this store is held while another service writes its own), but nothing re-establishes the ordering the dropped guard was providing, and no test observes the guest copy at all.

## Evidence

The two writes and the window between them — services/service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice/src/ops/send_ssh_public_key.rs:412-433:
```
        // A fresh id per call, stored with the key it pushed and in the request log.
        let request_id = state.next_request_id();
        state.push_ssh_key(
            &input.instance_id,
            &input.instance_os_user,
            &input.ssh_public_key,
            &request_id,
            now,
        );
        state.record_request(&request_id, Self::NAME, &input.instance_id, now);
        // The key is pushed TO the instance, so it also lands on the MACHINE: a program inside
        // the guest reads its user's current keys from the instance's own metadata service,
        // which is Amazon EC2's ([`crate::state::instance_guest`]). Written with this service's
        // guard GIVEN UP, so no guard of this store is held while the owner of the instance
        // writes its own.
        drop(state);
        crate::state::instance_guest::put_on_instance(
            &*self.engine,
            &input.instance_id,
            &input.instance_os_user,
            &input.ssh_public_key,
        );
```

What the first copy promises — src/state.rs:761-776:
```
    /// Store a key against (instance, OS user), replacing any key already there and
    /// restarting its lifetime at `now`. Returns the stored record.
    pub fn push_ssh_key(
...
        self.pushed_keys.insert(
            (instance_id.to_string(), os_user.to_string()),
            pushed.clone(),
        );
```

What the second copy is for, in this crate's own words — src/state/instance_guest.rs:11-14:
```
//! the key is written into the instance's OWN record, through the accessor Amazon EC2
//! publishes for its store, and the one thing a program of the guest reads is that record —
//! exactly as the agent that reaches into a guest to run a command writes the files it leaves
//! there.
```
and the unordered second write itself — src/state/instance_guest.rs:49-57:
```
    let now = ::std::time::SystemTime::now();
    let mut store = state.lock();
    store.push_managed_ssh_key(
        instance_id,
        os_user,
        public_key,
        now,
        now + super::PUSHED_KEY_TTL,
    )
```

The guarantee the delivered-to store states, which only holds if the guest writes arrive in push order — services/service-com-amazonaws-ec2-amazonec2/src/state/guest_managed_ssh_keys.rs:73-75:
```
    /// Replaces whatever key that user had on the machine — a push "for the specified user"
    /// is the key that user authenticates with, not one more of them — so the machine
    /// publishes the key that was pushed last.
```

Test coverage: every suite reads back only THIS service's copy — e.g. the replacement case `a_push_stores_the_key_against_the_instance_and_user_and_a_second_push_replaces_it` (tests/all/instance_connect_key_push.rs:167, asserting through `active_ssh_key` at :197 and :252) and the EC2-mounted suite (tests/all/ec2_owned_instances.rs:328, also `active_ssh_key`). No test in this crate reads `managed_ssh_keys` / the guest copy at all, and none issues two overlapping pushes, so the divergence is unpinned in either direction.

## Steps to Reproduce

1. Read src/ops/send_ssh_public_key.rs:412-433: the key is inserted into `pushed_keys` while this service's store guard is held, the guard is then released by `drop(state)`, and only afterwards is `instance_guest::put_on_instance` called, which takes Amazon EC2's own guard.
2. Read src/state/instance_guest.rs:11-14 and :49-57, plus services/service-com-amazonaws-ec2-amazonec2/src/state/guest_managed_ssh_keys.rs:73-75: the guest record is "the one thing a program of the guest reads" and is documented to publish "the key that was pushed last".
3. Mount this service (with or without Amazon EC2 — the guest write targets EC2's store either way) and issue two concurrent `SendSSHPublicKey` calls naming the same `InstanceId` and the same `InstanceOSUser` with different `SSHPublicKey` material (call them key A and key B).
4. Interleave them so that A reaches `push_ssh_key` first and B reaches it second (B therefore wins in `pushed_keys`), but B's `put_on_instance` runs before A's — possible because each handler releases the store guard at line 427 before making the guest write at line 428.
5. Read both copies back: `active_ssh_key(instance_id, os_user, now)` reports key B, while the instance's `managed_ssh_keys` record for that OS user (what the guest metadata service serves) holds key A with key A's expiry.
6. Observe that both callers were answered HTTP 200 `Success: true`, yet the machine serves the superseded key for the remainder of its 60-second lifetime — the delivery the handler comment at :422-426 describes did not take effect for the push that this service's own store reports as current.
