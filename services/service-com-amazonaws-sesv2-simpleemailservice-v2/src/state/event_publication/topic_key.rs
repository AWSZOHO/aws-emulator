// SPDX-License-Identifier: CC0-1.0

//! Whether the KEY an Amazon SNS topic seals its messages under lets this service publish to
//! that topic — the second authority over an SNS event destination's publish, beside the
//! topic's own access policy ([`super`]).
//!
//! A topic reporting a [`KMS_MASTER_KEY_ID_ATTRIBUTE`] has every message published to it
//! encrypted under that key as the publish is made, and Amazon SNS performs that encryption by
//! asking KMS for a data key as the WRITER: the data key one message is sealed under is
//! generated, and a data key already in use is decrypted to seal another message under it,
//! which is why the permissions AWS documents on the key of a topic ANOTHER service publishes
//! to are `kms:GenerateDataKey*` and `kms:Decrypt` for that service's own principal
//! ([`SEALING_OPERATIONS`]). So the RULE every operation that establishes such a destination
//! follows: a key that admits this service's principal ([`super::SES_SERVICE_PRINCIPAL`])
//! neither or only one of those operations seals nothing for it, which makes the topic one no
//! email event could ever reach — and the request that would establish the destination is
//! refused with that operation's modelled input error rather than stored, which is where a
//! client can still act on it.
//!
//! The decision is KMS's OWN ([`kms_authorization::authorize_use`]) over the key record KMS's
//! own handlers wrote, so `PutKeyPolicy` and `CreateGrant` move it with nothing else changed
//! and the services cannot disagree about one key — the same decision Amazon S3 takes before it
//! accepts a notification destination that seals its messages
//! (`service-com-amazonaws-s3-amazons3`'s `state::destination_encryption`) and Amazon SNS takes
//! before it accepts a publish to such a topic. It is taken for the use as it really reaches
//! KMS: THROUGH the service that owns the topic (the value of KMS's `kms:ViaService` condition
//! key, which is how a key policy written for an encrypted topic is scoped), for this service's
//! principal acting on behalf of the configuration set whose events the destination receives
//! (which is what a grant narrowed by `aws:SourceArn` is decided against), under the operations
//! sealing one message performs. Such a caller holds no identity-based policies and naming the
//! account grants it nothing, so the KEY's own policy and the grants on it are the only
//! authorities in force.
//!
//! A key Amazon Web Services MANAGES is the one case the decision needs no policy for: AWS
//! writes that key's policy for the service that owns the key and no caller may change it, so
//! this service's principal can never hold the operations that seal a message under it — a
//! destination topic on such a key is one no event could reach, whatever else is in force.
//! Which keys those are is the reserved alias namespace KMS publishes them under
//! ([`kms_store::is_predefined_aws_alias`]) and the `KeyManager` of the key record itself
//! ([`kms_store::KEY_MANAGER_AWS`]), so a topic standing on one is refused whether or not this
//! endpoint already holds the key.
//!
//! Nothing else is attributed to a key where nothing of the kind can be shown, so a destination
//! is never refused on a guess: a topic on no key at all, an engine carrying no KMS store to
//! ask, and an identifier that resolves to no key record this endpoint holds — WHICH key a
//! topic may name at all is Amazon SNS's own subject, and that service's own refusal of the
//! publish is what reports it.
//!
//! Nothing here is written: the key is resolved as the topic already records it and no alias is
//! materialised, so a destination decided here leaves every later caller seeing exactly what it
//! would have seen. Nothing is cached either: a policy put on the key a moment ago decides the
//! next call.

use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_com_amazonaws_kms_trentservice::state::authorization as kms_authorization;

/// The key the topic reporting `attributes` seals its messages under, as `GetTopicAttributes`
/// reports the attribute — the one value this module is asked about.
pub const KMS_MASTER_KEY_ID_ATTRIBUTE: &str = "KmsMasterKeyId";

/// The KMS operations sealing ONE published message under a customer managed key performs: the
/// data key the message is encrypted under is generated, and a data key already in use is
/// decrypted to seal another message under it.
///
/// Spelled without KMS's own `kms:` namespace, which is the form
/// [`kms_authorization::RequestedUse`] takes the operation in.
const SEALING_OPERATIONS: &[&str] = &["GenerateDataKey", "Decrypt"];

/// Why the key `master_key_id` names — the one the destination's topic seals its messages under
/// — cannot have an email event of the configuration set `source_arn` names sealed under it for
/// this service, or `None` when it can.
///
/// `master_key_id` is the topic's [`KMS_MASTER_KEY_ID_ATTRIBUTE`] in any form KMS accepts: a key
/// id, a key ARN, an alias or an alias ARN. The empty value is no key at all — it is how a
/// caller takes a topic OFF its key — so nothing is read as a key identifier there. `region` is
/// where the topic and its key live, which is also the endpoint the seal reaches KMS through.
///
/// The answer carries KMS's own sentence for the refusal, which is what an operator reading the
/// log sees beside the topic the destination named; what the CALLER is told is this service's
/// own modelled input error ([`key_access_denied`]).
///
/// Call it with no store of this service locked: the KMS guard is taken here and released
/// before it answers.
pub fn key_withholds_publish<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    master_key_id: &str,
    source_arn: &str,
) -> Option<String> {
    let master_key_id = master_key_id.trim();
    if master_key_id.is_empty() {
        return None;
    }
    // A key AWS manages is decided by the identifier alone: the reserved alias namespace names
    // one in every account and Region, and the key behind it carries a policy no caller
    // administers, so no key record has to be held for this to be known.
    if kms_store::alias_named_by(region, master_key_id)
        .is_some_and(|alias| kms_store::is_predefined_aws_alias(&alias))
    {
        return Some(aws_managed_key_refusal(master_key_id));
    }
    let Some(kms) = kms_store::service_state(engine) else {
        // Visible to an operator: a lookup nothing answered lets the destination through, so
        // without this line it would be indistinguishable from a key whose policy KMS said
        // admits the publish.
        ::tracing::warn!(
            master_key_id,
            "no KMS service is mounted beside this one; an encrypted event-destination topic's \
             key is accepted"
        );
        return None;
    };
    let caller =
        kms_authorization::Caller::service_principal(super::SES_SERVICE_PRINCIPAL, source_arn);
    let via_service = format!("{}.{region}.amazonaws.com", super::SNS_ARN_NAMESPACE);
    let store = kms.lock();
    // An identifier that resolves to no key record attributes no condition to a key, so it
    // refuses nothing here (see the module docs).
    let kms_store::KeyRef::Found(key) = store.resolve(region, master_key_id) else {
        return None;
    };
    if key.key_manager == kms_store::KEY_MANAGER_AWS {
        return Some(aws_managed_key_refusal(master_key_id));
    }
    if key.key_manager != kms_store::KEY_MANAGER_CUSTOMER {
        return None;
    }
    // A key no cryptographic operation can use right now seals nothing for anybody, so no event
    // could be published to the topic whatever the key's policy says — KMS's own sentence for
    // that state is the reason.
    if !key.is_usable() {
        return Some(kms_store::invalid_state_message(key));
    }
    // A refusal of either operation withholds the message: a seal that cannot generate the data
    // key and one that cannot decrypt the data key in use both leave the event unpublishable.
    SEALING_OPERATIONS.iter().find_map(|operation| {
        kms_authorization::authorize_use(
            &caller,
            &store,
            region,
            key,
            kms_authorization::RequestedUse::through_service(operation, &via_service),
            // A published event carries no encryption context of its own, so a grant
            // constrained to one does not permit this use: the authority it carries is not
            // claimed rather than assumed.
            None,
            None,
        )
        .err()
    })
}

/// Why no email event can be sealed under the key `master_key_id` names, when that key is one
/// Amazon Web Services manages.
///
/// What an operator reads beside the topic the destination named: the key's policy is AWS's own
/// and grants its use only to the service that owns the key, so the operations that seal a
/// message ([`SEALING_OPERATIONS`]) cannot be held by this service's principal, and no grant on
/// the key can be added to change that.
fn aws_managed_key_refusal(master_key_id: &str) -> String {
    format!(
        "The key {master_key_id} is managed by Amazon Web Services, so {} cannot be granted {} \
         on it",
        super::SES_SERVICE_PRINCIPAL,
        SEALING_OPERATIONS
            .iter()
            .map(|operation| format!("kms:{operation}"))
            .collect::<Vec<_>>()
            .join(" and ")
    )
}

/// How this service words the refusal of a destination whose topic key does not let it seal a
/// published event: the topic the destination named — the only variable part, taken from the
/// request — and the permissions that key's own policy has to grant this service. The topic is
/// named in the angle brackets this service names a resource inside
/// ([`super::publish_denied`]).
pub fn key_access_denied(topic_arn: &str) -> String {
    format!(
        "Access denied to KMS key for SNS topic <{topic_arn}>. Verify the KMS key policy grants \
         Amazon SES the kms:{} and kms:{} permissions.",
        SEALING_OPERATIONS[0], SEALING_OPERATIONS[1]
    )
}
