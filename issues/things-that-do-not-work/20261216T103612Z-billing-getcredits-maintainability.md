Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: cd442d816d56d3d67c910fbc0bfdbb1d5d6b33db

# The "an empty stored list is reported as an absent member" projection rule is written out four times, once per projecting handler

_Filed: 2026-12-16T10:36:11Z_
_Operation: GetCredits | Class: maintainability_

> _Note: this issue was identified against the code base at commit `cd442d816d56d3d67c910fbc0bfdbb1d5d6b33db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Four handlers of this crate each define their own private `optional_list` implementing the same projection rule — a stored list that is empty is reported as an ABSENT optional member rather than as an empty list. The crate's convention is that a rule every projection shares is stated once in `crate::state` (as `crate::state::amount`, `crate::state::timestamp`, `crate::state::health_status`, `crate::state::page_limit` and `crate::state::requested_tag_set` are), so these four copies can drift apart on what an empty stored list projects to. They already have drifted in form: three take `Vec<Entry>` generically while `get_credits.rs`'s copy takes `&[String]` and clones, and each states the rule in different words. The fix is to state the rule once in `crate::state` and have the four handlers call it; every response and every existing test stays unchanged.

## Evidence

Four copies of the same rule:

`services/service-com-amazonaws-billing-awsbilling/src/ops/get_contract_information.rs:139-148`:
```
/// A stored list as an optional modeled list: absent when nothing is recorded,
/// which is what the model says about a contract that carries no restriction —
/// "an empty or absent value indicates that no restrictions apply".
fn optional_list<Entry>(entries: Vec<Entry>) -> Option<Vec<Entry>> {
    if entries.is_empty() {
        None
    } else {
        Some(entries)
    }
}
```
`src/ops/list_contractual_investments.rs:271-280`:
```
/// A stored list as an optional modeled list: absent when nothing is recorded,
/// which is what the model's optional `investmentRestrictions` and
/// `investmentMultipliers` members say about an investment that carries none.
fn optional_list<Entry>(entries: Vec<Entry>) -> Option<Vec<Entry>> {
    if entries.is_empty() {
        None
    } else {
        Some(entries)
    }
}
```
`src/ops/list_contractual_investment_attestations.rs:295-305`:
```
/// A stored list as an optional modeled list: absent when nothing is recorded,
/// which is what the model's optional `rejectionReasons` member says about an
/// attestation nothing has rejected ...
fn optional_list<Entry>(entries: Vec<Entry>) -> Option<Vec<Entry>> {
    if entries.is_empty() {
        None
    } else {
        Some(entries)
    }
}
```
`src/ops/get_credits.rs:330-337` — the already-drifted fourth copy:
```
/// A stored list as an optional modeled list: absent when nothing is recorded.
fn optional_list(values: &[String]) -> Option<Vec<String>> {
    if values.is_empty() {
        None
    } else {
        Some(values.to_vec())
    }
}
```
Contrast the crate's single-statement convention for shared projection rules, e.g. `src/state/health.rs:290-302` (`health_status`, "Shared by every read that projects a billing view, so `GetBillingView` and `ListBillingViews` cannot report one view's health two ways") and `src/state/page_size.rs:19-36` (`page_limit`, "Every read's own `maxResults` default and bounds stay beside that read ...; what they mean for the walk is this one computation").

Existing tests that cover the four projections and must stay green unchanged: `tests/all/credits.rs`, `tests/all/contract_information.rs`, `tests/all/contractual_investments.rs`, `tests/all/contractual_investment_attestations.rs` and `tests/all/contractual_investment_attestation_listing.rs`.

## Steps to Reproduce

1. grep the crate for `fn optional_list`: four private definitions appear, in `src/ops/get_contract_information.rs`, `src/ops/list_contractual_investments.rs`, `src/ops/list_contractual_investment_attestations.rs` and `src/ops/get_credits.rs`.
2. Read all four: each implements the identical branch (empty stored list -> `None`, otherwise `Some`), and the fourth already differs in signature (`&[String]` with a clone instead of `Vec<Entry>` by value).
3. Compare with `crate::state::health_status` and `crate::state::page_limit`, which the crate documents as the single statement of a projection/paging rule shared by every read.
4. Hoist one implementation into `crate::state`, have the four handlers call it, and re-run the test suite: every response byte and every assertion above is unchanged.
