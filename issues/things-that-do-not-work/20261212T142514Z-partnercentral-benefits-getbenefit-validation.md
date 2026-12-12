Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 99efed99ea79e0a8b0211b656929577ed8c5a770

# GetBenefit states its Identifier is pattern-refused by the centralized walk, but the model constrains that member not at all

_Filed: 2026-12-12T14:25:13Z_
_Operation: GetBenefit | Class: validation_

> _Note: this issue was identified against the code base at commit `99efed99ea79e0a8b0211b656929577ed8c5a770`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`get_benefit.rs` asserts twice that this operation's `Identifier` carries the modelled pattern `^(arn:.+|ben-[0-9a-z]{14})$` and that the centralized constraint walk has already refused anything outside it before the handler body runs. The model declares `GetBenefitInput$Identifier` as a bare `String` with NO `@pattern` and NO `@length` — which the SAME FILE's generated "Modeled contract" section states one screen below the hand-written claim — so nothing enforces that grammar anywhere: the walk has no constraint to check, and the handler, trusting the comment, checks nothing itself.

The consequence is that an `Identifier` in neither form the handler's own documented grammar admits is carried straight into the store lookup: `crate::state::resolve_identifier` hands any string that does not start with `arn:` back unchanged as a candidate id, the id misses the catalog's benefit map, and the request is answered 404 ``Benefit `<whatever the caller sent>` not found`` — e.g. ``Benefit `` not found`` for an empty `Identifier`.

The comment is a copy of the one in the sibling read `get_benefit_allocation.rs`, where the pattern IS modelled (`BenefitAllocationIdentifier`, `^(arn:.+|benalloc-[0-9a-z]{14})$`), so the two otherwise-parallel reads make the same claim while only one of them is true, and a malformed identifier is answered 400 `ValidationException` by one and 404 `ResourceNotFoundException` by the other. The crate's own test repeats the false premise ("an identifier the modelled pattern admits") and every row it drives happens to satisfy the `BenefitId` grammar, so nothing pins what the handler does with an identifier outside it.

Either the two claims must go, or the grammar the handler says it accepts has to be enforced where the crate enforces the other rules the model leaves to it (`crate::state::member_validation_exception`, as `RecallBenefitApplication` does for the bounds its own members carry) — today neither is the case.

## Evidence

The model, `smithy_query(query="operation", operation="GetBenefit")`:
```
"GetBenefit": {"input": {"Catalog": {"target": "CatalogName", "required": true, "pattern": "^[A-Za-z0-9_-]+$"},
                        "Identifier": {"target": "String", "required": true}}
```
— `Identifier` carries no `pattern` and no `length`. Compare the sibling in the same call group: `GetBenefitAllocation` -> `"Identifier": {"target": "BenefitAllocationIdentifier", "required": true, "pattern": "^(arn:.+|benalloc-[0-9a-z]{14})$"}`.

The handler's first claim, `services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/ops/get_benefit.rs:9-12`:
```
//! `ListBenefits` reports them. `Identifier` accepts either form the modelled pattern
//! admits (`^(arn:.+|ben-[0-9a-z]{14})$`), and an identifier that names no benefit OF THE
//! CATALOG the request named — like a catalog the service does not serve — is a modelled
//! `ResourceNotFoundException`.
```

The same file's generated contract, `src/ops/get_benefit.rs:59`, contradicting it:
```
//! * `Identifier` (String) **required** — The unique identifier of the benefit to retrieve.
```

The handler's second claim, the one the body relies on — `src/ops/get_benefit.rs:180-181`:
```rust
        // `Catalog`'s and `Identifier`'s own patterns are refused by the centralized walk
        // before this body runs.
```
and the body under it, `src/ops/get_benefit.rs:196-206`, which does no grammar check and answers the benefit lookup's 404 instead:
```rust
        let Some(benefit) = store.benefit(&input.catalog, &region, &input.identifier) else {
            return Err(GetBenefitErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::not_found_message(
                        crate::state::BENEFIT_KIND,
                        &input.identifier,
                    ),
```

Why any text reaches that lookup — `src/state.rs:1613-1614` (`resolve_identifier`):
```rust
    if !identifier.starts_with("arn:") {
        return Some(identifier.to_string());
    }
```

The identical comment in the sibling where the claim IS true, `src/ops/get_benefit_allocation.rs:258-259`:
```rust
        // `Catalog`'s and `Identifier`'s own patterns are refused by the centralized walk
        // before this body runs.
```

Test coverage that repeats the premise without pinning the case, `tests/all/get_benefit.rs:324-325` and its rows at `:340-363`:
```
/// Rule 4: an identifier the modelled pattern admits but which names no benefit OF THE
/// CATALOG the request asked about is refused with the benefit-lookup message.
```
every row there (`UNKNOWN_BENEFIT = "ben-00000000000000"` at `:59`, and ARNs) satisfies the `^(arn:.+|ben-[0-9a-z]{14})$` grammar, so no row sends an identifier outside it.

## Steps to Reproduce

1. Run `smithy_query(query="operation", operation="GetBenefit")`: `Identifier` is `{"target": "String", "required": true}` — no `pattern`, no `length`.
2. Read `src/ops/get_benefit.rs:9-12` and `:180-181`: both state that `Identifier` has the modelled pattern `^(arn:.+|ben-[0-9a-z]{14})$` and that the centralized walk refuses anything outside it before the body runs.
3. Read `src/ops/get_benefit.rs:59` — the generated contract in the same file prints the member as a bare `(String)`, so there is no pattern for the walk to enforce.
4. Call `GetBenefit` with `{"Catalog": "AWS", "Identifier": ""}` (or `"ben-BAD"`): the walk passes it, `state::resolve_identifier` (`src/state.rs:1613-1614`) returns it unchanged, and the answer is 404 ``Benefit `` not found`` — a request the handler's own documented grammar says never reaches the lookup.
5. Call `GetBenefitAllocation` with the same malformed `Identifier`: there the pattern is modelled, so the walk answers 400 `ValidationException` — the two parallel reads carrying the identical comment behave differently.
