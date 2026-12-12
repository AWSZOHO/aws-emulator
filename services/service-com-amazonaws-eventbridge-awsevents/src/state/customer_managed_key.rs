// SPDX-License-Identifier: CC0-1.0

//! WHICH KMS keys a resource of this service may be configured with — the checks every
//! writer of a `KmsKeyIdentifier` makes before the resource is stored as encrypted under
//! the key the request named.
//!
//! Every resource of this service that carries a customer managed key carries it for the
//! same reason: "the identifier of the KMS customer managed key for EventBridge to use, if
//! you choose to use a customer managed key to encrypt events on this event bus"
//! (`smithy_query(query="doc",shape="CreateEventBusRequest",member="KmsKeyIdentifier")`),
//! and the same sentence stands over an archive's and a connection's. Two questions are
//! asked of the identifier, in this order, because the second has no answer until the first
//! does.
//!
//! WHETHER THE ALIAS IT NAMES RESOLVES AT ALL ([`unresolvable_alias`]). "The
//! identifier can be the key Amazon Resource Name (ARN), KeyId, key alias, or key alias ARN"
//! (the same doc), so an identifier in either alias spelling names no key by itself: it names
//! an ALIAS, a pointer this account and Region either hold one of or do not, and KMS is what
//! resolves it to a key. An alias nothing holds resolves to no key, so the configuration
//! names nothing to encrypt under. That question is put to KMS over the in-process callback
//! into this same emulator, the tree's one reading of a caller-supplied key identifier
//! ([`::service_common::kms_key`]), so what resolves here is exactly what that service's own
//! `DescribeKey` answers.
//!
//! WHETHER THE KEY IT RESOLVED CAN WRAP THIS SERVICE'S DATA
//! ([`non_symmetric_key_violation`]). EventBridge performs that encryption by having a data
//! key generated under the key ([`super::bus_encryption`]), and only a symmetric encryption
//! key can produce one — an asymmetric key pair performs public-key cryptography and an HMAC
//! key only authenticates — so a key of any other kind is a key that can never wrap this
//! service's data. The key is read where its own handlers wrote it
//! ([`kms_store::ComAmazonawsKmsTrentserviceState::resolve`]), which takes every form the
//! member admits, so an alias is judged by the key it points at and pointing the alias at a
//! symmetric key moves the verdict with nothing else changed.
//!
//! That is why such a configuration is REFUSED rather than stored: the resource would
//! otherwise be reported as encrypted under a key that can encrypt nothing, or under one that
//! cannot be reached at all, and the error the caller made would surface on each later
//! publication, or never, instead of at the call that asked for it.
//!
//! The two refusals are WORDED differently, because only one of them is this service's own
//! judgement. A key of the wrong KIND is a fact this service reads itself, so it states its own
//! reason clause about the KMS resource the identifier names, in the one spelling that says
//! which account and Region it is in — the spelling every read of the resource reports its key
//! back under. An ALIAS that resolves to nothing is KMS's answer, reached by CALLING KMS, so
//! the refusal carries that answer's own sentence verbatim inside the envelope the SDK layer
//! which relayed the call states around it ([`unresolved_alias_reason`]): a caller then reads
//! which KMS resource was not found — an alias, rather than a key — and can tell an alias it
//! has yet to create from a key reference it has to repair.
//!
//! The emulator refuses only what it can SHOW, so each of these is evidence of nothing and
//! lets the configuration through, as the key-policy checks of this service do: no KMS in
//! this process to ask, an identifier naming a resource of another account, an answer that is
//! about KMS rather than about the resource, and an identifier naming a KEY directly — by its
//! id or its key ARN — that no store here has a record of, which may be a key this emulator
//! was never told about rather than one that is missing.

use ::service_com_amazonaws_kms_trentservice::state as kms_store;

use super::*;

/// What a write refuses an identifier naming a key that cannot encrypt this service's data
/// with: the KMS RESOURCE the identifier names, and the one property of the key that fails
/// the rule.
///
/// The parameter clause carries the identifier rather than the member's name, which is how
/// this service words a refusal of a value it resolved somewhere else, and it carries it in
/// the one spelling that says which account and Region the resource is in — the same
/// completion to an ARN every read of a resource reports its key back under
/// ([`kms_key_identifier`]), so a bare key id and a bare alias are named the way the key or
/// alias they name is. The reason is stated of the key the identifier resolved to rather
/// than of the request.
pub fn not_symmetric_reason(identifier: &str) -> String {
    format!("Parameter {identifier} is not valid. Reason: Specified KMS Key is not symmetric.")
}

/// The name the SDK layer that resolves a key identifier reports KMS under: what the relayed
/// call's envelope names as the service that answered.
const KMS_RELAY_SERVICE: &str = "Kms";

/// What a write refuses an identifier whose ALIAS KMS holds no alias for with: this service's
/// parameter clause wrapped around the answer KMS ITSELF gave about that resource.
///
/// Unlike [`not_symmetric_reason`], the other verdict this module takes on the same member,
/// nothing of the reason is worded here: the alias is resolved by CALLING KMS, so the sentence
/// KMS answered travels verbatim — naming the ALIAS it holds none of, in the spelling it
/// resolved ([`kms_key_identifier`]) — followed by the envelope the SDK layer that relayed the
/// call states around a failed call: the service it was made to, the status that service
/// answered with, that call's own identifier and how many attempts it took
/// (`service_common::relayed_refusal`, the workspace's one rendering of that envelope). The
/// status and the identifier are the ones the relayed ANSWER carried, so the message describes
/// the call that was actually made.
///
/// That is what lets a caller tell the two faults apart: an identifier whose alias is missing
/// reports the missing ALIAS, while one whose key fails this service's own rule reports the key
/// — so handling keyed on the text takes the branch that matches the fault.
pub fn unresolved_alias_reason(refused: &::service_common::kms_key::RefusedKeyLookup) -> String {
    format!(
        "Parameter {answered}{envelope} is not valid.",
        answered = refused.message,
        envelope = ::service_common::relayed_refusal::relay_envelope_of(
            ::service_common::relayed_refusal::RelayedCall::once(
                KMS_RELAY_SERVICE,
                refused.status,
            ),
            &refused.request_id,
        ),
    )
}

/// The `alias/<name>` an identifier names an alias by, in either spelling the member admits —
/// and `None` for an identifier naming a key DIRECTLY, by its id or its key ARN.
///
/// The two are kept apart because only one of them is a NAME this emulator holds: an alias is
/// a pointer KMS resolves, so this account and Region either hold one of that name or they do
/// not, while a key id or key ARN names the key itself — one no store here has a record of may
/// be a key this emulator was never told about, which is why the checks of this module read
/// such an identifier as evidence of nothing.
fn alias_named_by(identifier: &str) -> Option<&str> {
    let resource = ::service_common::arn::parse(identifier).map_or(identifier, |arn| arn.resource);
    resource.starts_with(kms_store::ALIAS_PREFIX).then_some(resource)
}

/// The sentence a write is refused with when the ALIAS an identifier names resolves to NO key —
/// and `None` when it resolves, when the identifier names a key directly, and for every answer
/// that is evidence of nothing.
///
/// The whole refusal is answered (rather than a bare verdict) because it carries what KMS itself
/// said about the resource the identifier names ([`unresolved_alias_reason`]), which no caller
/// of this function can word for itself. The identifier KMS is asked about is the one spelling
/// that says which account and Region the resource is in ([`kms_key_identifier`]), so that is
/// the spelling its answer names.
///
/// "The identifier can be the key Amazon Resource Name (ARN), KeyId, key alias, or key alias
/// ARN" (the member's own documentation), so an identifier in either alias spelling does not
/// name a key at all: it names an ALIAS, which KMS resolves to the key it points at, and no
/// `@length` or `@pattern` can follow that pointer. An alias this account and Region hold none
/// of therefore resolves to nothing, and a resource stored on it would be reported as encrypted
/// under a key that cannot be reached at all — with the error the caller made surfacing on each
/// later publication, or never, instead of at the call that asked for it.
///
/// KMS is ASKED rather than read, through the in-process callback into this same emulator
/// ([`::service_common::kms_key::key_lookup_refusal`], the tree's one reading of a
/// caller-supplied key identifier): an alias `CreateAlias` holds resolves to the key it points
/// at, one `DeleteAlias` removed stops resolving, and one re-pointed resolves to the new key,
/// with no copy of any of it here. A predefined Amazon Web Services alias resolves too, since
/// KMS associates one with a key on the first call that names it.
///
/// `None` — establish nothing, refuse nothing — for a request naming no key at all, for the
/// empty identifier (which names the Amazon Web Services owned key rather than a missing one)
/// and for every answer that is NOT KMS stating it cannot resolve the identifier: no KMS in
/// this process to ask, an alias of another account, an answer about KMS rather than about the
/// resource. That is the same reading this service takes of every other service it asks
/// ([`super::endpoint_health_check`]).
///
/// Asked BEFORE this service's own store is locked, so KMS is never reached while this
/// service's guard is held.
pub async fn unresolvable_alias(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: Option<&str>,
) -> Option<String> {
    let identifier = identifier.filter(|identifier| !identifier.is_empty())?;
    let named = kms_key_identifier(region, identifier);
    alias_named_by(&named)?;
    let refused = ::service_common::kms_key::key_lookup_refusal(ctx, region, &named).await?;
    Some(unresolved_alias_reason(&refused))
}

/// Why the key `identifier` names cannot encrypt a resource of this service — or `None`
/// when it can, and for every case the module docs record as evidence of nothing.
///
/// `identifier` is the value the REQUEST carried, in any of the four forms the member
/// admits; it is completed to the KMS resource it names ([`kms_key_identifier`]), which is
/// what the lookup resolves and what the refusal names.
///
/// Call it with NO store of this service locked: the KMS guard is taken here and released
/// before it answers.
pub fn non_symmetric_key_violation<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    identifier: &str,
) -> Option<String> {
    let Some(kms) = super::target_encryption::kms_state(engine) else {
        // Visible to an operator: a lookup nothing answered lets the configuration
        // through, so without this line it would be indistinguishable from a key KMS
        // said is a symmetric encryption key.
        ::tracing::warn!(
            "no KMS service is mounted beside EventBridge; a resource's customer managed key is \
             accepted"
        );
        return None;
    };
    let named = kms_key_identifier(region, identifier);
    let store = kms.lock();
    let kms_store::KeyRef::Found(key) = store.resolve(region, &named) else {
        return None;
    };
    // The key's own kind, read where its own handlers wrote it: whether the material KMS
    // holds for it is an AES key used for encryption and decryption, which is the one kind
    // a data key can be generated under.
    (!key.is_symmetric_encryption()).then(|| not_symmetric_reason(&named))
}

#[cfg(test)]
mod tests {
    use super::{not_symmetric_reason, unresolved_alias_reason};
    use ::service_common::kms_key::RefusedKeyLookup;

    /// RULE: a refusal of an identifier whose alias resolves to no key states this service's
    /// parameter clause around KMS's OWN sentence and the facts of the call it came from — so
    /// the resource the message names, and the fault it states of it, are KMS's answer rather
    /// than anything this service worded for it.
    ///
    /// The rows differ along what the rule generalises over: the KMS resource the answer names,
    /// the error class the sentence came under, the status that answer carried and its
    /// identifier.
    #[test]
    fn an_unresolved_alias_is_refused_with_the_answer_kms_gave() {
        // (case, the answer KMS gave, the whole sentence the write is refused with)
        let rows: &[(&str, RefusedKeyLookup, &str)] = &[
            (
                "an alias this account and Region hold none of",
                RefusedKeyLookup {
                    code: "NotFoundException".to_string(),
                    message: "Alias arn:aws:kms:eu-west-2:000000000000:alias/absent is not \
                              found."
                        .to_string(),
                    status: 400,
                    request_id: "11111111-2222-4333-8444-555555555555".to_string(),
                },
                "Parameter Alias arn:aws:kms:eu-west-2:000000000000:alias/absent is not found. \
                 (Service: Kms, Status Code: 400, Request ID: \
                 11111111-2222-4333-8444-555555555555) (SDK Attempt Count: 1) is not valid.",
            ),
            (
                "an alias named by a path segment, answered under another status",
                RefusedKeyLookup {
                    code: "NotFoundException".to_string(),
                    message: "Alias arn:aws:kms:us-east-1:000000000000:alias/team/absent is \
                              not found."
                        .to_string(),
                    status: 404,
                    request_id: "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee".to_string(),
                },
                "Parameter Alias arn:aws:kms:us-east-1:000000000000:alias/team/absent is not \
                 found. (Service: Kms, Status Code: 404, Request ID: \
                 aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee) (SDK Attempt Count: 1) is not valid.",
            ),
            (
                "an alias spelling KMS cannot resolve at all",
                RefusedKeyLookup {
                    code: "InvalidArnException".to_string(),
                    message: "Invalid arn us-east-1".to_string(),
                    status: 400,
                    request_id: "99999999-8888-4777-8666-555555555555".to_string(),
                },
                "Parameter Invalid arn us-east-1 (Service: Kms, Status Code: 400, Request ID: \
                 99999999-8888-4777-8666-555555555555) (SDK Attempt Count: 1) is not valid.",
            ),
        ];
        for (case, refused, expected) in rows {
            let sentence = unresolved_alias_reason(refused);
            assert_eq!(
                sentence, *expected,
                "case {case:?}: expected {expected:?}, got {sentence:?}"
            );
        }
    }

    /// RULE: the missing-alias refusal and the wrong-kind refusal are DISTINCT sentences, so a
    /// caller reading the text can tell an alias it has yet to create from a key it has to
    /// repair.
    #[test]
    fn the_two_verdicts_on_one_member_are_worded_apart() {
        let identifier = "arn:aws:kms:eu-west-2:000000000000:alias/absent";
        let absent = unresolved_alias_reason(&RefusedKeyLookup {
            code: "NotFoundException".to_string(),
            message: format!("Alias {identifier} is not found."),
            status: 400,
            request_id: "11111111-2222-4333-8444-555555555555".to_string(),
        });
        let wrong_kind = not_symmetric_reason(identifier);
        assert_ne!(
            absent, wrong_kind,
            "case \"the two verdicts\": expected distinct sentences, got {absent:?} for both"
        );
        assert!(
            absent.contains("Alias ") && absent.contains(" is not found."),
            "case \"a missing alias\": expected the answer to name the missing alias, got \
             {absent:?}"
        );
        assert!(
            !absent.contains("Reason: Specified KMS Key does not exist."),
            "case \"a missing alias\": expected no key-not-found reason, got {absent:?}"
        );
    }
}
