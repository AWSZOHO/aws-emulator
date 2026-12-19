// SPDX-License-Identifier: CC0-1.0

//! ENCRYPTION AT REST of an application: which key is in force, and whether this service may
//! use the one a request names.
//!
//! An application is encrypted at rest either under the key AWS owns or under a key of the
//! caller's own, which is what `KeyType` states
//! (`smithy_query(query="shape",shape="KeyType")`: `AWS_OWNED_KEY | CUSTOMER_MANAGED_KEY`).
//! Two things follow from that pair, and both live here so a create and an update decide them
//! the same way:
//!
//! * WHICH key the description reports ([`reported_key_id`]). `KeyId` is "the key ARN, key ID,
//!   alias ARN, or alias name of the KMS key used for encryption at rest"
//!   (`ApplicationEncryptionConfigurationDescription$KeyId`) — the key the caller named — so a
//!   configuration in force under the key AWS owns reports no key id at all: there is no key of
//!   the caller's in use to name. A configuration that MOVES back to the AWS owned key
//!   therefore drops the key id it carried rather than keeping it beside the new type.
//!
//! * WHETHER the service may use a key the caller named ([`application_key_use_refusal`]). Encrypting an
//!   application's state under a customer managed key is a KMS operation this service performs
//!   as itself, so what decides it is that key's own KEY POLICY, read for the service principal
//!   this service calls KMS as. A key whose policy grants this service no use of the key is one
//!   the application could never be encrypted under, so the write is refused and nothing is
//!   stored — rather than reporting an application as encrypted under a key no checkpoint could
//!   ever be written with.
//!
//! The lookup and the policy read go to the KMS service mounted in THIS process, the way the
//! framework documents a handler reaching another emulated service
//! ([`smithy_server_runtime::OperationContext::callback`]) and through the tree's one reading
//! of a caller-supplied key identifier ([`::service_common::kms_key`]): no socket is opened, no
//! host name is resolved, and the only caller-supplied value that reaches the client's
//! authority is a Region, read as a Region LABEL first
//! ([`::service_common::arn::region_label`]).
//!
//! An answer that is NOT KMS stating something about the key establishes nothing, so it refuses
//! nothing: an emulator with no KMS mounted beside this service, a key of another account,
//! which is not this emulator's to hold, a fault or a throttle, an answer that could not be
//! read. A refusal here is always grounded in what KMS answered.

use ::service_common::iam_authorization::{self as iam, Decision};
use ::service_common::kms_key::{self, KeyAnswer};

use crate::ops::types::{ApplicationConfiguration, ApplicationConfigurationUpdate};

/// The `KeyType` value for a key of the CALLER's own, spelled as the model declares it
/// (`smithy_query(query="shape",shape="KeyType")`). Its counterpart, the key AWS owns, is
/// [`super::AWS_OWNED_KEY`].
pub const CUSTOMER_MANAGED_KEY: &str = "CUSTOMER_MANAGED_KEY";

/// The key id an encryption description reports beside `key_type`.
///
/// `Some` only for a key the caller owns: `KeyId` names the caller's own KMS key, so under the
/// key AWS owns there is nothing to name and the member is absent — which is why a
/// configuration that reverts to that type reports the type ALONE rather than keeping the
/// customer key it used to carry.
#[must_use]
pub fn reported_key_id(key_type: &str, key_id: Option<&str>) -> Option<String> {
    if key_type == super::AWS_OWNED_KEY {
        return None;
    }
    key_id.map(str::to_string)
}

/// The customer managed key a create's `ApplicationConfiguration` asks the application to be
/// encrypted under, and `None` when it asks for none — because it configured no encryption, or
/// because it chose the key AWS owns, or because it named no key with the type.
#[must_use]
pub fn configured_customer_key(cfg: &ApplicationConfiguration) -> Option<&str> {
    let encryption = cfg.application_encryption_configuration.as_ref()?;
    customer_key(&encryption.key_type, encryption.key_id.as_deref())
}

/// The customer managed key an `ApplicationConfigurationUpdate` moves the application onto, by
/// the same reading as [`configured_customer_key`].
#[must_use]
pub fn updated_customer_key(update: &ApplicationConfigurationUpdate) -> Option<&str> {
    let encryption = update.application_encryption_configuration_update.as_ref()?;
    customer_key(&encryption.key_type_update, encryption.key_id_update.as_deref())
}

/// The key a configuration names as the caller's OWN: the identifier it carries, under the
/// `KeyType` that says the key belongs to the caller. An empty identifier names no key.
fn customer_key<'a>(key_type: &str, key_id: Option<&'a str>) -> Option<&'a str> {
    (key_type == CUSTOMER_MANAGED_KEY)
        .then_some(key_id)
        .flatten()
        .filter(|identifier| !identifier.is_empty())
}

/// How this service refuses a customer managed key it may not encrypt an application under.
///
/// One sentence covers every way the key fails the rule — the key policy grants this service
/// nothing, KMS holds no such key, the key is disabled, the key is pending deletion — because
/// each leaves the service unable to encrypt and the service draws no distinction between them.
/// Its one variable part is the key the request named, quoted, so the caller sees which value
/// to fix.
#[must_use]
pub fn insufficient_key_permissions_message(key: &str) -> String {
    format!(
        "Insufficient permissions to access KMS key, key does not exist, key is disabled or key \
         is pending deletion: \"{key}\""
    )
}

/// `Some(message)` when KMS ANSWERED that `key` is not a key this service can encrypt an
/// application under, and `None` when it is — or when nothing could be read to decide it (see
/// the module docs).
///
/// Awaited with NO guard of this service's store held, and before anything is written, so a
/// refused write leaves the stored configuration and the application's version exactly as they
/// were. `request_region` is the Region the request was signed for, which is where a key named
/// by an id or an alias lives; a key named by an ARN is resolved in the Region that ARN names.
pub async fn application_key_use_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    application_arn: &str,
    key: &str,
) -> Option<String> {
    let described = match kms_key::described_key(ctx, request_region, key).await {
        // KMS holds no key this identifier resolves to: one of the possibilities the sentence
        // states.
        KeyAnswer::Absent => return Some(insufficient_key_permissions_message(key)),
        KeyAnswer::Described(described) => described,
        KeyAnswer::Unknown => return None,
    };
    // A key in a state that admits no cryptographic use — disabled, pending deletion — cannot
    // encrypt anything either, whatever its policy grants.
    if described.state_that_admits_no_use().is_some() {
        return Some(insufficient_key_permissions_message(key));
    }
    // The policy is asked for by the ARN KMS RESOLVED the identifier to: an application's key
    // may be named by an alias ("The key ARN, key ID, alias ARN, or alias name of the KMS key",
    // `ApplicationEncryptionConfiguration$KeyId`) while the read that states a policy takes
    // "the key ID or key ARN of the KMS key" (`GetKeyPolicyRequest$KeyId`), so an alias is
    // judged against the key it stands for rather than against nothing.
    let key_region = ::service_common::arn::region_of(&described.key_arn, KMS_ARN_NAMESPACE)
        .unwrap_or(request_region);
    let policy = key_policy(ctx, key_region, &described.key_arn).await?;
    policy_withholds_the_key(&policy, key_region, &described.key_arn, application_arn)
        .then(|| insufficient_key_permissions_message(key))
}

/// The ARN namespace of a KMS key, which is where the Region a key ARN names is read from.
const KMS_ARN_NAMESPACE: &str = "kms";

/// The service principal this service calls KMS as, in both spellings a key policy may name it
/// by: the global one and the one scoped to the Region the key lives in. A policy granting
/// either names this service, so both are offered to the evaluation.
fn service_principals(region: &str) -> [String; 2] {
    [
        crate::state::SERVICE_PRINCIPAL.to_string(),
        regional_service_principal(region),
    ]
}

/// This service's principal in one Region, which is also the value `kms:ViaService` carries for
/// a KMS request it makes: `<signing name>.<region>.amazonaws.com`.
fn regional_service_principal(region: &str) -> String {
    format!("{}.{region}.amazonaws.com", crate::state::SIGNING_NAME)
}

/// The condition key naming the service making the KMS request.
const VIA_SERVICE_KEY: &str = "kms:ViaService";

/// The condition key naming the account whose credentials the KMS request was made under, and
/// the one naming the account the resource being encrypted belongs to.
const CALLER_ACCOUNT_KEY: &str = "kms:CallerAccount";
const SOURCE_ACCOUNT_KEY: &str = "aws:SourceAccount";

/// The encryption-context key this service passes the ARN of the application whose state is
/// being wrapped in, which is what a key policy confines a key to ONE application with.
const APPLICATION_ENCRYPTION_CONTEXT_KEY: &str = "kms:EncryptionContext:aws:kinesisanalytics:arn";

/// The KMS operations encryption at rest performs with the key: it asks the key for the data
/// keys it wraps an application's state and snapshots under, decrypts them to read that state
/// back, and holds a grant for the application it does that under.
const ENCRYPTION_ACTIONS: &[&str] = &[
    "kms:Decrypt",
    "kms:GenerateDataKey",
    "kms:GenerateDataKeyWithoutPlaintext",
    "kms:CreateGrant",
];

/// Whether `policy` WITHHOLDS the key from this service, which is the only thing a refusal is
/// taken on.
///
/// The key policy is weighed for this service's principals, over the operations encryption at
/// rest performs ([`ENCRYPTION_ACTIONS`]) and with the condition context such a use carries —
/// the service making the call, the account it is made under and for, and the encryption context
/// this service passes the application's ARN in, which is what a key policy scoped to one
/// application is written against. A key policy's `Resource` element is `*`, meaning the key the
/// policy is attached to, so the key's own ARN is what the request names as its resource.
///
/// Withheld when a statement DENIES one of those operations, and when the document admits this
/// service nothing at all: the default key policy names the account root and delegates to that
/// account's identity-based policies, which grants a SERVICE principal nothing, and a policy
/// written for another principal grants it nothing either.
///
/// A statement that DOES name this service but whose clauses this evaluator cannot decide —
/// over a condition key this emulator does not model, or one whose value this use does not
/// carry — withholds nothing: the document admits the service, and refusing on a clause nothing
/// here can weigh would refuse a key AWS serves. That is the same rule every gate of this crate
/// follows, where only what was ANSWERED refuses.
fn policy_withholds_the_key(
    policy: &str,
    region: &str,
    key_arn: &str,
    application_arn: &str,
) -> bool {
    let principals = service_principals(region);
    let account = ::engine::emulator_account_id().to_string();
    let context = [
        (VIA_SERVICE_KEY.to_string(), regional_service_principal(region)),
        (CALLER_ACCOUNT_KEY.to_string(), account.clone()),
        (SOURCE_ACCOUNT_KEY.to_string(), account),
        (
            APPLICATION_ENCRYPTION_CONTEXT_KEY.to_string(),
            application_arn.to_string(),
        ),
    ];
    let published = [
        VIA_SERVICE_KEY,
        CALLER_ACCOUNT_KEY,
        SOURCE_ACCOUNT_KEY,
        APPLICATION_ENCRYPTION_CONTEXT_KEY,
    ];
    let mut granted = false;
    for action in ENCRYPTION_ACTIONS {
        let request = iam::Request::new(action, key_arn, &principals)
            .with_context(&context)
            .with_published_keys(&published);
        match iam::resource_decision(policy, &request) {
            // An explicit deny of an operation encryption at rest performs leaves the service
            // unable to encrypt, whatever else the document allows.
            Decision::Denied => return true,
            Decision::Allowed => granted = true,
            _ => {}
        }
    }
    !granted && !names_this_service(policy, &principals)
}

/// Whether any statement of `policy` names one of `principals` — or every principal — as a
/// principal it is written about. See [`policy_withholds_the_key`] for why that is what a policy
/// granting nothing this evaluator could decide is judged by.
fn names_this_service(policy: &str, principals: &[String]) -> bool {
    ::service_common::iam_policy_principals::policy_principals(policy)
        .iter()
        .any(|named| {
            named == ::service_common::iam_policy_principals::EVERY_PRINCIPAL
                || principals.contains(named)
        })
}

/// The key policy KMS holds for `key_arn`, or `None` when KMS stated none — which establishes
/// nothing about the key and therefore refuses nothing.
async fn key_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    key_arn: &str,
) -> Option<String> {
    let client = kms_key::kms_client(ctx, region)?;
    match client.get_key_policy().key_id(key_arn).send().await {
        Ok(answer) => answer.policy().map(str::to_string),
        Err(error) => {
            // Worth a line to an operator: a deployment with no KMS to ask is one where this
            // gate does not run. The key is rendered in its escaped `Debug` form, so an
            // identifier carrying a newline cannot forge a log line.
            ::tracing::debug!(
                kms_key = ?key_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "KMS stated no key policy for the key this request names, so the key is not \
                 judged against one"
            );
            None
        }
    }
}

#[cfg(test)]
mod tests;
