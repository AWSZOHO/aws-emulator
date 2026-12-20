// SPDX-License-Identifier: CC0-1.0

//! WHO a signed request to this service speaks for, and whether IAM lets that principal
//! perform the action it asks for.
//!
//! Two questions, one resolution, because both are answered from the same thing — the SigV4
//! credential the request presented:
//!
//! 1. **who** — the principal the request's access key id names, read from the SAME place
//!    `sts:GetCallerIdentity` answers from ([`sts_store::resolve_request_caller`]) for a
//!    session credential and from the account's own access-key records for a long-term key
//!    ([`sts_store::long_term_identity`]). That principal is what a token this service mints
//!    speaks for: `IntrospectOAuth2TokenWithIAMResponse$sub` is the subject's ARN and
//!    `$userId` its AWS unique id, so both come off this identity rather than off a value
//!    this service chooses ([`RequestPrincipal::subject`]).
//! 2. **what it may do** — the identity-based policy documents in force on that principal,
//!    the permissions boundary that caps them and the session policies the mint of this very
//!    credential scoped it with, read through the IAM and token services' OWN accessors, so a
//!    policy `iam:PutUserPolicy` wrote takes effect on the next request and this service sees
//!    exactly what IAM's own authorizer sees. The DECISION itself is
//!    [`::service_common::iam_authorization`], the one shared evaluation of those documents
//!    against `(action, resource)`, so this service and every other one handed the same
//!    documents answer alike.
//!
//! Only the store LOOKUPS live here. They stay in this service crate because the IAM service
//! crate depends on `service-common`, so the shared crate cannot read IAM's store without a
//! dependency cycle.
//!
//! The RESOURCE a request is decided against is built by this module from what the request
//! carried ([`service_principal_arn`]) and never resolved out of a store, so the decision is
//! the same whether or not anything exists behind it.
//!
//! ## The two callers the decision cannot refuse
//!
//! * **The account's own published credential.** A request whose access key id neither the
//!   session registry nor the account's key records hold resolves to the ambient identity,
//!   which is not a principal the IAM store holds policies for — the same position AWS
//!   account root credentials are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   is owned by AWS, not by the account, so the IAM store holds no document for it. A
//!   principal with such a policy attached is allowed: this service cannot see what that
//!   document grants, and refusing on evidence it does not have would deny access AWS permits.
//!   An explicit `Deny` in a document that CAN be read still refuses.
//!
//! A session credential past its own expiry speaks for nobody: it carries no document, so
//! every action it asks for is refused.
//!
//! ## What one decision costs, and what it reads
//!
//! The work is bounded by what the account holds for ONE principal and does not grow with the
//! request. Both stores are read through their own accessors over the one shared engine, each
//! guard taken on its own and none held while the other is, and nothing of this service's own
//! store is held while a principal is resolved — which is why a handler resolves it BEFORE it
//! locks its own store. The resolution writes nothing to either store beyond the session
//! expiries the token service's own reader materialises, which the clock already owed.

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use super::{TokenSubject, ARN_SERVICE};

/// What a credential whose session has already expired speaks for: nobody. The key it
/// presented is NOT quoted back — no refusal of this service echoes a credential.
const WITHDRAWN_PRINCIPAL: &str = "an expired session credential";

/// The resource-type segment of the ARN that names an AWS service principal this service
/// mints tokens for: `arn:aws:signin:{region}:{account}:service-principal/{name}`, the
/// resource an action taken on behalf of one named AWS service is authorized against.
const SERVICE_PRINCIPAL_SEGMENT: &str = "service-principal";

/// The ARN of the AWS service principal `service_principal` in `region` — the IAM resource a
/// request naming that service as its audience is decided against.
///
/// Built through the account contract's own ARN builder, so the account segment is the
/// canonical one every other ARN this service mints carries.
pub fn service_principal_arn(region: &str, service_principal: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{SERVICE_PRINCIPAL_SEGMENT}/{service_principal}"),
    )
}

/// The IAM action `operation` is performed under: `signin:<OperationName>`, whose prefix is
/// this service's own ARN namespace ([`ARN_SERVICE`], from
/// `smithy_query(query="service_info")`) — the same string every ARN this service mints
/// carries.
pub fn iam_action(operation: &str) -> String {
    iam::iam_action(ARN_SERVICE, operation)
}

/// The principal a request speaks for, and everything a decision about it is made from.
#[derive(Debug, Clone)]
pub struct RequestPrincipal {
    /// The principal's ARN and AWS unique id, as `sts:GetCallerIdentity` reports them.
    subject: TokenSubject,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on it, when it carries one whose document this
    /// emulator holds.
    boundary: Option<String>,
    /// The session policies the mint of this request's credential scoped it with, as they
    /// read at the instant of this request. Empty for a credential no mint scoped — every
    /// long-term access key — which is a credential capped by nothing.
    scope: sts_store::ScopingPolicies,
    /// Set when nothing identity-based bounds this request: the account's own published
    /// credential, or a principal carrying a grant this emulator cannot read (see the module
    /// docs).
    unbounded: bool,
    /// Set when the credential presented speaks for nobody, so no action it asks for is
    /// allowed.
    withdrawn: bool,
}

impl RequestPrincipal {
    /// Resolve the principal this request presents a credential for.
    ///
    /// Asked with NO guard of this service's own store held, and before the operation reads or
    /// writes anything.
    pub fn of<Eng: Send + Sync + 'static>(
        engine: &Eng,
        ctx: &::smithy_server_runtime::OperationContext<'_>,
    ) -> Self {
        let access_key_id = ::emulator_server::extract_akid(&ctx.parts().headers);
        // WHICH identity a long-term key speaks for is the account's own fact about its access
        // keys, which the token service reads out of the IAM store it shares this engine with.
        let long_term = {
            let iam = sts_store::iam_state(engine);
            let guard = iam.as_ref().map(|iam| iam.lock());
            sts_store::long_term_identity(guard.as_deref(), &access_key_id)
        };
        let resolved = match sts_store::service_state(engine) {
            Some(sessions) => sts_store::resolve_request_caller(
                &mut sessions.lock(),
                &access_key_id,
                SystemTime::now(),
                ctx.credential_store(),
                long_term.clone(),
            )
            .map(|caller| (caller.identity, caller.session_policies)),
            // No session registry on this engine: the only identity a request can present is
            // the one its long-term key resolves to, and no mint scoped it.
            None => Ok((long_term, sts_store::SessionPolicies::default())),
        };
        let (identity, session_policies) = match resolved {
            Ok(resolved) => resolved,
            Err(_expired) => return Self::withdrawn(),
        };
        let mut principal = Self {
            unbounded: identity.arn == sts_store::ambient_identity().arn,
            subject: TokenSubject {
                arn: identity.arn,
                user_id: identity.user_id,
            },
            documents: Vec::new(),
            boundary: None,
            // The inline document the mint passed scopes the credential whether or not an IAM
            // store is there; where there is one, the scope is re-read below so a managed
            // session policy counts at the version in force NOW.
            scope: sts_store::session_scoping_documents(None, &session_policies),
            withdrawn: false,
        };
        let Some(iam) = iam_store::service_state(engine) else {
            return principal;
        };
        let store = iam.lock();
        principal.scope = sts_store::session_scoping_documents(Some(&store), &session_policies);
        // Which IAM identity the principal's policies are held under is read through the
        // tree's shared readings of a principal ARN.
        if let Some(role_name) =
            ::service_common::iam_role::assumed_role_session_role_name(&principal.subject.arn)
        {
            // An assumed-role session's permissions are the ROLE's, and the role is addressed
            // by the ARN the account holds it under — which carries its PATH, where the
            // session ARN does not.
            if let Some(role_arn) = store
                .roles
                .get(&iam_store::name_key(role_name))
                .map(|held| held.arn.clone())
            {
                principal.read_policies_of(&store, &role_arn);
            }
        } else if ::service_common::iam_role::user_name(&principal.subject.arn).is_some() {
            // An IAM user's permissions are its own, under the ARN it was resolved by.
            let user_arn = principal.subject.arn.clone();
            principal.read_policies_of(&store, &user_arn);
        }
        principal
    }

    /// The principal a credential that speaks for nobody presents.
    fn withdrawn() -> Self {
        Self {
            subject: TokenSubject {
                arn: WITHDRAWN_PRINCIPAL.to_string(),
                user_id: String::new(),
            },
            documents: Vec::new(),
            boundary: None,
            scope: sts_store::ScopingPolicies::default(),
            unbounded: false,
            withdrawn: true,
        }
    }

    /// The subject a token minted for this request speaks for: the `sub` and `userId` claims
    /// `IntrospectOAuth2TokenWithIAM` reports for it.
    pub fn subject(&self) -> TokenSubject {
        self.subject.clone()
    }

    /// The principal's ARN, as `sts:GetCallerIdentity` reports it.
    pub fn arn(&self) -> &str {
        &self.subject.arn
    }

    /// Whether IAM allows `action` on `resource` for this principal.
    ///
    /// IAM's order ("Determining whether a request is allowed or denied within an account"):
    /// an explicit `Deny` in a document that CAN be read refuses the request whatever else the
    /// principal carries; otherwise a grant is needed, which a caller this gate does not bound
    /// has by definition (see the module docs); and a grant is capped BOTH by the session
    /// policies the credential was minted with, since "the resulting session's permissions are
    /// the intersection of the role's identity-based policy and the session policies"
    /// (`AssumeRoleRequest$Policy`), AND by the permissions boundary, since "a permissions
    /// boundary sets the maximum permissions that an identity-based policy can grant" (IAM,
    /// permissions boundaries). Each cap takes permissions away and grants none of its own.
    pub fn may(&self, action: &str, resource: &str) -> bool {
        if self.withdrawn {
            return false;
        }
        // An identity-based document states no `Principal` element, so the decision rests on
        // the action and the resource the request addressed.
        let request = iam::Request::new(action, resource, &[]);
        let said = iam::identity_decision(&self.documents, &request);
        if said == Decision::Denied {
            return false;
        }
        let granted = iam::is_allowed(said, Decision::NotStated) || self.unbounded;
        let scoped = self.scope.decision(&request) == Decision::Allowed;
        let capped = match self.boundary.as_ref() {
            Some(boundary) => {
                iam::identity_decision(::std::slice::from_ref(boundary), &request)
                    == Decision::Allowed
            }
            None => true,
        };
        granted && scoped && capped
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's OWN
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            self.unbounded |= !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The audience the recorded grant does NOT name, and the one it does — two AWS service
    /// principals of the form `CreateBearerTokenRequest$resource` documents ("The AWS service
    /// the bearer token is for. Example: "ecr.amazonaws.com"").
    const REQUESTED_AUDIENCE: &str = "ecr.amazonaws.com";
    const OTHER_AUDIENCE: &str = "bedrock.amazonaws.com";

    /// The Region the decisions below are taken in, and another one.
    const REGION: &str = "us-east-1";
    const OTHER_REGION: &str = "eu-west-1";

    /// A principal carrying `documents` and nothing else: an IAM user of the account, which
    /// nothing but its own policies bounds.
    fn principal(documents: &[String]) -> RequestPrincipal {
        RequestPrincipal {
            subject: TokenSubject::ambient(),
            documents: documents.to_vec(),
            boundary: None,
            scope: sts_store::ScopingPolicies::default(),
            unbounded: false,
            withdrawn: false,
        }
    }

    /// One identity-based policy document allowing `actions` on `resources`.
    fn allow(actions: &[&str], resources: &[&str]) -> String {
        ::serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{"Effect": "Allow", "Action": actions, "Resource": resources}],
        })
        .to_string()
    }

    /// RULE: the resource an audience is authorized against is
    /// `arn:aws:signin:{region}:{account}:service-principal/{service principal}` — the account
    /// comes from the account contract and the Region from the request, and the audience is
    /// copied verbatim.
    #[test]
    fn the_audience_resource_is_the_service_principal_arn() {
        for (region, audience) in [
            (REGION, REQUESTED_AUDIENCE),
            (OTHER_REGION, OTHER_AUDIENCE),
            // An audience the issue did not cite, to show nothing is keyed to one name.
            (REGION, "codecatalyst.amazonaws.com"),
        ] {
            let arn = service_principal_arn(region, audience);
            let expected = format!(
                "arn:aws:{ARN_SERVICE}:{region}:{}:{SERVICE_PRINCIPAL_SEGMENT}/{audience}",
                ::engine::emulator_account_id()
            );
            assert_eq!(
                arn, expected,
                "case {region}/{audience}: expected {expected}, got {arn}"
            );
        }
    }

    /// RULE: the action asked about is `signin:<OperationName>`, so a document scoped to this
    /// service's actions decides its operations and nothing outside it.
    #[test]
    fn the_action_asked_about_carries_this_services_prefix() {
        for operation in [
            "CreateBearerToken",
            "CreateOAuth2TokenWithIAM",
            "IntrospectOAuth2TokenWithIAM",
        ] {
            let action = iam_action(operation);
            let expected = format!("{ARN_SERVICE}:{operation}");
            assert_eq!(
                action, expected,
                "case {operation}: expected {expected}, got {action}"
            );
        }
    }

    /// RULE: a request is allowed only where the documents in force on the signing principal
    /// allow that action on THAT audience's service-principal ARN; the audience is what the
    /// decision turns on, so a grant naming another one allows nothing.
    #[test]
    fn a_grant_is_read_for_the_action_and_the_audience_it_names() {
        let requested = service_principal_arn(REGION, REQUESTED_AUDIENCE);
        let other = service_principal_arn(REGION, OTHER_AUDIENCE);
        let action = iam_action("CreateBearerToken");
        // (case, documents, allowed)
        let rows: Vec<(&str, Vec<String>, bool)> = vec![
            ("no document at all", vec![], false),
            (
                "the action on the requested audience",
                vec![allow(&[action.as_str()], &[requested.as_str()])],
                true,
            ),
            (
                "the action on ANOTHER audience only",
                vec![allow(&[action.as_str()], &[other.as_str()])],
                false,
            ),
            (
                "the action on both audiences, the policy widened",
                vec![allow(
                    &[action.as_str()],
                    &[other.as_str(), requested.as_str()],
                )],
                true,
            ),
            (
                "the action on every resource",
                vec![allow(&[action.as_str()], &["*"])],
                true,
            ),
            (
                "the whole namespace on the requested audience",
                vec![allow(&["signin:*"], &[requested.as_str()])],
                true,
            ),
            (
                "another action of this service on the requested audience",
                vec![allow(&["signin:GetSession"], &[requested.as_str()])],
                false,
            ),
            (
                "the action on the same audience in another Region",
                vec![allow(
                    &[action.as_str()],
                    &[service_principal_arn(OTHER_REGION, REQUESTED_AUDIENCE).as_str()],
                )],
                false,
            ),
            (
                "an explicit deny beneath a wildcard allow",
                vec![
                    allow(&["signin:*"], &["*"]),
                    ::serde_json::json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Deny",
                            "Action": action.as_str(),
                            "Resource": requested.as_str(),
                        }],
                    })
                    .to_string(),
                ],
                false,
            ),
        ];
        for (case, documents, expected) in rows {
            let actual = principal(&documents).may(&action, &requested);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected allowed == {expected}, got {actual}"
            );
        }
    }

    /// RULE: the account's own published credential holds no IAM policy, so nothing
    /// identity-based bounds it — while a credential that speaks for nobody is allowed
    /// nothing, whatever it asks for.
    #[test]
    fn an_unbounded_caller_is_allowed_and_a_withdrawn_one_is_not() {
        let action = iam_action("CreateBearerToken");
        let requested = service_principal_arn(REGION, REQUESTED_AUDIENCE);

        let mut account = principal(&[]);
        account.unbounded = true;
        assert!(
            account.may(&action, &requested),
            "case \"the account's own credential\": expected allowed, got refused"
        );

        // An explicit deny still refuses it: no grant overturns one.
        let mut denied = principal(&[::serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{"Effect": "Deny", "Action": "signin:*", "Resource": "*"}],
        })
        .to_string()]);
        denied.unbounded = true;
        assert!(
            !denied.may(&action, &requested),
            "case \"an explicit deny over the account's own credential\": expected refused, \
             got allowed"
        );

        let withdrawn = RequestPrincipal::withdrawn();
        assert!(
            !withdrawn.may(&action, &requested),
            "case \"an expired session credential\": expected refused, got allowed"
        );
        assert_eq!(
            withdrawn.arn(),
            WITHDRAWN_PRINCIPAL,
            "case \"an expired session credential\": expected it to speak for nobody, got {:?}",
            withdrawn.arn()
        );
    }
}
