// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-codaaccess-codaaccess-20261007 service.
//!
//! This service binds ONE operation, `IssueGrantContext`, and models no create, list or
//! delete call — so the access groups, the capability grants and the account's session
//! context mapping it resolves are provisioned OUTSIDE this API. They live here, and the
//! grant contexts the operation issues are recorded here beside them, so every member of a
//! response is read back out of a record rather than written by the handler.
//!
//! The CODA control plane (`service-com-amazonaws-coda-coda-20261007`) is the API that
//! models creating them — `CreateAccessGroup`, `AssociateCapabilityGrant`, `CreateDelegation`
//! and `UpdateSettings` — but every one of its operations is still a scaffold that holds no
//! state, so there is no owner's store to read them from yet. Until there is, this store IS
//! the provisioning, and the records below carry only what resolving a grant context needs.
//!
//! The one write the operation makes is the grant context it mints
//! ("Each call returns a new grant context"), and the one write anything else makes is the
//! expiry the clock already owes an issued context ("an unused grant context expires").

use ::std::collections::hash_map::RandomState;
use ::std::collections::{HashMap, HashSet};
use ::std::fmt;
use ::std::hash::BuildHasher;
use ::std::sync::atomic::{AtomicU64, Ordering};
use ::std::time::{Duration, SystemTime};

/// The `status` a capability grant must carry for a grant context to be issued from it:
/// "The grant must be `ACTIVE` and of type `DELEGATION_AND_ACCESS`"
/// (`IssueGrantContext`'s documentation). The model binds no enum shape for a grant's
/// status, so a record carries it as the string the provisioning side set.
pub const GRANT_STATUS_ACTIVE: &str = "ACTIVE";

/// The grant `type` that admits a grant context, from the same sentence.
pub const GRANT_TYPE_DELEGATION_AND_ACCESS: &str = "DELEGATION_AND_ACCESS";

/// The delegation `status` that admits a grant context: "its delegation must be `ACCEPTED`
/// and not about to expire".
pub const DELEGATION_STATUS_ACCEPTED: &str = "ACCEPTED";

/// The session context keys the account's mapping has to set and resolve for the caller:
/// "The session context mapping of your account must set `Operator` and `OperatorEntity`,
/// and both must resolve for the calling principal; otherwise, the operation fails with
/// `ValidationException`".
pub const REQUIRED_SESSION_CONTEXT_KEYS: [&str; 2] = ["Operator", "OperatorEntity"];

/// How long a session a grant context opens may last: "The session that you obtain lasts up
/// to 1 hour and ends no later than the delegation's `ExpiresAt`" — the operation's own
/// documentation, so this is the modelled cap and not a chosen span.
pub const MAX_SESSION_DURATION: Duration = Duration::from_secs(60 * 60);

/// The name of the access group this account holds pre-provisioned.
///
/// Inside `AccessGroupArn`'s resource pattern (`access-group/[a-z0-9]{1,64}`). The service
/// models no operation that creates an access group, so without a provisioned one no
/// caller could reach the operation's success path at all; it is state, and every member of
/// a response is still read out of the record it provisions.
pub const PROVISIONED_ACCESS_GROUP_NAME: &str = "default";

/// The name of the capability grant provisioned against that access group, inside
/// `CapabilityGrantArn`'s resource pattern (`capability-grant/[a-z0-9]{1,64}`).
pub const PROVISIONED_CAPABILITY_GRANT_NAME: &str = "default";

/// How long the provisioned delegation runs for from the moment this store is created.
///
/// Chosen, and deliberately longer than [`MAX_SESSION_DURATION`], so the session cap is the
/// bound a caller of the provisioned grant observes; a delegation that ends sooner is the
/// other side of `min(now + 1h, delegation.ExpiresAt)` and is provisioned by whoever wants
/// it.
pub const PROVISIONED_DELEGATION_LIFETIME: Duration = Duration::from_secs(12 * 60 * 60);

/// The resource name of the role the provisioned delegation delegates: inside `RoleArn`'s
/// pattern (`role/.+`).
const PROVISIONED_ROLE_RESOURCE: &str = "role/CODADelegatedAccess";

/// The context provider the provisioned delegation asserts through. AWS publishes a trusted
/// context provider under the account segment `aws`, which is what `ContextProviderArn`'s
/// pattern (`^arn:aws[a-z0-9-]*:iam::[a-z0-9]*:contextProvider/[\w+=,.@-]+$`) admits beside
/// a numeric account.
const PROVISIONED_CONTEXT_PROVIDER_ARN: &str = "arn:aws:iam::aws:contextProvider/Coda";

/// What a record redacts a `@sensitive` member as, so formatting a record — in a panic
/// message, in a test failure — cannot carry the assertion it holds.
const REDACTED: &str = "<redacted>";

/// Per-service state for com-amazonaws-codaaccess-codaaccess-20261007. A handler reaches it
/// through [`service_state`].
#[derive(Debug)]
pub struct ComAmazonawsCodaaccessCodaaccess20261007State {
    /// The access groups this account holds, by `AccessGroupArn`.
    pub access_groups: HashMap<String, AccessGroup>,
    /// The capability grants this account holds, by `CapabilityGrantArn`.
    pub grants: HashMap<String, CapabilityGrant>,
    /// The grant contexts the operation has issued and not yet expired, by `RequestId`.
    pub issued: HashMap<String, IssuedGrantContext>,
    /// The account's session context mapping.
    pub session_context_mapping: SessionContextMapping,
}

/// The access group a grant context is issued for: who its resource policy lets call, and
/// which capability grants are associated with it.
#[derive(Debug, Default)]
pub struct AccessGroup {
    /// Its `AccessGroupArn`, which carries the account that holds it.
    pub arn: String,
    /// The principals its resource policy allows: "The access group's resource policy must
    /// allow you".
    pub resource_policy_allows: Vec<String>,
    /// The capability grants associated with it: "the grant must be associated with the
    /// access group".
    pub grant_arns: HashSet<String>,
}

/// A capability grant and the delegation behind it: the role a grant context delegates, the
/// context its provider asserts, and when the delegation ends.
#[derive(Clone)]
pub struct CapabilityGrant {
    /// Its `CapabilityGrantArn`.
    pub arn: String,
    /// The access group it is associated with.
    pub access_group_arn: String,
    /// Its status; only [`GRANT_STATUS_ACTIVE`] admits a grant context.
    pub status: String,
    /// Its type; only [`GRANT_TYPE_DELEGATION_AND_ACCESS`] admits a grant context.
    pub grant_type: String,
    /// Its delegation's status; only [`DELEGATION_STATUS_ACCEPTED`] admits a grant context.
    pub delegation_status: String,
    /// When its delegation ends — the other bound on an issued context's `ExpiresAt`.
    pub delegation_expires_at: SystemTime,
    /// The role a grant context of this grant names in `RoleArn`.
    pub role_arn: String,
    /// The context provider a grant context of this grant names in
    /// `ProvidedContext.ProviderArn`.
    pub provider_arn: String,
    /// The assertion that provider makes, which a grant context carries in
    /// `ProvidedContext.ContextAssertion`. `@sensitive` in the model, hence the hand-written
    /// [`fmt::Debug`] below.
    pub context_assertion: String,
}

/// Redacts the `@sensitive` assertion, so no formatting of a grant — a log line, a panic
/// message — can carry it.
impl fmt::Debug for CapabilityGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CapabilityGrant")
            .field("arn", &self.arn)
            .field("access_group_arn", &self.access_group_arn)
            .field("status", &self.status)
            .field("grant_type", &self.grant_type)
            .field("delegation_status", &self.delegation_status)
            .field("delegation_expires_at", &self.delegation_expires_at)
            .field("role_arn", &self.role_arn)
            .field("provider_arn", &self.provider_arn)
            .field("context_assertion", &REDACTED)
            .finish()
    }
}

/// One grant context the operation issued: what it answered, recorded so it can be looked up
/// and expired.
#[derive(Clone)]
pub struct IssuedGrantContext {
    /// Its `RequestId`, freshly minted for the call that issued it.
    pub request_id: String,
    /// The grant it was issued from.
    pub capability_grant_arn: String,
    /// The access group it was issued for.
    pub access_group_arn: String,
    /// The principal it is valid for: "The grant context is valid only for the calling
    /// principal".
    pub principal: String,
    /// The role it is valid for, from the grant's record.
    pub role_arn: String,
    /// The context provider it asserts through, from the grant's record.
    pub provider_arn: String,
    /// The assertion it carries, from the grant's record; `@sensitive`, hence the
    /// hand-written [`fmt::Debug`] below.
    pub context_assertion: String,
    /// When it expires: `min(issued_at + 1h, delegation.ExpiresAt)`.
    pub expires_at: SystemTime,
}

/// Redacts the `@sensitive` assertion, for the reason [`CapabilityGrant`]'s does.
impl fmt::Debug for IssuedGrantContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IssuedGrantContext")
            .field("request_id", &self.request_id)
            .field("capability_grant_arn", &self.capability_grant_arn)
            .field("access_group_arn", &self.access_group_arn)
            .field("principal", &self.principal)
            .field("role_arn", &self.role_arn)
            .field("provider_arn", &self.provider_arn)
            .field("context_assertion", &REDACTED)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// The account's session context mapping: which principals each session context key resolves
/// for.
#[derive(Debug, Default)]
pub struct SessionContextMapping {
    /// Context key -> the principals the mapping resolves that key for.
    pub resolved_for: HashMap<String, HashSet<String>>,
}

impl SessionContextMapping {
    /// Resolve `key` for `principal`, so a call by that principal gets past the
    /// session-context requirement.
    pub fn resolve_for(&mut self, key: &str, principal: &str) {
        self.resolved_for
            .entry(key.to_string())
            .or_default()
            .insert(principal.to_string());
    }

    /// The first key of [`REQUIRED_SESSION_CONTEXT_KEYS`] this mapping does not set, or sets
    /// but does not resolve for `principal` — the condition the operation answers
    /// `ValidationException` for.
    #[must_use]
    pub fn unresolved_for(&self, principal: &str) -> Option<&'static str> {
        REQUIRED_SESSION_CONTEXT_KEYS.into_iter().find(|key| {
            self.resolved_for
                .get(*key)
                .is_none_or(|principals| !principals.contains(principal))
        })
    }
}

/// Why `IssueGrantContext` would not issue a grant context — one variant per modelled error
/// the operation answers for a resolution failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantContextRefusal {
    /// The access group or the grant does not resolve for this caller: it is not in this
    /// account, does not exist, is not associated, is not `ACTIVE`, is not of type
    /// `DELEGATION_AND_ACCESS`, its delegation is not `ACCEPTED` or has nothing left to
    /// delegate. `AccessDeniedException`.
    AccessDenied,
    /// A required session context key the account's mapping has to set does not resolve for
    /// the calling principal. `ValidationException`.
    SessionContextUnresolved,
}

impl Default for ComAmazonawsCodaaccessCodaaccess20261007State {
    /// The state a fresh emulator holds: one provisioned access group, one capability grant
    /// associated with it, and a session context mapping that resolves both required keys
    /// for the principal this emulator's credential speaks for.
    ///
    /// Provisioned rather than empty because this service models no operation that creates
    /// any of the three, so an empty store would leave `IssueGrantContext` with no success
    /// path a client could reach.
    fn default() -> Self {
        let mut state = Self {
            access_groups: HashMap::new(),
            grants: HashMap::new(),
            issued: HashMap::new(),
            session_context_mapping: SessionContextMapping::default(),
        };
        let principal = ::service_common::caller_principal::ambient_user_arn();
        for key in REQUIRED_SESSION_CONTEXT_KEYS {
            state.session_context_mapping.resolve_for(key, &principal);
        }
        let created_at = SystemTime::now();
        let delegation_expires_at = created_at
            .checked_add(PROVISIONED_DELEGATION_LIFETIME)
            .unwrap_or(created_at);
        state.provision(
            &access_group_arn(PROVISIONED_ACCESS_GROUP_NAME),
            &capability_grant_arn(PROVISIONED_CAPABILITY_GRANT_NAME),
            &principal,
            delegation_expires_at,
        );
        state
    }
}

impl ComAmazonawsCodaaccessCodaaccess20261007State {
    /// Place an access group whose resource policy allows `principal`, and one capability
    /// grant associated with it whose delegation is `ACCEPTED` until
    /// `delegation_expires_at`, into this store; answers the grant so the caller can
    /// provision a different status, type, delegation state or role on it.
    ///
    /// The one way state gets here: the provisioned fixture above and a test that wants a
    /// group or a grant of its own both go through it, so neither can build a record the
    /// other could not. Idempotent in the ARNs: a group or grant already held is answered as
    /// it stands rather than replaced, so provisioning the same pair twice adds nothing — and
    /// naming an already-held grant under a DIFFERENT group leaves the grant pointing at the
    /// group it was provisioned under, which [`Self::resolve`] then refuses.
    pub fn provision(
        &mut self,
        group_arn: &str,
        grant_arn: &str,
        principal: &str,
        delegation_expires_at: SystemTime,
    ) -> &mut CapabilityGrant {
        let group = self
            .access_groups
            .entry(group_arn.to_string())
            .or_insert_with(|| AccessGroup {
                arn: group_arn.to_string(),
                ..AccessGroup::default()
            });
        if !group
            .resource_policy_allows
            .iter()
            .any(|allowed| allowed == principal)
        {
            group.resource_policy_allows.push(principal.to_string());
        }
        group.grant_arns.insert(grant_arn.to_string());
        self.grants
            .entry(grant_arn.to_string())
            .or_insert_with(|| CapabilityGrant {
                arn: grant_arn.to_string(),
                access_group_arn: group_arn.to_string(),
                status: GRANT_STATUS_ACTIVE.to_string(),
                grant_type: GRANT_TYPE_DELEGATION_AND_ACCESS.to_string(),
                delegation_status: DELEGATION_STATUS_ACCEPTED.to_string(),
                delegation_expires_at,
                role_arn: ::engine::emulator_arn("iam", "", PROVISIONED_ROLE_RESOURCE),
                provider_arn: PROVISIONED_CONTEXT_PROVIDER_ARN.to_string(),
                context_assertion: provisioned_context_assertion(grant_arn, principal),
            })
    }

    /// Drop every issued grant context whose `ExpiresAt` has passed: "an unused grant
    /// context expires".
    ///
    /// The expiry the CLOCK owes, materialised on the next call — it was owed at the same
    /// instant whether or not anybody called, so nothing a caller observes depends on having
    /// called.
    pub fn expire_issued(&mut self, now: SystemTime) {
        self.issued.retain(|_, issued| issued.expires_at > now);
    }

    /// Issue a grant context of `capability_grant_arn` for `principal`, recorded under
    /// `request_id`, or say why it is refused.
    ///
    /// Resolution is the operation's own documented order: the access group's resource
    /// policy must allow the caller and the grant must be associated with the access group;
    /// the grant must be `ACTIVE` and of type `DELEGATION_AND_ACCESS`, and its delegation
    /// `ACCEPTED` with time left to delegate; "otherwise, or if the access group or the
    /// grant does not exist or is not in your account, the operation fails with
    /// `AccessDeniedException`"; and only then must the account's session context mapping
    /// resolve, or the call fails with `ValidationException`.
    pub fn issue_grant_context(
        &mut self,
        access_group_arn: &str,
        capability_grant_arn: &str,
        principal: &str,
        now: SystemTime,
        request_id: String,
    ) -> Result<IssuedGrantContext, GrantContextRefusal> {
        self.expire_issued(now);
        let grant = self.resolve(access_group_arn, capability_grant_arn, principal, now)?;
        if self
            .session_context_mapping
            .unresolved_for(principal)
            .is_some()
        {
            return Err(GrantContextRefusal::SessionContextUnresolved);
        }
        // "lasts up to 1 hour and ends no later than the delegation's ExpiresAt".
        let session_ends = now
            .checked_add(MAX_SESSION_DURATION)
            .unwrap_or(grant.delegation_expires_at);
        let issued = IssuedGrantContext {
            request_id,
            capability_grant_arn: grant.arn,
            access_group_arn: access_group_arn.to_string(),
            principal: principal.to_string(),
            role_arn: grant.role_arn,
            provider_arn: grant.provider_arn,
            context_assertion: grant.context_assertion,
            expires_at: session_ends.min(grant.delegation_expires_at),
        };
        self.issued
            .insert(issued.request_id.clone(), issued.clone());
        Ok(issued)
    }

    /// The grant a call resolves to, or [`GrantContextRefusal::AccessDenied`].
    ///
    /// Answers a COPY of the record: the grant context is built from what the grant holds,
    /// and the caller then records the context without the grant staying borrowed.
    fn resolve(
        &self,
        access_group_arn: &str,
        capability_grant_arn: &str,
        principal: &str,
        now: SystemTime,
    ) -> Result<CapabilityGrant, GrantContextRefusal> {
        // "or is not in your account": the ARN patterns admit any account, and this emulator
        // holds exactly one.
        for arn in [access_group_arn, capability_grant_arn] {
            if ::service_common::arn::parse(arn)
                .is_none_or(|parsed| parsed.account != ::engine::emulator_account_id())
            {
                return Err(GrantContextRefusal::AccessDenied);
            }
        }
        let group = self
            .access_groups
            .get(access_group_arn)
            .ok_or(GrantContextRefusal::AccessDenied)?;
        if !group
            .resource_policy_allows
            .iter()
            .any(|allowed| allowed == principal)
        {
            return Err(GrantContextRefusal::AccessDenied);
        }
        if !group.grant_arns.contains(capability_grant_arn) {
            return Err(GrantContextRefusal::AccessDenied);
        }
        let grant = self
            .grants
            .get(capability_grant_arn)
            .ok_or(GrantContextRefusal::AccessDenied)?;
        let admitted = grant.access_group_arn == access_group_arn
            && grant.status == GRANT_STATUS_ACTIVE
            && grant.grant_type == GRANT_TYPE_DELEGATION_AND_ACCESS
            && grant.delegation_status == DELEGATION_STATUS_ACCEPTED
            // "and not about to expire": a delegation with nothing left to delegate has no
            // session to open, which is the only bound the model states — it documents no
            // margin, and a chosen one would refuse delegations the service admits.
            && grant.delegation_expires_at > now;
        if admitted {
            Ok(grant.clone())
        } else {
            Err(GrantContextRefusal::AccessDenied)
        }
    }
}

/// The `AccessGroupArn` of the access group `name` in this emulator's account — a
/// partition-global `coda` ARN, which is what the modelled pattern
/// (`^arn:aws[a-z0-9-]*:coda::[0-9]{12}:access-group/[a-z0-9]{1,64}$`) admits.
#[must_use]
pub fn access_group_arn(name: &str) -> String {
    ::engine::emulator_arn("coda", "", &format!("access-group/{name}"))
}

/// The `CapabilityGrantArn` of the capability grant `name` in this emulator's account.
#[must_use]
pub fn capability_grant_arn(name: &str) -> String {
    ::engine::emulator_arn("coda", "", &format!("capability-grant/{name}"))
}

/// The assertion the provisioned delegation's context provider makes about `principal` for
/// `grant_arn`.
///
/// An opaque handle, rendered as the UUID a provided context's assertion is written as
/// ([`::service_common::uuid_from_random_bytes`] over
/// [`::service_common::stable_uuid_bytes`]) — stable in the grant and the principal it
/// delegates to and in nothing else, so the same delegation asserts one value on every read.
/// It authenticates nothing.
fn provisioned_context_assertion(grant_arn: &str, principal: &str) -> String {
    ::service_common::uuid_from_random_bytes(::service_common::stable_uuid_bytes(&[
        grant_arn, principal,
    ]))
}

/// A fresh `IssueGrantContextRequestId`: "Each call returns a new grant context", so no two
/// calls may answer one id.
///
/// Rendered as a version-4 UUID ([`::service_common::uuid_from_random_bytes`]), whose
/// lowercase hexadecimal and hyphens sit inside the modelled pattern `^[a-z0-9-]{1,64}$`.
#[must_use]
pub fn minted_request_id() -> String {
    ::service_common::uuid_from_random_bytes(minted_bytes())
}

/// Sixteen bytes for an identifier this service mints.
///
/// The standard library is the whole source: `RandomState` seeds its hasher keys from the
/// operating system, so hashing with a FRESH one yields bits that come from that seed, and a
/// process-wide counter is mixed in so two identifiers minted in the same instant differ
/// even if two `RandomState`s ever repeated their keys. Nothing here is derived from a
/// request, and no identifier is reused.
fn minted_bytes() -> [u8; 16] {
    static MINTED: AtomicU64 = AtomicU64::new(0);
    let high = RandomState::new().hash_one(MINTED.fetch_add(1, Ordering::Relaxed));
    let low = RandomState::new().hash_one(MINTED.fetch_add(1, Ordering::Relaxed));
    ((u128::from(high) << 64) | u128::from(low)).to_le_bytes()
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsCodaaccessCodaaccess20261007State>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsCodaaccessCodaaccess20261007State>)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A principal the provisioned fixture does not allow and the mapping does not resolve.
    const STRANGER: &str = "arn:aws:iam::000000000000:user/stranger";

    fn caller() -> String {
        ::service_common::caller_principal::ambient_user_arn()
    }

    /// Every provisioned record is addressed by the ARN the modelled patterns admit, and the
    /// fixture resolves for the principal this emulator speaks for.
    #[test]
    fn the_provisioned_fixture_resolves_for_the_ambient_principal() {
        let mut state = ComAmazonawsCodaaccessCodaaccess20261007State::default();
        let group = access_group_arn(PROVISIONED_ACCESS_GROUP_NAME);
        let grant = capability_grant_arn(PROVISIONED_CAPABILITY_GRANT_NAME);
        let issued = state.issue_grant_context(
            &group,
            &grant,
            &caller(),
            SystemTime::now(),
            minted_request_id(),
        );
        assert!(
            issued.is_ok(),
            "case the provisioned fixture: expected a grant context, got {issued:?}"
        );
    }

    /// The refusal is per PRINCIPAL as well as per resource: a principal the access group's
    /// resource policy does not allow is denied, not validated.
    #[test]
    fn a_principal_the_resource_policy_does_not_allow_is_denied() {
        let mut state = ComAmazonawsCodaaccessCodaaccess20261007State::default();
        let refusal = state.issue_grant_context(
            &access_group_arn(PROVISIONED_ACCESS_GROUP_NAME),
            &capability_grant_arn(PROVISIONED_CAPABILITY_GRANT_NAME),
            STRANGER,
            SystemTime::now(),
            minted_request_id(),
        );
        assert_eq!(
            refusal.err(),
            Some(GrantContextRefusal::AccessDenied),
            "case a principal outside the resource policy: expected AccessDenied, got a grant \
             context"
        );
    }

    /// A refused call records nothing: the issued store only ever holds contexts that were
    /// actually answered.
    #[test]
    fn a_refused_call_issues_nothing() {
        let mut state = ComAmazonawsCodaaccessCodaaccess20261007State::default();
        let _ = state.issue_grant_context(
            &access_group_arn("missing"),
            &capability_grant_arn(PROVISIONED_CAPABILITY_GRANT_NAME),
            &caller(),
            SystemTime::now(),
            minted_request_id(),
        );
        assert!(
            state.issued.is_empty(),
            "case a refused call: expected no issued grant context, got {:?}",
            state.issued
        );
    }

    /// An issued context lives until its own `ExpiresAt` and not past it, whatever else is
    /// in the store.
    #[test]
    fn an_unused_grant_context_expires_at_its_own_expiry() {
        let mut state = ComAmazonawsCodaaccessCodaaccess20261007State::default();
        let now = SystemTime::now();
        let issued = state
            .issue_grant_context(
                &access_group_arn(PROVISIONED_ACCESS_GROUP_NAME),
                &capability_grant_arn(PROVISIONED_CAPABILITY_GRANT_NAME),
                &caller(),
                now,
                minted_request_id(),
            )
            .expect("the provisioned fixture issues a grant context");
        state.expire_issued(issued.expires_at - Duration::from_secs(1));
        assert!(
            state.issued.contains_key(&issued.request_id),
            "case one second before its expiry: expected {:?} to still be issued, got {:?}",
            issued.request_id,
            state.issued
        );
        state.expire_issued(issued.expires_at);
        assert!(
            !state.issued.contains_key(&issued.request_id),
            "case its expiry: expected {:?} to be expired, got {:?}",
            issued.request_id,
            state.issued
        );
    }

    /// Formatting a record that holds the `@sensitive` `ContextAssertion` — a grant, and the
    /// context issued from it — never carries the assertion itself, whichever of them is
    /// formatted.
    #[test]
    fn a_formatted_record_redacts_the_sensitive_assertion() {
        let mut state = ComAmazonawsCodaaccessCodaaccess20261007State::default();
        let group = access_group_arn(PROVISIONED_ACCESS_GROUP_NAME);
        let grant_arn = capability_grant_arn(PROVISIONED_CAPABILITY_GRANT_NAME);
        let issued = state
            .issue_grant_context(
                &group,
                &grant_arn,
                &caller(),
                SystemTime::now(),
                minted_request_id(),
            )
            .expect("the provisioned fixture issues a grant context");
        let assertion = issued.context_assertion.clone();
        assert!(
            !assertion.is_empty(),
            "case the issued assertion: expected the record to carry one, got {assertion:?}"
        );
        for (case, formatted) in [
            ("the issued grant context", format!("{issued:?}")),
            ("the whole store", format!("{state:?}")),
        ] {
            assert!(
                !formatted.contains(&assertion),
                "case {case}: expected the assertion to be redacted, got {formatted}"
            );
            assert!(
                formatted.contains(REDACTED),
                "case {case}: expected the redaction marker, got {formatted}"
            );
        }
    }

    /// Minted ids are unique: "Each call returns a new grant context".
    #[test]
    fn minted_request_ids_do_not_repeat() {
        let minted: HashSet<String> = (0..256).map(|_| minted_request_id()).collect();
        assert_eq!(
            minted.len(),
            256,
            "case 256 minted request ids: expected 256 distinct ids, got {}",
            minted.len()
        );
        for id in &minted {
            assert!(
                (1..=64).contains(&id.len())
                    && id.chars().all(|character| {
                        character.is_ascii_lowercase() || character.is_ascii_digit()
                            || character == '-'
                    }),
                "case the minted id {id:?}: expected the modelled ^[a-z0-9-]{{1,64}}$ form"
            );
        }
    }
}
