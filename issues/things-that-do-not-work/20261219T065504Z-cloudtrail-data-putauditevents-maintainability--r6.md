Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: 76e75d6b85524f63b1f2e7ffb10827841e7d6fab

# Read the channel ARN's account field through service_common::arn::is_account_id instead of re-deriving it

_Filed: 2026-12-19T06:55:03Z_
_Operation: PutAuditEvents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `76e75d6b85524f63b1f2e7ffb10827841e7d6fab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::parse_channel_arn` — the one reading `PutAuditEvents` resolves `channelArn` with (the handler calls it through `crate::state::parse_channel_ref`) — hand-rolls the "is this an AWS account id?" computation and declares its own 12-digit constant for it, even though it already depends on `service-common` and calls `::service_common::arn::parse_of` on the line immediately above. `service_common::arn` exports exactly that predicate, `is_account_id`, with the identical body, and its doc declares itself "the one reading of that form ... for the account field of an ARN". So the same computation exists twice in the tree with two separate `ACCOUNT_ID_DIGITS` constants, and the two copies can drift.

The `parse_channel_arn` doc itself frames the hand-rolled span as "what that parse leaves to the service", but the shared ARN module does not leave the account-field reading to the service: it publishes it.

The replacement is byte-for-byte the same predicate (`value.len() == 12 && value.bytes().all(|b| b.is_ascii_digit())` on `arn.account`), so every response and every existing test stays unchanged; the crate-local `ACCOUNT_ID_DIGITS` becomes dead and goes with it.

## Evidence

Hand-rolled copy, in this crate:

`services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:104-105`
```
/// How many digits an AWS account id is written with.
const ACCOUNT_ID_DIGITS: usize = 12;
```

`services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:142-149` (note `parse_of` from the shared module on line 142, then the re-derivation on line 147):
```
    let arn = ::service_common::arn::parse_of(value, CHANNEL_ARN_VENDOR)?;
    if arn.partition != emulator_partition() {
        return None;
    }
    let region = ::service_common::arn::region_of(value, CHANNEL_ARN_VENDOR)?;
    if arn.account.len() != ACCOUNT_ID_DIGITS || !arn.account.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
```

The existing shared API it duplicates, in a crate this one already depends on:

`services/common/src/arn.rs:480-493`
```
/// The digits an AWS account id carries: every account id is exactly twelve of them, which
/// is what an identity ARN's account field holds.
const ACCOUNT_ID_DIGITS: usize = 12;

/// Whether `value` is an AWS ACCOUNT ID: exactly [`ACCOUNT_ID_DIGITS`] decimal digits.
///
/// The one reading of that form, for the account field of an ARN ([`is_iam_principal_arn`])
/// and for a member that carries an account id on its own — a policy's account principal
/// ([`super::iam_policy_principals`]), a registry or owner id — so no two callers disagree
/// about what an account id is.
#[must_use]
pub fn is_account_id(value: &str) -> bool {
    value.len() == ACCOUNT_ID_DIGITS && value.bytes().all(|byte| byte.is_ascii_digit())
}
```

The crate's own doc for the hand-rolled reader claims the shared parse leaves this to the service:

`services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:133-137`
```
/// A channel ARN is `arn:aws:cloudtrail:<region>:<account-id>:channel/<channel-id>`. The
/// six fields and the vendor are read through `::service_common::arn`, the ONE ARN parse
/// the services share, and this reader adds what that parse leaves to the service: the
/// partition this emulator serves ([`emulator_partition`]), the Region label and the
/// 12-digit account a regional account-owned resource is addressed by, ...
```

Test coverage that pins the behaviour across the swap (both account-field refusal shapes are already table cases):

`services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/tests/all/channel_arn_syntax.rs:89` `the_channel_arn_grammar_decides_which_refusal_a_reference_takes`, rows `"an account field of eleven digits"` (line 219) and `"an account field that is not digits"` (line 230); plus `tests/all/put_audit_events.rs:857` `channel_resolution_answers_the_modelled_error_for_each_arn_form` and `tests/all/put_audit_events.rs:1150` `a_channel_resolves_by_its_arn_or_by_its_arn_suffix`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs and read lines 104-105 and 141-161 (`parse_channel_arn`), the reader `PutAuditEvents` resolves `channelArn` through (src/ops/put_audit_events.rs:681 calls `crate::state::parse_channel_ref`, which calls `parse_channel_arn`).
2. Observe the crate-local `const ACCOUNT_ID_DIGITS: usize = 12;` and the inline `arn.account.len() != ACCOUNT_ID_DIGITS || !arn.account.bytes().all(|b| b.is_ascii_digit())` check on line 147.
3. Open services/common/src/arn.rs lines 480-493 and observe `pub fn is_account_id(value: &str) -> bool` with the identical body and its doc declaring itself "The one reading of that form, for the account field of an ARN".
4. Note that line 142 of state.rs already calls `::service_common::arn::parse_of`, so the shared module is in scope and in Cargo.lock: the local span is a second copy of a published predicate.
5. Replace line 147's condition with `!::service_common::arn::is_account_id(arn.account)`, delete the now-unused crate-local `ACCOUNT_ID_DIGITS`, and run the suite — `the_channel_arn_grammar_decides_which_refusal_a_reference_takes` (including the eleven-digit and non-digit account rows) and the PutAuditEvents ARN-form tables must stay green with identical responses.
