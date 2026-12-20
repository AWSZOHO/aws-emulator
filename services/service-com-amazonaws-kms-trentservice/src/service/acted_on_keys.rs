// SPDX-License-Identifier: CC0-1.0

//! WHICH KMS resources a served call acted on, as this service's audit records name them.
//!
//! # The rule this module implements
//!
//! A CloudTrail record of a call says which resources the call touched, so a reader of the
//! trail can join the record to them: an event's `Resources` names each one by its type and
//! its ARN, which is what a lookup by `ResourceName` or `ResourceType` selects on. For this
//! service those resources are KMS KEYS and the ALIASES that name them, each by its own ARN —
//! never by the identifier the caller happened to use, since one key is reachable by a raw
//! key id, a key ARN, an alias name and an alias ARN, and a record naming one of those four
//! would not join to a record naming another.
//!
//! The same reading answers a second thing. Several of this service's mutating operations
//! answer the caller NOTHING — the model declares their output as `Unit`
//! (`smithy_query(query="digest")`: `CreateAlias`, `DeleteAlias`, `DisableKey`, `EnableKey`,
//! `DisableKeyRotation`, `EnableKeyRotation`, `PutKeyPolicy`, `RetireGrant`, `RevokeGrant`,
//! `TagResource`, `UntagResource`, `UpdateAlias`, `UpdateKeyDescription`,
//! `UpdatePrimaryRegion`) — and for such a call the record is the only place the key it acted
//! on appears: its `responseElements` carries that key's ARN under `keyId`, exactly that one
//! member. So a consumer can tell which key an alias deletion or a key disable touched, which
//! the empty response body cannot say.
//!
//! # Where the keys come from
//!
//! The keys a call acts on are the ones its own parameters NAME, resolved against this
//! service's store the way every handler resolves a key identifier
//! ([`crate::state::ComAmazonawsKmsTrentserviceState::resolve`], which accepts all four
//! forms). The members that carry one are the model's own: the `KeyIdType` members
//! ([`KEY_IDENTIFIER_MEMBERS`]) and `AliasName`, which names a key through the alias it is.
//!
//! A call may act on a key its parameters do not name, and the only code that knows which is
//! the handler that acted on it: the alias an alias deletion removes no longer resolves once
//! the call has run, and a re-encrypt may be handed a ciphertext whose own metadata names the
//! source key ("KMS can get this information from metadata that it adds to the symmetric
//! ciphertext blob" — `smithy_query(query="doc",shape="ReEncrypt")`) instead of a
//! `SourceKeyId`. Such a handler states the keys itself ([`acting_on_keys`]), and that
//! statement is what the record then carries; the slot is cleared at the START of every served
//! call ([`forget_keys_of_any_other_call`]), so one call's keys can never name another's
//! record.

use std::cell::RefCell;

use service_common::management_events::{recorded_member_name, AuditedResource};

/// The resource type an event's `Resources` names a KMS key under — the type CloudTrail
/// reports a key of this service as, and the one every other service's record of a call on a
/// key already uses.
pub const KEY_RESOURCE_TYPE: &str = "AWS::KMS::Key";

/// The resource type an event's `Resources` names a KMS ALIAS under: an alias is a resource
/// of this service in its own right — it has an ARN of its own, and a call on one is
/// permitted on that ARN ("kms:DeleteAlias on the alias",
/// `smithy_query(query="doc",shape="DeleteAlias")`) — so a record of such a call names the
/// alias beside the key it names.
pub const ALIAS_RESOURCE_TYPE: &str = "AWS::KMS::Alias";

/// The member of this model whose value NAMES AN ALIAS as the resource the call acts on
/// (`AliasNameType`, always the `alias/<name>` form): the member the alias operations carry.
///
/// It is read for the alias itself, and read AGAIN among [`KEY_IDENTIFIER_MEMBERS`] for the
/// key that alias resolves to — one member naming two resources, which is exactly what a call
/// on an alias touches.
const ALIAS_MEMBER: &str = "AliasName";

/// The member a record of a call this service answered nothing to names the key under.
///
/// The record spells a modelled member with a lower-case first letter
/// ([`recorded_member_name`]), and this service's own `KeyId` member is spelled `keyId`
/// there, so the one member such a record carries is named exactly as the key member of
/// every other record of this service is.
pub const RECORDED_KEY_MEMBER: &str = "keyId";

/// The members of this model whose value is a KMS KEY IDENTIFIER (`KeyIdType`: a key id, a
/// key ARN, an alias name or an alias ARN), in the order a record prefers them.
///
/// The order is what decides WHICH key a record names when a call names more than one, and
/// it is the order of how directly the member names the key the call ACTS ON: `KeyId` is the
/// key the call is about wherever it occurs; `TargetKeyId` is the key an alias is being
/// pointed at, which is the key a create or an update of that alias acts on; `AliasName`
/// names a key only through the alias, so it answers for the call that carries no key member
/// of its own; and a re-encrypt's two halves name the destination it sealed to before the
/// source it opened.
const KEY_IDENTIFIER_MEMBERS: &[&str] = &[
    "KeyId",
    "TargetKeyId",
    ALIAS_MEMBER,
    "DestinationKeyId",
    "SourceKeyId",
];

thread_local! {
    /// The key ARNs the handler serving this call STATED, for a call acting on a key its
    /// parameters do not name.
    ///
    /// Read once the handler has returned, by the layer that assembles the record — the same
    /// one-poll-apart hand-off the shared recorder's own pending record rests on
    /// (`service_common::audited_operation`): nothing is awaited after the framework sequence
    /// the audited operation delegates to.
    static ACTED_ON_KEYS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// State that this call acted on the keys `arns` names, for a handler that knows a key the
/// request's own parameters do not name.
///
/// Replaces whatever was stated before, so one call states one set. Called with the key ARNs
/// as this service mints them (`Cmk::arn`), which is the form a record names a key in.
pub fn acting_on_keys(arns: Vec<String>) {
    ACTED_ON_KEYS.with(|keys| *keys.borrow_mut() = arns);
}

/// Discard any keys a previous call on this thread stated.
///
/// Called at the START of every call this service serves, beside the same discarding of a
/// request id ([`crate::state::forget_any_unstated_request_id`]), which is what bounds the
/// holding to exactly one served call.
pub fn forget_keys_of_any_other_call() {
    ACTED_ON_KEYS.with(|keys| keys.borrow_mut().clear());
}

/// The keys the handler stated for this call, if it stated any.
fn stated_keys() -> Vec<String> {
    ACTED_ON_KEYS.with(|keys| keys.borrow().clone())
}

/// The ARNs of the KMS keys the call just served acted on: the ones its handler STATED, and
/// otherwise the ones its own parameters name, resolved against this service's store.
///
/// Deduplicated and in [`KEY_IDENTIFIER_MEMBERS`] order, so a re-encrypt between two keys
/// names both and a re-encrypt under one key names it once. An identifier that resolves to
/// no key of this account and Region contributes nothing, rather than a resource built from
/// a value this service does not recognise.
#[must_use]
pub fn keys_this_call_acted_on<Eng: Send + Sync + 'static>(
    engine: &Eng,
    request_parameters: &serde_json::Value,
    region: &str,
) -> Vec<String> {
    let stated = stated_keys();
    if !stated.is_empty() {
        return stated;
    }
    let identifiers: Vec<&str> = KEY_IDENTIFIER_MEMBERS
        .iter()
        .filter_map(|member| {
            request_parameters
                .get(recorded_member_name(member))
                .and_then(serde_json::Value::as_str)
        })
        .filter(|identifier| !identifier.is_empty())
        .collect();
    if identifiers.is_empty() {
        return Vec::new();
    }
    let Some(state) = crate::state::service_state(engine) else {
        return Vec::new();
    };
    let store = state.lock();
    let mut arns: Vec<String> = Vec::new();
    for identifier in identifiers {
        if let crate::state::KeyRef::Found(key) = store.resolve(region, identifier) {
            if !arns.contains(&key.arn) {
                arns.push(key.arn.clone());
            }
        }
    }
    arns
}

/// The resources an event of this service names: the ALIAS the call acts on, when its request
/// names one, and one entry per KEY it acted on.
///
/// The alias comes from the request itself rather than from the store: it is the resource the
/// call was made ON, so a record names it whether the call created it, re-pointed it or
/// removed it — and a call naming an alias this endpoint holds none of still says which alias
/// it was refused for.
#[must_use]
pub fn acted_on_resources<Eng: Send + Sync + 'static>(
    engine: &Eng,
    request_parameters: &serde_json::Value,
    region: &str,
) -> Vec<AuditedResource> {
    let alias = request_parameters
        .get(recorded_member_name(ALIAS_MEMBER))
        .and_then(serde_json::Value::as_str)
        .filter(|alias_name| !alias_name.is_empty())
        .map(|alias_name| {
            AuditedResource::new(
                ALIAS_RESOURCE_TYPE,
                crate::state::alias_arn(region, alias_name),
            )
        });
    alias
        .into_iter()
        .chain(
            keys_this_call_acted_on(engine, request_parameters, region)
                .into_iter()
                .map(|arn| AuditedResource::new(KEY_RESOURCE_TYPE, arn)),
        )
        .collect()
}

/// What a record carries as `responseElements` for a call whose output declares NO member:
/// the ARN of the key it acted on, under [`RECORDED_KEY_MEMBER`] and nothing else.
///
/// `answered` is what the call answered, as the shared recorder rendered it: `Some` of a
/// document with no members for a mutating call whose output is `Unit`, `Some` of a document
/// with members for every other served mutating call, and `None` for a read and for a call
/// that failed. Only the first of those is this rule's: a call that answered data records
/// that data, and a call that answered nothing at all — because it failed, or because it only
/// reported state — records no response elements, which the shared rendering already does for
/// a `None`.
///
/// A call whose output is empty and that acted on NO key this service can place (a grant
/// retired by its token alone, which names no key) records nothing either: the member names
/// the key the call acted on, so it is written only where there is one.
#[must_use]
pub fn answered_key_of_an_empty_answer<Eng: Send + Sync + 'static>(
    engine: &Eng,
    answered: Option<serde_json::Value>,
    request_parameters: &serde_json::Value,
    region: &str,
) -> Option<serde_json::Value> {
    let answered = answered?;
    if !answered.as_object().is_some_and(serde_json::Map::is_empty) {
        return Some(answered);
    }
    let arn = keys_this_call_acted_on(engine, request_parameters, region)
        .into_iter()
        .next()?;
    Some(serde_json::json!({ RECORDED_KEY_MEMBER: arn }))
}
