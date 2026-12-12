// SPDX-License-Identifier: CC0-1.0

//! The customer managed key a lifecycle hook's notification TARGET seals what it receives
//! under, and whether the hook's role may have a message sealed under it.
//!
//! # The rule this module implements
//!
//! A target this service publishes to is published to UNDER THE HOOK'S ROLE — "the ARN of the
//! IAM role that allows the Auto Scaling group to publish to the specified notification target.
//! Valid only if the notification target is an Amazon SNS topic or an Amazon SQS queue"
//! (`smithy_query(query="doc",shape="PutLifecycleHookType",member="RoleARN")`) — and a target
//! carrying a customer managed key has everything written to it encrypted under that key, the
//! target's own service performing that encryption by asking KMS for a data key FOR THE WRITER.
//! So such a key is a SECOND authority over the publish, beside the document that admits the
//! publish action itself ([`super::lifecycle_hook_test_notification`]): a key that withholds
//! the data key from the role is a publish that does not happen, however freely that action is
//! granted.
//!
//! The test message is published as part of the call that puts the hook, so the whole call
//! fails when it cannot be published — with `ValidationError` and the publish-failure sentence
//! that names the target and the role, which is the one sentence every failure of that publish
//! is refused with — and no hook is stored.
//!
//! The rule holds for every target the role is carried FOR, so the key is read from the service
//! that owns the target: an Amazon SQS queue's and an Amazon SNS topic's own `KmsMasterKeyId`,
//! asked of that service over the same in-process hop the message itself travels. A target this
//! service notifies by INVOKING it ([`super::lifecycle_hook_invoked_target`]) carries no role
//! for a key to be judged for, and is governed by its own resource policy instead.
//!
//! # The decision is KMS's own
//!
//! What a role may do with a key is decided by [`kms_authorization::authorize_use`] over the key
//! record KMS's own handlers wrote, so `PutKeyPolicy` moves it with nothing else changed and
//! this crate grows no second reading of a key policy. It is taken for the use as it really
//! reaches KMS: THROUGH the service that owns the target (the value of KMS's `kms:ViaService`
//! condition key, which is how a key policy written for an encrypted queue or topic is scoped),
//! AS the role the hook would stand with ([`kms_authorization::role_caller`], the way every
//! service in this tree that uses a key as a role decides it, so the key's own policy, the
//! role's identity-based documents and the grants issued to it on the key are all weighed),
//! under the operations sealing one message performs ([`SEALING_OPERATIONS`]).
//!
//! # Nothing is withheld on a guess
//!
//! The publish is refused only where the authorities really withhold the data key from the role.
//! Every case that shows nothing of the kind withholds nothing, exactly as the publish gate
//! beside this one reads its own non-answers: a target of any other kind, one whose own service
//! did not answer about its attributes, a target on no customer managed key at all, an engine
//! carrying no KMS store to ask, an identifier resolving to no key record this endpoint holds
//! (which is the target service's own subject, and its own refusal of the publish reports it), a
//! key Amazon Web Services manages (whose policy AWS writes for the service that owns the
//! target), and a key no cryptographic operation can use right now — that last being a
//! condition of the key rather than a permission it withholds, which the publish itself then
//! answers for.
//!
//! A role this account's IAM holds NO record of is such a case too, and for the reason the
//! publish gate gives for it: a role named in a hook is routinely provisioned out of band, so
//! its absence from this store is evidence about the store and not about the role — and a key
//! policy that names the account root delegates the decision to documents that cannot be read
//! at all for such a role, so nothing about it can be shown. Whether IAM holds it is asked over
//! the tree's one reading of that ([`::service_common::iam_role::role_is_held_through`]), the
//! route the publish gate beside this one asks about the role over.
//!
//! LOCK ORDER: nothing here takes a lock of this service's store. The role's own documents are
//! read out of IAM's store before KMS's is locked, and the attributes of the target and the
//! answer about the role are asked of their own services before either — so no two stores are
//! ever held at once and nothing awaits while any of them is.

use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_com_amazonaws_kms_trentservice::state::authorization as kms_authorization;

/// The KMS operations sealing ONE published message under a customer managed key performs: the
/// data key the message is encrypted under is generated, and a data key already in use is
/// decrypted to seal another message under it — which is why the permissions AWS documents on
/// the key of a queue or topic that receives messages are `kms:GenerateDataKey*` and
/// `kms:Decrypt`. A refusal of either withholds the message.
///
/// Spelled without KMS's own `kms:` namespace, which is the form
/// [`kms_authorization::RequestedUse`] takes the operation in.
const SEALING_OPERATIONS: &[&str] = &["GenerateDataKey", "Decrypt"];

/// The attribute Amazon SNS reports an encrypted topic's key under: "the ID of an Amazon Web
/// Services managed customer master key (CMK) for Amazon SNS or a custom CMK"
/// (`GetTopicAttributes`). Amazon SQS reports a queue's under the same name, which that
/// service's own SDK carries as a modelled attribute name.
const TOPIC_MASTER_KEY_ATTRIBUTE: &str = "KmsMasterKeyId";

/// The refusal a request whose notification target seals what it receives under a key the
/// hook's role may not use is answered with, or `None` when the publish is one that key admits
/// — and for everything that is not such an answer.
///
/// The sentence is the one every failure of this publish is refused with
/// ([`super::lifecycle_hook_test_notification::unable_to_publish_message`]), because what the
/// caller has to repair is the same configuration: the target, or the role it is published to
/// under.
pub async fn unsealable_target_error<Eng: Send + Sync + 'static, E>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    target_arn: &str,
    role_arn: &str,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    unsealable_target(engine, callback, target_arn, role_arn)
        .await
        .then(|| {
            crate::scaffolded::Scaffolded::validation_error(
                super::lifecycle_hook_test_notification::unable_to_publish_message(
                    target_arn, role_arn,
                ),
            )
        })
}

/// Whether the authorities over the key the target `target_arn` seals its messages under
/// WITHHOLD from the role `role_arn` the operations sealing one message performs, so the test
/// message cannot be published to it at all.
///
/// `false` — withhold nothing — for every case that shows nothing of the kind: see this
/// module's own documentation.
pub async fn unsealable_target<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    target_arn: &str,
    role_arn: &str,
) -> bool {
    let Some(sealed) = sealed_target(callback, target_arn).await else {
        return false;
    };
    // A role this account's IAM holds NO record of is evidence of nothing, for the reason this
    // module's own documentation gives — asked over the tree's ONE reading of whether IAM holds
    // the role an ARN names ([`::service_common::iam_role::role_is_held_through`]), which is the
    // same route the publish gate beside this one puts its question about the role over, so the
    // two cannot read one role differently.
    if !::service_common::iam_role::role_is_held_through(callback, &sealed.region, role_arn).await {
        return false;
    }
    role_may_not_seal(
        engine,
        &sealed.region,
        &sealed.master_key_id,
        sealed.namespace,
        role_arn,
    )
}

/// A notification target that seals what it receives under a customer managed key: where it
/// lives, which key it names, and which service owns it.
#[derive(Debug, Clone)]
struct SealedTarget {
    /// The Region the target is addressed in, read out of its own ARN under the Region grammar
    /// — which is also the endpoint its key is resolved at and reached through.
    region: String,
    /// The target's `KmsMasterKeyId`, in any form KMS accepts: a key id, a key ARN, an alias or
    /// an alias ARN.
    master_key_id: String,
    /// The ARN namespace of the service that owns the target, whose regional endpoint is the
    /// value of KMS's `kms:ViaService` condition key for a use that reaches KMS through it.
    namespace: &'static str,
}

/// The key the target `target_arn` seals its messages under, as the service that OWNS that
/// target reports it — or `None` for every target that seals nothing of this kind and for a
/// target its own service did not answer about.
async fn sealed_target(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    target_arn: &str,
) -> Option<SealedTarget> {
    let namespace = ::service_common::arn::vendor(target_arn)?;
    // The Region ends up in the authority of the endpoint this hop is addressed on, so it is
    // read under the Region grammar of the ARN's own field, exactly as the delivery of the
    // message reads it ([`super::lifecycle_hook_notifications::deliver_one`]).
    let region = ::service_common::arn::region_of(target_arn, namespace)?.to_string();
    let (namespace, master_key_id) =
        if namespace == super::lifecycle_hook_notifications::SQS_PUBLISH.0 {
            (
                super::lifecycle_hook_notifications::SQS_PUBLISH.0,
                queue_master_key(callback, &region, target_arn).await?,
            )
        } else if namespace == super::sns_notifications::SNS_ARN_VENDOR {
            (
                super::sns_notifications::SNS_ARN_VENDOR,
                topic_master_key(callback, &region, target_arn).await?,
            )
        } else {
            return None;
        };
    // An empty value is no key: an empty `KmsMasterKeyId` is how a caller takes a resource off
    // its key, and a target reporting none carries none, so there is nothing to judge.
    let master_key_id = master_key_id.trim().to_string();
    (!master_key_id.is_empty()).then_some(SealedTarget {
        region,
        master_key_id,
        namespace,
    })
}

/// The `KmsMasterKeyId` Amazon SQS reports for the queue `queue_arn` names, or `None` when that
/// service did not answer about the queue at all.
///
/// The queue is addressed through the workspace's one reading of a queue ARN into the url Amazon
/// SQS takes ([`::service_common::sqs_client::queue_url_of_arn`]), which is also what the
/// delivery of the message is addressed by — so the queue whose key is judged is the queue the
/// message would be sent to.
async fn queue_master_key(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    queue_arn: &str,
) -> Option<String> {
    let queue_url = ::service_common::sqs_client::queue_url_of_arn(queue_arn)?;
    let answered = ::service_common::sqs_client::sqs_client_over_callback(callback, region)
        .get_queue_attributes()
        .queue_url(&queue_url)
        .attribute_names(::aws_sdk_sqs::types::QueueAttributeName::KmsMasterKeyId)
        .send()
        .await;
    match answered {
        Ok(reported) => Some(
            reported
                .attributes()
                .and_then(|held| held.get(&::aws_sdk_sqs::types::QueueAttributeName::KmsMasterKeyId))
                .cloned()
                .unwrap_or_default(),
        ),
        Err(error) => {
            unjudged_target(queue_arn, &error);
            None
        }
    }
}

/// The `KmsMasterKeyId` Amazon SNS reports for the topic `topic_arn` names, read for the same
/// reason and in the same way a queue's is.
async fn topic_master_key(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    topic_arn: &str,
) -> Option<String> {
    let answered = super::sns_notifications::sns_client(callback, region)
        .get_topic_attributes()
        .topic_arn(topic_arn)
        .send()
        .await;
    match answered {
        Ok(reported) => Some(
            reported
                .attributes()
                .and_then(|held| held.get(TOPIC_MASTER_KEY_ATTRIBUTE))
                .cloned()
                .unwrap_or_default(),
        ),
        Err(error) => {
            unjudged_target(topic_arn, &error);
            None
        }
    }
}

/// Note that the target's own service did not state its attributes, so no key of that target is
/// judged here and the publish itself answers for it.
///
/// Visible to an operator: a lookup nothing answered lets the publish through, so without this
/// line it would be indistinguishable from a target KMS said the role may publish to. The ARN is
/// rendered in its escaped `Debug` form, so a request naming a target that carries a newline
/// cannot forge a log line.
fn unjudged_target<E: ::std::error::Error + 'static, R: ::std::fmt::Debug>(
    target_arn: &str,
    error: &::aws_smithy_runtime_api::client::result::SdkError<E, R>,
) {
    ::tracing::warn!(
        target = ?target_arn,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        "this notification target's encryption was not judged: nothing answered for its \
         attributes, so the publish answers for its key"
    );
}

/// Whether the authorities in force withhold from the role `role_arn` the operations sealing one
/// message under the key `master_key_id` names at `region`, reached through the service
/// `namespace` names.
///
/// The decision is KMS's own, taken over the key record that service's own handlers wrote; see
/// this module's documentation for what it withholds nothing for.
fn role_may_not_seal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    master_key_id: &str,
    namespace: &str,
    role_arn: &str,
) -> bool {
    let Some(kms) = kms_store::service_state(engine) else {
        // Visible to an operator, for the reason [`unjudged_target`] states it.
        ::tracing::warn!(
            master_key_id,
            "no KMS service is mounted beside Amazon EC2 Auto Scaling; an encrypted \
             notification target's key is accepted"
        );
        return false;
    };
    // The role's own documents are read out of IAM's store BEFORE the KMS store is locked, so no
    // two of those locks are held at once.
    let caller = kms_authorization::role_caller(engine, role_arn);
    let via_service = format!("{namespace}.{region}.amazonaws.com");
    let store = kms.lock();
    let kms_store::KeyRef::Found(key) = store.resolve(region, master_key_id) else {
        return false;
    };
    // An Amazon Web Services managed key's policy is written by AWS for the service that owns
    // the target, so no role needs an authority of its own on one; and a key no cryptographic
    // operation can use right now refuses the publish for its state rather than for a permission
    // it withholds, which the publish itself reports.
    if key.key_manager != kms_store::KEY_MANAGER_CUSTOMER || !key.is_usable() {
        return false;
    }
    SEALING_OPERATIONS.iter().any(|operation| {
        kms_authorization::authorize_use(
            &caller,
            &store,
            region,
            key,
            kms_authorization::RequestedUse::through_service(operation, &via_service),
            // A sealed message carries no encryption context of the publish's own, so a grant
            // constrained to one does not permit this use: the authority it carries is not
            // claimed rather than assumed.
            None,
            None,
        )
        .is_err()
    })
}
