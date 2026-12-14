Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 6f55ce40acba2bb5afc0ac26156ed8d4570d228f

# Replace the hand-rolled UUID bit-masks in state::guid_from with service_common::uuid_from_random_bytes

_Filed: 2026-12-14T13:39:17Z_
_Operation: CreateMeeting | Class: maintainability_

> _Note: this issue was identified against the code base at commit `6f55ce40acba2bb5afc0ac26156ed8d4570d228f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::guid_from` — the single minting primitive behind every `MeetingId` (`mint_meeting_id`, reached from `CreateMeeting`) and every `AttendeeId` (`mint_attendee_id`) — spells out the RFC 4122 version-4 and variant bit masks and the `8-4-4-4-12` hyphen grouping by hand. The workspace already owns exactly that layout in `service_common::uuid_from_random_bytes`, whose own documentation says service crates carrying their own copy of those masks and that `format!` are to be migrated onto it — and THIS SAME CRATE already calls that helper for the event-record id in `src/state/meeting_notifications.rs:384`. So one crate has two statements of the same rule: one delegating to the maintained `uuid` crate, one re-deriving the masks and group boundaries locally, which is precisely where a second copy can drift into emitting something that is no longer a version-4 UUID.

The fix is confined to the body of `guid_from`: feed the same 16 digest bytes to `::service_common::uuid_from_random_bytes(bytes)` and drop the two mask lines and the `format!`. `uuid::Builder::from_random_bytes` applies the identical masks to bytes 6 and 8 and renders the same lowercase hyphenated hex, so every minted id — and therefore every response and every existing assertion — is byte-for-byte unchanged.

## Evidence

Hand-rolled copy — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs:1136-1151:
```
fn guid_from(label: &str) -> String {
    let digest = Sha256::digest(label.as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = hex::encode(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32]
    )
}
```

The crate ALREADY uses the shared helper for the same layout — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_notifications.rs:380-384:
```
    let mut bytes = [0_u8; 16];
    for (slot, byte) in bytes.iter_mut().zip(digest) {
        *slot = byte;
    }
    ::service_common::uuid_from_random_bytes(bytes)
```

The shared helper and its migration instruction — services/common/src/lib.rs:1380-1393:
```
/// Both halves of that layout belong to the maintained `uuid` crate — one call writes
/// the version and variant bits, the other the text form — so no service has to spell
/// out the bit masks or the group boundaries, which is exactly where a second copy
/// drifts into producing something that is no longer a UUID.
///
/// Service crates still carrying their own copy of those masks and that `format!` are
/// to be migrated onto this one, and nothing new should write another.
pub fn uuid_from_random_bytes(bytes: [u8; 16]) -> String {
    ::uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .hyphenated()
        .to_string()
}
```

Test coverage that pins the minted form (must stay green and unchanged): `tests/all/meeting_attendee_lifecycle.rs:227` `fn is_modelled_guid` asserted at :348 (MeetingId) and :616 (AttendeeId); `tests/all/create_meeting_with_attendees.rs:205` asserted at :387, :416, :909, :970; `tests/all/batch_create_attendee.rs:259` asserted at :500; `tests/all/attendee_admission_one_rule.rs:155` asserted at :466.

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs and read `guid_from` at lines 1136-1151: the version/variant masks and the 8-4-4-4-12 `format!` are written out by hand.
2. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_notifications.rs:384 and see the same crate rendering a UUID through `::service_common::uuid_from_random_bytes` instead.
3. Open services/common/src/lib.rs:1380-1393 and read the helper's instruction that crates carrying their own copy of those masks are to be migrated onto it.
4. Confirm equivalence: `uuid::Builder::from_random_bytes` sets byte 6 to `(b & 0x0f) | 0x40` and byte 8 to `(b & 0x3f) | 0x80` and renders lowercase hyphenated hex — identical output for the same 16 digest bytes.
5. Replace the body of `guid_from` with `::service_common::uuid_from_random_bytes(bytes)` and run the crate's suite; `is_modelled_guid` assertions in meeting_attendee_lifecycle.rs, create_meeting_with_attendees.rs, batch_create_attendee.rs and attendee_admission_one_rule.rs must still pass with no response change.
