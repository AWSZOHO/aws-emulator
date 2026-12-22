Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: cb8b595b03f95d7fec3c2e826e353a61494866d7

# publish_license_grants deletes every named licence and its registration token BEFORE reading the ceiling, so a restated grant that does not fit is withdrawn rather than "left for a later publication whole"

_Filed: 2026-12-20T07:04:50Z_
_Operation: BatchMeterUsage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `cb8b595b03f95d7fec3c2e826e353a61494866d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::publish_license_grants` is the one seam that writes the three stores the metering loop resolves against (`licenses`, `registration_tokens`, `products`). It runs in two phases:

1. a removal phase that, for EVERY licence ARN named in the `licenses` set, removes the stored `License` and drops every `TokenEntry` that resolved through it;
2. a publication phase that walks `grants` and re-inserts each one — but reads the `MAX_PUBLISHED_GRANTS` ceiling first and `break`s out of the loop when the store is full.

Because phase 1 has already deleted the restated licences, a grant that `break`s in phase 2 is not "left for a later publication whole" as the comment directly above the ceiling check claims, and it is not "left unpublished" as `MAX_PUBLISHED_GRANTS`'s own doc claims: its previously stored licence, its registration token (including the redemption fact captured into `already_redeemed`, which is only consulted for grants that are actually published) and — through `settle_entitled_customers`, which still runs for every `touched` product — the buyer's entry in `Product::entitled_customers` are all gone. Nothing in the crate restores them, and the `Some(published)` count the publisher is handed does not say WHICH grants were dropped.

The removal is also what makes the ceiling's own exemption unreachable: `store.licenses.len() >= MAX_PUBLISHED_GRANTS` is read against a map that has already shed the restated entries, so a restatement never benefits from the slot it already occupied. Concretely, with the store at its ceiling, a publication offering one already-held grant AFTER a fresh one loses the already-held one permanently: the fresh grant consumes the freed slot, the restated grant hits `break`, and its licence never comes back.

The observable consequences in this crate's own handlers: `BatchMeterUsage` can no longer resolve that `LicenseArn` (`licensed_product` returns `None` -> `InvalidLicenseException` for the whole batch), `ResolveCustomer` answers `InvalidTokenException` for a token it previously held, and `MeterUsage`/`RegisterUsage` answer `CustomerNotEntitledException` for a buyer whose agreement is still live. The defect is the ORDER of the destructive step relative to the ceiling check, not the value of the ceiling: the constant is untouched by a fix.

## Evidence

The claim, in the comment directly above the ceiling check — `services/service-com-amazonaws-marketplacemetering-awsmpmeteringservice/src/state/published_grants.rs:159-168`:

    for grant in grants {
        // Each grant is one licence, and at most one product the catalog did not hold
        // yet, so the ceiling is read against both stores before anything of it is
        // written: a grant that does not fit is left for a later publication whole.
        let fresh_product = !store.products.contains_key(&grant.product_code);
        if store.licenses.len() >= MAX_PUBLISHED_GRANTS
            || (fresh_product && store.products.len() >= MAX_PUBLISHED_GRANTS)
        {
            break;
        }

The same claim, on the constant itself — `.../src/state/published_grants.rs:65-68`:

    /// without end whatever that publisher does. Past it a grant naming a product or a licence
    /// this store does not hold yet is left unpublished and the publisher is told how many
    /// grants were taken, so it can publish the rest once the store has room.
    pub const MAX_PUBLISHED_GRANTS: usize = 1_024;

The code that breaks both claims, by deleting every named licence and its token BEFORE that loop is entered — `.../src/state/published_grants.rs:143-156`:

    for license_arn in licenses {
        if let Some(withdrawn) = store.licenses.remove(license_arn) {
            touched.insert(withdrawn.product_code);
        }
        store.registration_tokens.retain(|value, token| {
            if token.license_arn.as_deref() != Some(license_arn.as_str()) {
                return true;
            }
            if let Some(redeemed_at) = token.redeemed_at {
                already_redeemed.insert((value.clone(), license_arn.clone()), redeemed_at);
            }
            false
        });
    }

and the entitlement settle that still runs for the product of a dropped grant — `.../src/state/published_grants.rs:227-229` and `:242-257`:

    for product_code in touched {
        settle_entitled_customers(&mut store, &product_code);
    }

    fn settle_entitled_customers(store: &mut MeteringState, product_code: &str) {
        let buyers: BTreeSet<String> = store
            .licenses
            .values()
            .filter(|license| license.product_code == product_code)

What the function's own header promises, which the drop contradicts — `.../src/state/published_grants.rs:107-118`:

    /// Make what this service holds for the licences `licenses` names exactly the grants
    /// `grants` now make.
    /// ... every licence named is dropped with the
    /// registration token that resolved through it, each grant is then stored whole ...

The handler side that then refuses — `.../src/ops/batch_meter_usage.rs:416-425`:

    let product_code = match named_product {
        Some(product_code) => product_code,
        None => state
            .licensed_product(&licensed_usages(&input.usage_records))
            .ok_or_else(|| {
                BatchMeterUsageErrorModeled::InvalidLicenseException(InvalidLicenseException {
                    message: Some(crate::state::INVALID_LICENSE_MESSAGE.to_string()),
                })
            })?,
    };

and the lookup behind it, which only ever reads what the seam wrote — `.../src/state/licenses.rs:91-95`:

    pub fn granted_license(&self, usage: LicensedUsage<'_>) -> Option<&License> {
        let license = self.licenses.get(usage.license_arn?)?;

Test coverage: the only ceiling test starts from an EMPTY store, so no existing assertion covers a restatement being dropped and a fix leaves it unchanged — `.../src/state/published_grants.rs:686-713` `the_catalog_a_publication_grows_is_bounded` builds `MAX_PUBLISHED_GRANTS + 8` all-fresh grants against `::engine::InMemoryEngine::new()` and only asserts `taken == Some(MAX_PUBLISHED_GRANTS)` and that neither store grows past the ceiling. The withdrawal test beside it (`:677-683`) asserts the opposite invariant for the under-ceiling case: "case withdrawn: the licences still granted are untouched".

## Steps to Reproduce

1. Build the shared engine and fill the metering store to its ceiling through the seam: call `crate::state::publish_license_grants(&engine, &license_set(&grants), grants)` with `MAX_PUBLISHED_GRANTS` grants, each naming its own licence ARN and its own product code (exactly as `src/state/published_grants.rs:686-698` does). Confirm `store.licenses.len() == MAX_PUBLISHED_GRANTS`.
2. Pick one grant already in the store — call it KEPT, with licence ARN L_kept, product P_kept, registration token T_kept and buyer account 315241236658 — and construct one brand-new grant FRESH with a licence ARN and product code the store does not hold.
3. Publish BOTH, with FRESH ordered FIRST: `publish_license_grants(&engine, &{L_fresh, L_kept}, vec![FRESH, KEPT])`.
4. Observe the return value is `Some(1)`, not `Some(2)`: the removal loop at `src/state/published_grants.rs:143-156` deleted L_kept (and T_kept) bringing the map to MAX-1, FRESH filled that slot, and KEPT hit the `break` at `:167`.
5. Inspect the store: `store.licenses` no longer contains L_kept, `store.registration_tokens` no longer contains T_kept, and `store.products[P_kept].entitled_customers` no longer contains "315241236658" (settled at `:227-229`), although KEPT is a grant the publisher is still asserting.
6. POST `AWSMPMeteringService.BatchMeterUsage` with `{"UsageRecords": [{"Timestamp": <now-3600>, "CustomerAWSAccountId": "315241236658", "LicenseArn": "<L_kept>", "Dimension": "Users", "Quantity": 1}]}` — observe HTTP 400 `InvalidLicenseException` "Provide valid, active LicenseArns for a single product and retry." from `src/ops/batch_meter_usage.rs:420-424`.
7. POST `AWSMPMeteringService.ResolveCustomer` with `{"RegistrationToken": "<T_kept>"}` — observe HTTP 400 `InvalidTokenException` from `src/ops/resolve_customer.rs:210-214` for a token the store held before this publication.
8. Re-publish KEPT on its own: it still does not fit (the store is back at its ceiling), so the licence, the token and the entitlement are lost permanently — the comment at `src/state/published_grants.rs:160-162` says such a grant is "left for a later publication whole".
