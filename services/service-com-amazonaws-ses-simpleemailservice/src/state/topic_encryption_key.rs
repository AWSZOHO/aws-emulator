// SPDX-License-Identifier: CC0-1.0

//! Whether the KEY an Amazon SNS topic seals its messages under lets Amazon SES publish to that
//! topic — the second half of every pre-flight this service runs before it BINDS a topic it will
//! have to publish to.
//!
//! A topic reporting a `KmsMasterKeyId` ([`KMS_MASTER_KEY_ID_ATTRIBUTE`]) has every message
//! published to it encrypted under that customer managed key as the publish is made, so the KEY's
//! own policy is a second authority over the publish, beside the topic's own access policy: the
//! data key the message is encrypted under is generated, and a data key already in use is
//! decrypted to seal another message under it, which is why the permissions AWS documents on the
//! key of a topic another service publishes to are `kms:GenerateDataKey*` and `kms:Decrypt` for
//! that service's principal ([`SEALING_OPERATIONS`]). A key whose policy withholds either of them
//! seals nothing for Amazon SES, so a topic standing on it is one no bounce, complaint or
//! delivery notification could ever reach — which is why it is refused when the topic is BOUND
//! rather than being accepted and then silently dropping every notification.
//!
//! The key is reached as Amazon SES's own service principal THROUGH Amazon SNS, which is the
//! service that performs the seal, so the request is judged as arriving through that service
//! ([`VIA_SERVICE_KEY`]) and scoped to the resource the publish is made on behalf of
//! ([`super::receipt_destinations::SOURCE_ARN_KEY`]) — the identity whose notifications the topic
//! takes, or the receipt rule whose action publishes to it.
//!
//! The key's facts are KMS's own, read over the one hop this service reaches KMS by
//! ([`super::s3_action_authorization::kms_client`]), and the decision over the document it
//! reports is [`::service_common::iam_authorization`], read for a refusal the way every other
//! destination of this service is ([`super::receipt_destinations::withholds`]): a key policy
//! silent about this principal grants it nothing, because a service principal holds no
//! identity-based policies and the account root statement a key is created with delegates
//! nothing to one, while a statement this evaluation cannot decide withholds nothing.
//!
//! An answer that is NOT KMS stating the key's own facts establishes nothing, so it withholds
//! nothing: an emulator with no KMS mounted beside this one, an identifier naming no key, a key
//! Amazon Web Services manages (whose policy AWS writes for the service that uses the key, so
//! "you don't need to perform any extra steps to give Amazon SES permission to use the key"),
//! and a key no cryptographic operation can use right now at all, which is a different fault
//! from a permission the key withholds.
//!
//! Nothing is cached: a grant added to a key a moment ago decides the next call.

use ::service_common::iam_authorization as iam;

use super::receipt_destinations::{
    withholds, SES_SERVICE_PRINCIPAL, SOURCE_ACCOUNT_KEY, SOURCE_ARN_KEY,
};

/// The topic attribute naming the customer managed key a topic seals its messages under, as
/// `GetTopicAttributes` reports it.
const KMS_MASTER_KEY_ID_ATTRIBUTE: &str = "KmsMasterKeyId";

/// The KMS operations sealing ONE message under a customer managed key performs, each spelled as
/// the IAM action it is, since the key policy is what names them.
const SEALING_OPERATIONS: [&str; 2] = ["kms:GenerateDataKey", "kms:Decrypt"];

/// The condition key naming the service a KMS request was made THROUGH, whose value is that
/// service's regional endpoint name: a notification is sealed as Amazon SNS publishes it, so the
/// key is reached through that service rather than asked of KMS by this one.
const VIA_SERVICE_KEY: &str = "kms:ViaService";

/// The condition key naming the account the KMS request was made under.
const CALLER_ACCOUNT_KEY: &str = "kms:CallerAccount";

/// The ARN namespace of Amazon SNS, which is the name its regional endpoint is built from.
const SNS_ENDPOINT_VENDOR: &str = "sns";

/// Whether the key the topic reporting `attributes` seals its messages under WITHHOLDS the
/// publish Amazon SES would make on behalf of the resource `source_arn` names.
///
/// `attributes` are the topic's own, as Amazon SNS reported them
/// ([`super::receipt_destinations::topic_answer`]); `region` is the Region the request is signed
/// for, which is where the topic lives and therefore the endpoint its key is asked of and reached
/// through.
///
/// `false` wherever nothing KMS stated withholds the publish, so a topic is never refused on a
/// guess: a topic on no customer managed key at all (including one whose `KmsMasterKeyId` is the
/// empty value a caller takes a topic OFF its key with), and every answer that is not KMS stating
/// the key's own facts (see the module docs).
///
/// Call it with this service's store guard RELEASED: the reads reach other services' handlers,
/// which take those services' own locks.
pub(crate) async fn key_withholds_publish(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    attributes: &::std::collections::HashMap<String, String>,
    source_arn: &str,
) -> bool {
    let Some(master_key_id) = attributes
        .get(KMS_MASTER_KEY_ID_ATTRIBUTE)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    else {
        return false;
    };
    let Some((key_arn, policy)) = judged_key(ctx, region, master_key_id).await else {
        return false;
    };
    let principals = [SES_SERVICE_PRINCIPAL.to_string()];
    let context = [
        (
            SOURCE_ACCOUNT_KEY.to_string(),
            ::engine::EMULATOR_ACCOUNT_ID.to_string(),
        ),
        (SOURCE_ARN_KEY.to_string(), source_arn.to_string()),
        (
            VIA_SERVICE_KEY.to_string(),
            format!("{SNS_ENDPOINT_VENDOR}.{region}.amazonaws.com"),
        ),
        (
            CALLER_ACCOUNT_KEY.to_string(),
            ::engine::EMULATOR_ACCOUNT_ID.to_string(),
        ),
    ];
    let published = [
        SOURCE_ACCOUNT_KEY,
        SOURCE_ARN_KEY,
        VIA_SERVICE_KEY,
        CALLER_ACCOUNT_KEY,
    ];
    SEALING_OPERATIONS.iter().any(|action| {
        let request = iam::Request::new(action, &key_arn, &principals)
            .with_context(&context)
            .with_published_keys(&published);
        withholds(&policy, &request)
    })
}

/// What KMS holds for the key `master_key_id` names: the key's own ARN and the key policy
/// attached to it, or `None` when nothing KMS stated decides the seal (see the module docs).
///
/// Two reads, because the decision needs both: WHO manages the key and what state it is in
/// (`DescribeKey`, which is also what resolves an Amazon Web Services managed key from a
/// predefined alias) and the key policy itself (`GetKeyPolicy`). A key policy's `Resource`
/// element is `*`, which means the key the policy is attached to, so the key's own ARN is what
/// the decision names as its resource.
async fn judged_key(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    master_key_id: &str,
) -> Option<(String, String)> {
    let client = super::s3_action_authorization::kms_client(ctx.callback(), region);
    let described = match client.describe_key().key_id(master_key_id).send().await {
        Ok(described) => described,
        Err(failure) => {
            unjudged_key(master_key_id, &failure);
            return None;
        }
    };
    let metadata = described.key_metadata()?;
    // "The manager of the KMS key. KMS keys in your Amazon Web Services account are either
    // customer managed or Amazon Web Services managed" (`KeyMetadata$KeyManager`): the policy of
    // a key Amazon Web Services manages is written by Amazon Web Services for the service that
    // uses the key, so no statement of this account's is asked for. A key that is not ENABLED can
    // take no cryptographic operation at all right now, which is a different fault from a
    // permission the key withholds.
    if metadata.key_manager() != Some(&::aws_sdk_kms::types::KeyManagerType::Customer)
        || metadata.key_state() != Some(&::aws_sdk_kms::types::KeyState::Enabled)
    {
        return None;
    }
    let key_arn = metadata.arn().map(str::to_string)?;
    match client.get_key_policy().key_id(master_key_id).send().await {
        Ok(answer) => answer.policy.map(|policy| (key_arn, policy)),
        Err(failure) => {
            unjudged_key(master_key_id, &failure);
            None
        }
    }
}

/// Note that KMS did not state the key's facts, and so that the key withholds nothing here.
/// Worth a line to an operator, because a deployment with no KMS to ask is one where this half of
/// the pre-flight does not run; the caller's own value is rendered in its escaped `Debug` form, so
/// an identifier carrying a newline cannot forge a log line.
fn unjudged_key<E: ::std::error::Error + 'static, R: ::std::fmt::Debug>(
    master_key_id: &str,
    failure: &::aws_sdk_kms::error::SdkError<E, R>,
) {
    ::tracing::warn!(
        kms_key = ?master_key_id,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(failure),
        "the topic's encryption key could not be read, so its key policy is not judged"
    );
}
