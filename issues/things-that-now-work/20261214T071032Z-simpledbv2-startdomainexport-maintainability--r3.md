Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 7bfc8f0f5f74ada80f60db971360983e1c743128

# fresh_id hand-rolls the RFC 4122 version/variant masks and the 8-4-4-4-12 rendering that service_common::uuid_from_random_bytes already provides

_Filed: 2026-12-14T07:10:32Z_
_Operation: StartDomainExport | Class: maintainability_

> _Note: this issue was identified against the code base at commit `7bfc8f0f5f74ada80f60db971360983e1c743128`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsSimpledbv2Simpledbv2State::fresh_id` — the mint behind every `exportArn` id and every server-generated `clientToken` of `StartDomainExport` — derives 16 bytes from this store's counter and the clock (which is this crate's own documented rule and stays), and then spells out, by hand, the two halves of the UUID LAYOUT: the version-4 and RFC 4122 variant bit masks, and the `8-4-4-4-12` group boundaries sliced out of `hex::encode`.

This crate already depends on `service-common` (Cargo.toml:16), which carries `uuid_from_random_bytes` for exactly this: it takes the caller's own 16 bytes and renders them through the maintained `uuid` crate (in Cargo.lock at version 1.29.3, and a dependency of `services/common` itself), and its documentation explicitly says that service crates still carrying their own copy of those masks and that `format!` are to be migrated onto it. So the SAME layout rule is written twice in the tree — once in the shared helper and once here — and the hand-rolled copy is the one that can drift into producing something that is no longer a UUID (a wrong mask or a wrong slice boundary would still compile).

The fix is confined to the tail of `fresh_id`: keep the counter+nanos SHA-256 derivation and the `bytes` array, and replace the two mask statements plus the `format!` with one call to `::service_common::uuid_from_random_bytes(bytes)`. `uuid::Builder::from_random_bytes` sets precisely those two bit fields and `.hyphenated().to_string()` renders lowercase hex in precisely those groups, so every minted id is byte-identical and no response and no existing test changes. (`hex` stays a dependency: the 2009-04-15 `ListDomains` token still renders through it.)

## Evidence

The hand-rolled span — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:547-572:
```
    pub fn fresh_id(&mut self) -> String {
        use ::sha2::Digest;
        self.id_counter = self.id_counter.wrapping_add(1);
        ...
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&digest[..16]);
        // Version 4 in the high nibble of octet 6, and the RFC 4122 variant in the two
        // high bits of octet 8.
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let hex = ::hex::encode(bytes);
        format!(
            "{}-{}-{}-{}-{}",
            &hex[0..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..32]
        )
    }
```
The helper that already does exactly this, in a crate this service already depends on — services/common/src/lib.rs:1387-1393:
```
pub fn uuid_from_random_bytes(bytes: [u8; 16]) -> String {
    ::uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .hyphenated()
        .to_string()
}
```
and its own statement of the rule — services/common/src/lib.rs:1380-1386:
```
/// Both halves of that layout belong to the maintained `uuid` crate — one call writes
/// the version and variant bits, the other the text form — so no service has to spell
/// out the bit masks or the group boundaries, which is exactly where a second copy
/// drifts into producing something that is no longer a UUID.
///
/// Service crates still carrying their own copy of those masks and that `format!` are
/// to be migrated onto this one, and nothing new should write another.
```
The dependency is already declared — services/service-com-amazonaws-simpledbv2-simpledbv2/Cargo.toml:16:
```
service-common = { path = "../common" }
```
and `uuid` is already in the workspace lockfile — Cargo.lock:27128-27132:
```
[[package]]
name = "uuid"
version = "1.29.3"
```
The call sites, both in this operation's handler — src/ops/start_domain_export.rs:300-303 and :335:
```
            let client_token = match input.client_token {
                Some(token) => token,
                None => store.fresh_id(),
            };
...
            let export_id = store.fresh_id();
```
Test coverage that pins the rendering and must stay green unchanged — tests/all/domain_export_lifecycle.rs:243-255 (`is_minted_id`: `groups.iter().map(|g| g.len()).ne([8, 4, 4, 4, 12])`, lowercase hex only, `groups[2].starts_with('4')` and the variant nibble in `'8'..='b'`), reached through `export_arn_of` at :236 and asserted for a generated `clientToken` at :415-420, plus the no-two-ids-collide assertion at :421-427.

## Steps to Reproduce

1. Read services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:547-572 and note the two bit-mask statements and the hand-sliced `8-4-4-4-12` `format!`.
2. Read services/common/src/lib.rs:1371-1393 and note that `uuid_from_random_bytes` renders a caller's own 16 bytes through the `uuid` crate, with the same version/variant bits and the same group layout, and that its doc says service crates carrying their own copy of those masks and that `format!` are to be migrated onto it.
3. Confirm the replacement is already available to this crate: `service-common` is a dependency (Cargo.toml:16) and `uuid` 1.29.3 is in Cargo.lock:27128.
4. Confirm the behaviour is pinned so the migration must be response-identical: tests/all/domain_export_lifecycle.rs:243-255 asserts the hyphenated version-4 rendering of every minted export id and generated client token, and :421-427 asserts two starts never mint the same identifier.
