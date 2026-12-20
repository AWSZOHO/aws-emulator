// SPDX-License-Identifier: CC0-1.0

//! THE HOP: asking the service that OWNS KMS keys whether the key a stack's Replay Session
//! artifacts would be encrypted under is one this service can actually encrypt with.
//!
//! `AgentAccessConfig.KmsKeyArn` does not describe a key — it REFERENCES one: "the customer
//! managed symmetric encryption KMS key that encrypts Replay Session artifacts while
//! WorkSpaces Applications processes them" (`smithy_query(query="doc",
//! shape="AgentAccessConfig", member="KmsKeyArn")`). The member's `@pattern` can say only
//! that a value is SHAPED like a key ARN; whether a key of that ARN can be used is the key
//! service's answer, so it is asked THERE, over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]) the way this service already asks
//! the owner of interface VPC endpoints about an `AccessEndpoints` entry
//! ([`super::access_endpoints_refusal`]).
//!
//! Two facts decide it, and neither belongs to this store:
//!
//! * whether the key's own KEY POLICY lets this service perform `kms:DescribeKey` on the
//!   key when the request arrives THROUGH AppStream — the condition key `kms:ViaService`
//!   names that arrival, so a policy statement that denies the action under this service's
//!   regional endpoint refuses a write even though the same caller's DIRECT `DescribeKey`
//!   succeeds;
//! * whether the key is in the one lifecycle state a cryptographic operation can be
//!   performed under, which `DescribeKey` reports as its `KeyState`.
//!
//! The reference is resolved wherever it is WRITTEN — `CreateStack` and the `UpdateStack`
//! that replaces it — because what the two write is the same reference, and a refusal is
//! taken BEFORE this service's store is touched, so a refused create stores no stack and a
//! refused update leaves the key the stack already holds in place.
//!
//! An answer that is NOT the key service stating the key's own facts — no key service
//! mounted beside this one, a Region that names no Region at all, a key of another account,
//! a key the account holds nothing for, a policy that could not be read — establishes
//! nothing and therefore refuses nothing: "the key cannot be used" and "the owner of keys
//! could not be asked" are two different answers, and only the first is a refusal.
//!
//! WHICH CLASS each refusal falls in is this service's, while the facts are the key
//! service's: a key this service may not describe through its own path is an authorization
//! failure, and a key whose state admits no use is an incorrect combination of parameters
//! — the class `CreateStack` and `UpdateStack` both model for a member whose value the
//! operation cannot act on together with the rest of the request.

/// The IAM action this service performs on the key before it stores the reference —
/// `DescribeKey` is the call that reads the key's facts, so it is the permission a key
/// policy has to admit for the key to be usable at all.
const DESCRIBE_KEY_ACTION: &str = "kms:DescribeKey";

/// The condition key naming the service a KMS request was made THROUGH, whose value is that
/// service's regional endpoint name: the key is reached by AppStream encrypting the Replay
/// Session artifacts, so a key policy scoped by it is written against this service's
/// endpoint.
const VIA_SERVICE_CONDITION_KEY: &str = "kms:ViaService";

/// The one `KeyState` a key must be in for the artifacts to be encrypted under it, as the
/// key service spells that state (`KeyMetadata$KeyState`). Every other state — a key still
/// being created, one whose owner disabled it, one waiting for imported key material, one
/// whose deletion is scheduled — is a key nothing can be encrypted with right now.
const REQUIRED_KEY_STATE: &str = "Enabled";

/// Why the key a stack's agent access configuration names may not be written to that stack.
///
/// Two findings, told apart because this service answers them in different classes (see the
/// module docs); each names the key the request asked for, as the key service RESOLVED it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayKeyRefusal {
    /// The key's own policy does not let this service read the key on the caller's behalf:
    /// a statement denies [`DESCRIBE_KEY_ACTION`] for a request arriving through AppStream.
    DescribeKeyDenied {
        /// The key the request named, as the key service reports its ARN.
        key_arn: String,
    },
    /// The key service holds the key in a state that admits no cryptographic use.
    KeyStateNotUsable {
        /// The key the request named, as the key service reports its ARN.
        key_arn: String,
        /// The `KeyState` the key service reported it in.
        key_state: String,
    },
}

impl ReplayKeyRefusal {
    /// The sentence this refusal states.
    ///
    /// Every variable part comes from the request and from what the key service answered —
    /// the key ARN and the state the key is in — and the rest is fixed for the class.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::DescribeKeyDenied { key_arn } => describe_key_denied_message(key_arn),
            Self::KeyStateNotUsable { key_arn, key_state } => {
                key_state_message(key_arn, key_state)
            }
        }
    }

    /// Whether this finding is a judgement of what the key's policy ADMITS rather than of
    /// the state the key is in — the half an operation answers as an authorization failure.
    #[must_use]
    pub fn is_authorization_failure(&self) -> bool {
        matches!(self, Self::DescribeKeyDenied { .. })
    }
}

/// How this service states a key whose policy withholds [`DESCRIBE_KEY_ACTION`] from its own
/// path to the key: the permission that has to be granted, and the key the request named.
///
/// The variable part is the key ARN, taken from the request's own
/// `AgentAccessConfig.KmsKeyArn` as the key service resolved it; the rest is fixed for the
/// class, which is why no one key or caller is named anywhere else in it.
#[must_use]
pub fn describe_key_denied_message(key_arn: &str) -> String {
    format!(
        "Access denied when calling kms:DescribeKey on KMS key {key_arn}. Verify that the \
         key policy grants the kms:DescribeKey permission for requests made through \
         AppStream 2.0, and try again."
    )
}

/// How it states a key the key service holds in a state that admits no cryptographic use:
/// the key, the state it is in and the state it has to be in.
///
/// Both variable parts are answers rather than inventions — the ARN the request named and
/// the `KeyState` the key service reported — so every unusable state is worded the same way
/// without a case for any one of them.
#[must_use]
pub fn key_state_message(key_arn: &str, key_state: &str) -> String {
    format!(
        "The KMS key {key_arn} is in {key_state} state; it must be in {REQUIRED_KEY_STATE} \
         state."
    )
}

/// Why the key `key_arn` names may not be written to a stack's agent access configuration,
/// or `None` when the key service's answer withholds nothing.
///
/// Called by a write BEFORE it takes this service's store, so no guard is held across the
/// hop, and before any record is written, so a write this refuses leaves the registry
/// exactly as it was. `key_arn` is the value the REQUEST carries: a write that names no key
/// references none and has nothing to resolve.
///
/// The order is the order the facts arrive in on AWS: the key is read with
/// `DescribeKey`, so a policy that denies that permission is what a caller meets FIRST and
/// no state is reported to judge; only a key this service may read is then judged by the
/// state it is in.
pub async fn replay_key_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    key_arn: Option<&str>,
) -> Option<ReplayKeyRefusal> {
    let key_arn = key_arn.filter(|named| !named.is_empty())?;
    // The ONE reading of a caller-supplied key identifier this tree makes
    // ([`::service_common::kms_key::described_key`]): the key is resolved in the Region its
    // own ARN names, and everything that is not the key service stating the key's facts is
    // an answer nothing is refused on.
    let described =
        match ::service_common::kms_key::described_key(ctx, request_region, key_arn).await {
            ::service_common::kms_key::KeyAnswer::Described(described) => described,
            ::service_common::kms_key::KeyAnswer::Absent
            | ::service_common::kms_key::KeyAnswer::Unknown => return None,
        };
    // The ARN a refusal names is the one the key service RESOLVED, which is the key the
    // caller asked for and the resource its own policy is read against.
    let resolved = described.key_arn;
    if describe_key_denied(ctx, request_region, &resolved).await {
        return Some(ReplayKeyRefusal::DescribeKeyDenied { key_arn: resolved });
    }
    // A state the key service reported none of says nothing about the key being unusable.
    let key_state = described.key_state?;
    if key_state == REQUIRED_KEY_STATE {
        return None;
    }
    Some(ReplayKeyRefusal::KeyStateNotUsable {
        key_arn: resolved,
        key_state,
    })
}

/// Whether the key policy of `key_arn` DENIES this service reading the key on the caller's
/// behalf — the decision KMS takes for a request that arrives through another service.
///
/// The document is the key's own, read from the service that holds it, and the decision is
/// [`::service_common::iam_authorization`]'s — the tree's one evaluation of policy documents
/// against `(action, resource, principal)` — so this service and the key service, handed the
/// same document, decide alike. `kms:ViaService` carries this service's regional endpoint
/// ([`via_service`]), which is what scopes a statement to AppStream's path to the key: a
/// statement conditioned on another service's endpoint decides nothing here, and so withholds
/// nothing.
///
/// Only an EXPLICIT deny withholds the write. A principal of the account reaches a key under
/// two authorities — the key policy and, where the policy delegates to the account, that
/// account's own identity-based policies — and only the first is read here, so a document
/// that merely states nothing establishes nothing about what the caller may have this service
/// do. A document that denies it outright decides it whatever else either authority allows.
async fn describe_key_denied(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    key_arn: &str,
) -> bool {
    let region = ::service_common::arn::parse(key_arn)
        .map(|arn| arn.region)
        .filter(|region| !region.is_empty())
        .unwrap_or(request_region);
    let Some(client) = ::service_common::kms_key::kms_client(ctx, region) else {
        return false;
    };
    let policy = match client.get_key_policy().key_id(key_arn).send().await {
        Ok(answered) => answered.policy,
        Err(error) => {
            // At `warn`: a stack whose replay key was never judged against the key's own
            // policy is worth seeing, and this IS why.
            ::tracing::warn!(
                %region,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the key policy of the key a stack's Replay Session artifacts would be \
                 encrypted under could not be read"
            );
            return false;
        }
    };
    let Some(policy) = policy else {
        return false;
    };
    let principals = calling_principals();
    let context = [(
        VIA_SERVICE_CONDITION_KEY.to_string(),
        via_service(request_region),
    )];
    let published = [VIA_SERVICE_CONDITION_KEY];
    let request = ::service_common::iam_authorization::Request::new(
        DESCRIBE_KEY_ACTION,
        key_arn,
        &principals,
    )
    .with_context(&context)
    .with_published_keys(&published);
    ::service_common::iam_authorization::resource_decision(&policy, &request)
        == ::service_common::iam_authorization::Decision::Denied
}

/// Every spelling a key policy may name the principal this request speaks for by: the
/// principal the emulator's own long-term credential belongs to
/// ([`::service_common::caller_principal`], the one definition of it) and the two spellings
/// that stand for its whole ACCOUNT — the account root ARN and the bare account id
/// ([`::service_common::iam_authorization::account_principals`]).
///
/// The account's spellings belong here because a statement that DENIES an account refuses
/// each of that account's principals, which is exactly the statement a key fenced off from
/// one service's path to it carries.
fn calling_principals() -> Vec<String> {
    let caller = ::service_common::caller_principal::ambient_user_arn();
    let mut principals = ::service_common::iam_authorization::account_principals(&caller);
    principals.push(caller);
    principals
}

/// This service's endpoint in `region`, which is the value `kms:ViaService` carries for a
/// use of a key AppStream makes on a caller's behalf: `appstream.<region>.amazonaws.com`.
fn via_service(region: &str) -> String {
    format!("{}.{region}.amazonaws.com", super::ARN_NAMESPACE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence a refusal states names the key the request asked for and, for the
    /// state half, the state the key service reported beside the state it has to be in —
    /// the fixed text being the same for every key and every state.
    ///
    /// The rows differ along what the rule generalises over: WHICH unusable state the key
    /// service reported, and which key ARN the request named.
    #[test]
    fn every_refusal_names_the_key_and_what_has_to_change() {
        let key = |id: &str| format!("arn:aws:kms:us-west-2:000000000000:key/{id}");
        let denied = ReplayKeyRefusal::DescribeKeyDenied {
            key_arn: key("11111111-2222-3333-4444-555555555555"),
        };
        let message = denied.message();
        assert!(
            message.contains("kms:DescribeKey permission")
                && message.contains(&key("11111111-2222-3333-4444-555555555555")),
            "case a key this service may not describe: expected the permission and the key \
             ARN, got {message:?}"
        );
        assert!(
            denied.is_authorization_failure(),
            "case a key this service may not describe: expected an authorization failure, \
             got {denied:?}"
        );

        // The `KeyState` values a customer managed key waits in while no cryptographic
        // operation can be performed under it
        // (`smithy_query(query="shape", shape="KeyState")` of the key service's model).
        for key_state in ["PendingImport", "Disabled", "PendingDeletion", "Creating"] {
            let key_arn = key("mrk-1234abcd12ab34cd56ef1234567890ab");
            let refusal = ReplayKeyRefusal::KeyStateNotUsable {
                key_arn: key_arn.clone(),
                key_state: key_state.to_string(),
            };
            let message = refusal.message();
            assert!(
                message.contains(key_state)
                    && message.contains("Enabled state")
                    && message.contains(&key_arn),
                "case the key is {key_state}: expected that state, the required state and \
                 the key ARN, got {message:?}"
            );
            assert!(
                !refusal.is_authorization_failure(),
                "case the key is {key_state}: expected a judgement of the key's state, got \
                 {refusal:?}"
            );
        }
    }

    /// RULE: the value `kms:ViaService` is decided against is this service's regional
    /// endpoint name, in the Region the request was signed for.
    #[test]
    fn the_via_service_value_names_this_service_in_the_requests_region() {
        for region in ["us-west-2", "eu-central-1", "ap-southeast-4"] {
            let value = via_service(region);
            assert_eq!(
                value,
                format!("appstream.{region}.amazonaws.com"),
                "case {region:?}: expected this service's regional endpoint, got {value:?}"
            );
        }
    }

    /// RULE: a key policy is decided over every spelling that stands for the calling
    /// principal, the account's own among them, because a statement denying the account
    /// refuses each of its principals.
    #[test]
    fn the_decision_is_taken_over_the_accounts_spellings_too() {
        let principals = calling_principals();
        let account = ::engine::emulator_account_id();
        for expected in [
            format!("arn:aws:iam::{account}:root"),
            account.to_string(),
            ::service_common::caller_principal::ambient_user_arn(),
        ] {
            assert!(
                principals.contains(&expected),
                "case {expected:?}: expected it among the spellings, got {principals:?}"
            );
        }
    }
}
