Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: e711a50409742ab25028ba6c81db915aae5cce34

# The vendor-policy page accepts a NextToken whose decoded boundary is no key of its page class, so a token the service never minted resumes (or restarts) the page

_Filed: 2026-12-15T13:30:22Z_
_Operation: ListThirdPartyFirewallFirewallPolicies | Class: pagination_

> _Note: this issue was identified against the code base at commit `e711a50409742ab25028ba6c81db915aae5cce34`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paginated listing of this crate decodes its `NextToken` through `crate::state::decode_key_token` and then adds its OWN shape check on the decoded key — `is_account_id` for the three account-keyed pages, `is_minted_identifier` for `ListPolicies`/`ListAppsLists`/`ListProtocolsLists`, `is_base62_id` for `ListResourceSets`, `parse_arn` for `ListResourceSetResources`/`ListDiscoveredResources`, and `is_shield_attack_key` for `GetProtectionStatus`, whose page key is the same kind of composite `<selector>#<...>` store key this one uses.

`ListThirdPartyFirewallFirewallPolicies` adds NO shape check at all. It accepts any decoded key that merely `starts_with` the vendor prefix and uses it verbatim as the range's lower bound. Two kinds of value the service can never have minted are therefore honoured as cursors:

* the BARE prefix — `NextToken` = hex of `"FORTIGATE_CLOUD_NATIVE_FIREWALL#"` — which is not a boundary at all; `start` becomes the prefix, `lower` becomes the prefix, and the handler serves page ONE while telling the caller nothing is wrong. This is the very "bare page boundary" form the crate refused for `ListResourceSets` (see the fixed `fms-listresourcesets-pagination`);
* a tail no `FirewallPolicyId` can carry — `NextToken` = hex of `"FORTIGATE_CLOUD_NATIVE_FIREWALL#%%%"` or of `"FORTIGATE_CLOUD_NATIVE_FIREWALL#a#b"`. `FirewallPolicyId` is `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`, which admits neither `%` nor `#`, so no key of this vendor's range can have that shape; the handler nonetheless resumes at the first key sorting at or after it, silently dropping every policy of the vendor below that point and reporting the remainder as a complete page.

This is NOT the already-fixed uppercase-hex SPELLING gap on the same operation (`decode_key_token` now round-trips the re-encoding, and the handler inherits that fix). The spelling half is closed; the SHAPE half — the step the crate's own decoder doc says "the page class that asked" must add — was never written for this one page class.

## Evidence

The handler: no shape predicate on the decoded key — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/list_third_party_firewall_firewall_policies.rs:239-246

```
        // A token this service did not mint, or one minted for ANOTHER vendor's
        // page, names no boundary in this vendor's policies: every key of this
        // vendor's range carries the vendor's prefix.
        let prefix =
            crate::state::third_party_firewall_policy_key_prefix(&input.third_party_firewall);
        let start = match input.next_token.as_deref() {
            Some(token) => {
                match crate::state::decode_key_token(token).filter(|key| key.starts_with(&prefix)) {
```

...and the accepted value becomes the lower bound verbatim — list_third_party_firewall_firewall_policies.rs:271-275

```
        let lower = start.unwrap_or_else(|| prefix.clone());
        let mut remaining = store
            .third_party_firewall_policies
            .range(lower..)
            .take_while(|(key, _)| key.starts_with(&prefix));
```

The crate's own shared decoder states the rule this handler skips — services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:4223-4227:

```
/// The token-to-key step is [`decode_key_token`]'s, like every other specialised
/// decoder here, so this module expresses that rule once; this one adds only the
/// collection check and leaves the boundary's own shape to the page class
/// that asked ([`is_account_id`] for an account-keyed page, [`parse_arn`] for a
/// URI-keyed one, [`is_minted_identifier`] for one keyed by a minted id).
```

The SIBLING page class with the same composite-key shape does add it — state.rs:1293-1308:

```
/// The decoded boundary must still be a key of this policy's attacks
/// ([`is_shield_attack_key`]), the shape check this page class adds on top of
/// the shared token-to-key step.
pub fn decode_shield_attack_page_token(
...
    is_shield_attack_key(policy_id, &decoded).then_some(decoded)
}
```

and state.rs:1187-1195 says what that check is FOR:

```
/// Whether `key` is a key [`shield_attack_key`] writes for an attack recorded
/// under `policy_id`.
///
/// The key's own FORM is what decides, so the value is taken apart into the
/// instant and the attack id it names and then written back through that same
/// function — nothing else is a key of this policy's range, and the check cannot
/// drift from the writer.
```

The key whose shape is unchecked, and the pattern that bounds its tail — state.rs:987-993:

```
/// `#` separates them because it is in neither segment: the model's
/// `ThirdPartyFirewall` values are `[A-Z_]` only, and `FirewallPolicyId` matches
/// `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`, which excludes `#`. So no id can forge
/// another vendor's prefix.
pub fn third_party_firewall_policy_key(third_party_firewall: &str, policy_id: &str) -> String {
    format!("{third_party_firewall}#{policy_id}")
}
```

The crate's shared pagination suite states the rule as a requirement on every class — services/service-com-amazonaws-fms-awsfms-20180101/tests/all/pagination_token_decoding.rs:6-11:

```
//! The rule: a `NextToken` names a page boundary exactly when it is the hex
//! encoding of a UTF-8 store key of that page class's own shape, stamped with
//! the collection it belongs to where more than one listing pages that key
//! class; any other value
//! names no boundary, so the request is refused rather than answered with an
//! invented page, and a refusal reports nothing and changes nothing.
```

and tests/all/page_token_canonical_spelling.rs:14-20 names THIS operation as the "bare store key" class that "adds only its own check on the decoded key".

Test coverage: the operation's own refusal table pins only tokens that fail the PREFIX check or the hex spelling, never a prefix-matching boundary of the wrong shape — tests/all/third_party_firewall_firewall_policies.rs:554-583:

```
    let cases: Vec<(&str, String)> = vec![
        ("the other vendor's own token", foreign_token),
        (
            "a key of the other vendor",
            state::encode_key_token(&state::third_party_firewall_policy_key(
                other_vendor(),
                "fortigate.policy-1",
            )),
        ),
        (
            "a key of no vendor at all",
            state::encode_key_token("not-a-vendor-key"),
        ),
        ("not hexadecimal", "zzzz".to_string()),
        ("hexadecimal that is not UTF-8", "abcd".to_string()),
        (
            "a case-variant spelling of a key of this vendor",
            ...
        ),
        (
            "a bare policy id rather than a store key",
            state::encode_key_token("global-1"),
        ),
    ];
```

No row is the bare vendor prefix and no row is a prefix-matching tail outside `FirewallPolicyId`'s pattern, so the acceptance is untested rather than deliberate.

## Steps to Reproduce

1. Boot the emulator with Firewall Manager mounted and call `AssociateAdminAccount` with `{"AdminAccount": "<the emulator account id>"}` so the administrator gate passes.
2. Seed the vendor tenant the way tests/all/third_party_firewall_firewall_policies.rs `seeded()` does: an `ONBOARD_COMPLETE` `ThirdPartyFirewallRecord` for `FORTIGATE_CLOUD_NATIVE_FIREWALL` plus two `ThirdPartyFirewallPolicyRecord`s under `third_party_firewall_policies` (no API creates one).
3. Call `ListThirdPartyFirewallFirewallPolicies` with `{"ThirdPartyFirewall": "FORTIGATE_CLOUD_NATIVE_FIREWALL", "MaxResults": 100}` and note both policies are reported.
4. Build a token the service never minted: lowercase hex of the BARE prefix `FORTIGATE_CLOUD_NATIVE_FIREWALL#` (`464f5254494741544525f...` — it satisfies the modelled `PaginationToken` pattern, so it reaches the handler) and resend the same request with it as `NextToken`.
5. Expected, per tests/all/pagination_token_decoding.rs:6-11 and the refusal the handler words for a token naming no boundary: 400 `InvalidInputException` "NextToken is not a pagination token issued by ListThirdPartyFirewallFirewallPolicies for FORTIGATE_CLOUD_NATIVE_FIREWALL".
6. Actual: 200 serving page ONE — `start` is the bare prefix, so `lower` equals `prefix` and the walk restarts from the top, with the service claiming the caller resumed a page.
7. Now build the hex of `FORTIGATE_CLOUD_NATIVE_FIREWALL#%%%` (`%` cannot appear in a `FirewallPolicyId`, so no key of this vendor's range has that shape) and resend.
8. Actual: 200 with the policies whose ids sort below `%%%` silently dropped and the remainder served as a complete page, instead of the 400 `InvalidInputException` the sibling `GetProtectionStatus` answers for the analogous mis-shaped boundary via `is_shield_attack_key`.
