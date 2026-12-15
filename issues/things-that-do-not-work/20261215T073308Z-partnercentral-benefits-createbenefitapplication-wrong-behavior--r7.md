Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 21315857ca04efea78224e702462547c36d7783a

# The ClientToken fingerprint renders an over-deep BenefitApplicationDetails subtree as `null`, so a request the depth guard must refuse replays an earlier create as a success

_Filed: 2026-12-15T07:33:08Z_
_Operation: CreateBenefitApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `21315857ca04efea78224e702462547c36d7783a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::request_fingerprint` takes a request's identity over `document_canonical`, which `render_document` produces with a depth budget of `MAX_DETAILS_DEPTH + 1`. When that budget is exhausted `render_document` emits the literal text `"null"` — the SAME text it emits for `Document::Null` — so a `BenefitApplicationDetails` document whose nesting exceeds the guard renders identically to a shallower document carrying an explicit JSON `null` at the boundary. That breaks the property the function's own doc states ("the CANONICAL text one value renders as and no other does" / "two values this crate holds as different values ([`same_value`]) render as different texts"), and `render_document`'s justification for the arm ("a create or update already refused anything deeper than `MAX_DETAILS_DEPTH`, so the exhausted arm is unreachable for a stored document") does not hold on the path that reaches it: the create builds the fingerprint and answers the `ClientToken` replay BEFORE `details_refusal` judges the document's depth.

Consequence: a create that reuses a spent `ClientToken` with a DIFFERENT, over-deep document fingerprints identically to the request that spent the token, so `replayed_create` reports a retry and the handler answers 200 with the first call's `Id`/`Arn`/`Revision`. The request is neither refused with the depth `ValidationException` it violates nor with the `ConflictException` a different request carrying a spent token gets, and its document is silently dropped. `UpdateBenefitApplication` has the identical ordering (fingerprint → replay → `details_refusal`) and the identical collapse.

The already-fixed int/float collapse (`…createbenefitapplication-wrong-behavior--r6`) is the same shape of defect in the same renderer, but a different cause: that one was fixed by tagging a number with its JSON type (`canonical_number`); the depth-exhaustion arm still renders a distinct value as another value's text.

## Evidence

The claim the rendering makes about itself — `src/state.rs:2362-2364`:
```
/// `value` as the CANONICAL text one value renders as and no other does, with the levels
/// this walk may still descend — the text a request's identity is taken over
/// ([`request_fingerprint`]).
```
and `src/state.rs:2602-2605`:
```
/// What the rendering is canonical FOR is the identity: one value renders as one text, and
/// two values this crate holds as different values ([`same_value`]) render as different
/// texts — which is why it is [`document_canonical`] and not the JSON text a client reads,
/// where a number's digits alone would let an integer stand for the float that equals it.
```

The code that breaks it — `src/state.rs:2409-2417`:
```rust
/// Bounded by `budget` so the recursion cannot exhaust the stack on a caller-supplied
/// document; a create or update already refused anything deeper than
/// [`MAX_DETAILS_DEPTH`], so the exhausted arm is unreachable for a stored document.
fn render_document(value: &Document, budget: usize, number: fn(&Number) -> String) -> String {
    let Some(next) = budget.checked_sub(1) else {
        return "null".to_string();
    };
    match value {
        Document::Null => "null".to_string(),
```
— the exhausted arm and the `Document::Null` arm produce the same text.

The budget the fingerprint uses, `src/state.rs:2623`:
```rust
    let canonical = document_canonical(&Document::Object(supplied), MAX_DETAILS_DEPTH + 1);
```
(the wrapper object consumes one level, so the details document is rendered with exactly `MAX_DETAILS_DEPTH`), while the depth guard tests the same budget — `src/state.rs:2681` and `src/state.rs:2756-2764`:
```rust
    if !document_fits(document, MAX_DETAILS_DEPTH) {
        return Some(details_depth_requirement());
...
fn document_fits(value: &Document, budget: usize) -> bool {
    let Some(next) = budget.checked_sub(1) else {
        return false;
    };
```
— so `render_document` emits `"null"` at exactly the position `document_fits` returns `false` at.

Why the guard is too late to protect the comparison — `src/ops/create_benefit_application.rs:341-347` (the document goes into the fingerprint):
```rust
            (
                crate::state::DETAILS_MEMBER,
                input
                    .benefit_application_details
                    .as_ref()
                    .map(crate::state::fingerprint_value),
            ),
```
`src/ops/create_benefit_application.rs:381-397` (the replay is answered first):
```rust
        match store.replayed_create(&input.client_token, &fingerprint) {
...
            Ok(Some(existing)) => {
                return Ok(CreateBenefitApplicationOutput {
                    id: Some(existing.id.clone()),
                    arn: Some(existing.arn.clone()),
                    revision: Some(existing.created_revision_text()),
                })
            }
```
and `src/ops/create_benefit_application.rs:456-463` (the depth guard, never reached on a replay):
```rust
            if let Some(refusal) = crate::state::details_refusal(
                crate::state::DETAILS_MEMBER,
                input.benefit_application_details.as_ref(),
            ) {
```
The same ordering in the sibling write: `src/ops/update_benefit_application.rs:339-345` (document in the fingerprint), `:373` `match store.replayed_application_write(Self::NAME, &input.client_token, &fingerprint)`, `:377-383` (the replay answer), `:435` `crate::state::details_refusal(`.

Test coverage: `tests/all/client_token_request_identity.rs` and `tests/all/idempotent_parameter_mismatch.rs` drive the fingerprint over differing members, and `tests/all/details_document_guard.rs` drives the depth guard — but no row combines a spent `ClientToken` with a document that crosses the depth boundary, which is the case where the two rules meet.

## Steps to Reproduce

1. Build D_B: a chain of 31 nested JSON objects whose innermost member's value is `null` (e.g. {"a":{"a":…{"a":null}…}}). `document_fits(D_B, MAX_DETAILS_DEPTH)` is true, so the depth guard accepts it.
2. Call `CreateBenefitApplication` with `Catalog: "AWS"`, `ClientToken: "tok"`, a valid `BenefitIdentifier`, and `BenefitApplicationDetails: D_B` — 200; the store records `client_tokens["tok"].request_fingerprint = F`.
3. Build D_A: the same chain of 31 objects, but with `{"x":"y"}` in place of the innermost `null` (32 nested objects). `document_fits(D_A, MAX_DETAILS_DEPTH)` is false, so `details_refusal` would refuse it with "Member must nest no deeper than 32 levels".
4. Call `CreateBenefitApplication` again with the SAME `ClientToken: "tok"` and `BenefitApplicationDetails: D_A`: `request_fingerprint` renders D_A with the exhausted budget at the innermost object, emitting `"null"` there, so the canonical text equals D_B's and the fingerprint is again F.
5. Observe the answer: 200 carrying the FIRST create's `Id`/`Arn`/`Revision` (the `Ok(Some(existing))` arm at `create_benefit_application.rs:391`), instead of the depth `ValidationException` the document violates or the `ConflictException` (`IDEMPOTENT_PARAMETER_MISMATCH`) a different request on a spent token gets.
6. Call `GetBenefitApplication` on that `Id`: `BenefitApplicationDetails` is still D_B — D_A was neither stored nor refused.
7. Repeat steps 2-5 against `UpdateBenefitApplication` (same ClientToken, same two documents) for the identical outcome on that path.
