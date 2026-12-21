Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: 863b91959adc00f9ef9fcd306075ee3c3b444fc2

# A ListRecords page token is scoped to the feature group NAME, not the incarnation, so a cursor of a deleted group resumes the successor group's listing and steps over its records

_Filed: 2026-12-21T23:55:43Z_
_Operation: ListRecords | Class: pagination_

> _Note: this issue was identified against the code base at commit `863b91959adc00f9ef9fcd306075ee3c3b444fc2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other per-group read and write of this crate carries the feature group's INCARNATION — the value that tells two feature groups sharing one name apart — into this service's own store, so data written for one group is never served as another's (`store.group_mut(&input.feature_group_name, incarnation)`). The one piece of per-group state this crate hands to a CLIENT, the `ListRecords` page cursor, is scoped by the group's NAME alone: it is minted with `cursor.encode(&definition.name)` and read back with `PageCursor::decode(token, &definition.name)`.

Because the name is all that is bound into the token, a cursor minted while the name belonged to one feature group still DECODES when the name has since been deleted and taken by a feature group created later — which this crate insists is a different feature group holding none of the first one's records. Two consequences, both from input the model allows:

* The token is not refused. `page_cursor`'s own doc states that "a token replayed against another feature group names nothing in that group's listing and does not decode" and that "a token is never a cross-group read primitive"; here it decodes and is served with HTTP 200.
* The resumed listing of the NEW group starts at the OLD group's cursor identifier, so every record the new group holds that sorts BELOW that identifier is stepped over and never listed — and because the walk then finds nothing above the cursor, the response carries no `NextToken`, so a paginating client is told the listing is complete. `page_cursor`'s doc names exactly that as the failure the cursor form is built to avoid: "a listing that repeats an identifier it already served is wrong in a way a caller can see and resume from, while one that steps over an identifier it never served is not."

The incarnation is already in hand in the handler — it is destructured from `resolve_group` two statements earlier and passed to `group_mut` on the very line the cursor is decoded for — so nothing new has to be resolved or stored; the token's scope simply omits it.

## Evidence

The handler threads the incarnation into the STORE lookup but only the name into the TOKEN — services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src/ops/list_records.rs:242-247:
```rust
        let (record_identifiers, next_cursor) = store
            .group_mut(&input.feature_group_name, incarnation)
            .map(|group| group.page_identifiers(cursor.as_ref(), include_soft_deleted, page_size))
            .unwrap_or_default();
        drop(store);
        let next_token = next_cursor.map(|cursor| cursor.encode(&definition.name));
```
and the decode side, src/ops/list_records.rs:207-220:
```rust
        // The page cursor: an opaque token naming the record the page resumes at ...
        // It is read back under the SCOPE of the feature
        // group this request resolved to, the listing a cursor is a position in, so a
        // token issued for another group names no page here and is refused exactly as a
        // token this service never issued is. The scope is the group's own name, so the
        // two spellings the modelled `FeatureGroupNameOrArn` admits resume one listing.
        let cursor = match input.next_token.as_deref() {
            None => None,
            Some(token) => Some(
                PageCursor::decode(token, &definition.name)
                    .ok_or_else(|| validation(page_cursor::INVALID_TOKEN_MESSAGE))?,
            ),
        };
```

The claim the name-only scope breaks — src/state/page_cursor.rs:29-34:
```
//! A cursor is also SCOPED to the listing that issued it. A page token names a position in
//! ONE feature group's ordered store, so the group the page was listed from is bound into
//! the token and checked when it comes back: a token replayed against another feature
//! group names nothing in that group's listing and does not decode, exactly as a token
//! this service never issued does not. Both are refused the one way a cursor can be
//! refused ([`INVALID_TOKEN_MESSAGE`]), so a token is never a cross-group read primitive.
```
and the guarantee the resumed walk breaks — src/state/page_cursor.rs:24-27:
```
//! That last fallback can only repeat identifiers the listing has
//! already served — never step over one it has not — which is the guarantee the whole form
//! gives as well: a cursor naming a record the group no longer holds resumes at the
//! records above it.
```

What "another feature group" means in this crate — src/state.rs:13-16:
```
//! a definition from the records a caller happens to write. A name is only ever LENT to a
//! feature group — it is free again the moment that group is deleted — so the records held
//! under it are the records of ONE group ([`ResolvedFeatureGroup`]) and are withdrawn as
//! soon as the name resolves to a group created later.
```
and src/state.rs:1215-1219, the value that enforces it everywhere EXCEPT the token:
```
/// The incarnation travels with the definition because a name is only ever lent to a group:
/// it is free again once the group is deleted, and the next group created under it is
/// another feature group holding none of the first one's records. Every operation carries
/// it into this service's own store, which is keyed by name
```

Test coverage — nothing pins the same-name case. tests/all/list_records_page_token_scope.rs:346-351 exercises "one group's token replayed against another" only across DIFFERENTLY NAMED groups:
```rust
        Refused {
            case: "one group's token replayed against another".to_owned(),
            group: "other".to_owned(),
            token: src_token.clone(),
            max_results: Some(100),
        },
```
and tests/all/feature_group_recreated_name.rs (which does delete and recreate one name, lines 335/382/428/501, and does call `Call::ListRecords`, line 318) never resumes a listing with a `NextToken` across the recreation.

## Steps to Reproduce

1. Register feature group `orders` through the shared feature-group directory the way tests/all/feature_group_recreated_name.rs:89 does (`CreateFeatureGroup`), with an OnlineStore enabled.
2. `PUT /FeatureGroup/orders` five times, with record identifiers `a1`..`a5`.
3. `POST /FeatureGroup/orders/ListRecords` with `{"MaxResults": 2}`; observe `RecordIdentifiers: ["a1","a2"]` and a `NextToken` T (the cursor resumes at `a3`).
4. Delete the group (`DeleteFeatureGroup`, i.e. `FeatureGroupDirectory::forget`) and create `orders` again — a second feature group of the same name, minted with a new `FeatureGroupIncarnation`.
5. `PUT /FeatureGroup/orders` once, with record identifier `a1`, so the new group holds exactly one record, ordered BELOW the old cursor.
6. `POST /FeatureGroup/orders/ListRecords` with `{"NextToken": T}`. Observe HTTP 200 with `RecordIdentifiers: []` and no `NextToken`: `PageCursor::decode(T, "orders")` succeeded because the scope digest is of the NAME only, the walk resumed at `a3`, and the new group's record `a1` was stepped over — rather than the `Invalid pagination token` (400 `ValidationError`) the crate states for a token issued for another feature group.
