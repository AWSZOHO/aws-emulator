// SPDX-License-Identifier: CC0-1.0

//! What a `DryRun` request of this service is, in the one place every operation that takes
//! the switch reads it from: the sentence such a request is refused with, the one modifier
//! that changes WHICH checks run before that refusal, and how a request naming that modifier
//! without the switch is refused.
//!
//! One concern of [`super`]'s store, in its own file: the constants and helpers here are
//! reached as `crate::state::…` exactly as every other part of it is, because the parent
//! re-exports them.

/// How KMS words `DryRunOperationException` on the wire: the request it checked would
/// have been served, and the dry-run switch is what refused it. Fixed text with no
/// variable parts.
///
/// The exception shape's own documentation — "the request was rejected because the DryRun
/// parameter was specified"
/// (`smithy_query(query="doc",shape="DryRunOperationException")`) — is API-reference prose
/// about the error class and is NOT the message a dry run is answered with, so every
/// operation that takes `DryRun` refuses with this constant instead.
///
/// One constant for the whole service, so no two operations word the same refusal
/// differently.
pub const DRY_RUN_MESSAGE: &str =
    "The request would have succeeded, but the DryRun option is set.";

/// The one `DryRunModifierType` the model declares
/// (`crate::ops::types::DRY_RUN_MODIFIER_TYPE_VALUES`), which waives the validation of the
/// ciphertext a request carries.
const DRY_RUN_MODIFIER_IGNORE_CIPHERTEXT: &str = "IGNORE_CIPHERTEXT";

/// Whether this request waived the validation of its ciphertext: `DryRunModifiers` "is an
/// optional parameter that only applies when DryRun is set to true. When set to
/// IGNORE_CIPHERTEXT, KMS performs only authorization validation without ciphertext
/// validation. This allows you to test permissions without requiring a valid ciphertext
/// blob" (`smithy_query(query="doc",shape="DecryptRequest",member="DryRunModifiers")`,
/// whose wording `ReEncryptRequest` repeats).
///
/// So an operation whose answer is `true` here examines no ciphertext at all — it neither
/// parses one, nor resolves the key one names, nor opens one — and judges the request on
/// the key the request itself names. `false` for every other request.
///
/// One reading for the whole service, so no two operations differ about when the waiver
/// applies.
pub fn waives_ciphertext_validation(dry_run: bool, modifiers: Option<&[String]>) -> bool {
    dry_run
        && modifiers.unwrap_or_default().iter().any(|modifier| {
            modifier == DRY_RUN_MODIFIER_IGNORE_CIPHERTEXT
        })
}

/// How this service words the refusal of a request that NAMED the modifiers without the
/// switch they modify. Fixed text with no variable parts.
///
/// The parameter "only applies when DryRun is set to true" (the documentation quoted above),
/// and a parameter that does not apply is not ignored: naming it without the switch is a
/// request the service refuses, so a caller testing permissions without a ciphertext learns
/// that the waiver it asked for never took effect instead of having its real ciphertext
/// requirement reported, or its call served as though it had asked for nothing.
///
/// One constant for the whole service, so the two operations that take the modifiers word
/// that refusal alike.
pub const DRY_RUN_MODIFIERS_WITHOUT_THE_SWITCH: &str =
    "DryRunModifiers can only be specified when DryRun is true";

/// The sentence a request naming `DryRunModifiers` without `DryRun` set is refused with, or
/// `None` for every other request — one that set the switch, and one that named no modifiers
/// at all.
///
/// Read BEFORE anything the modifiers would change, so a request whose waiver does not apply
/// is refused for that rather than answered as the request it would have been without it.
/// The member being PRESENT is what names it: a list the request carried, empty or not, is a
/// parameter the caller specified.
pub fn modifiers_without_the_switch(
    dry_run: bool,
    modifiers: Option<&[String]>,
) -> Option<&'static str> {
    (!dry_run && modifiers.is_some()).then_some(DRY_RUN_MODIFIERS_WITHOUT_THE_SWITCH)
}
