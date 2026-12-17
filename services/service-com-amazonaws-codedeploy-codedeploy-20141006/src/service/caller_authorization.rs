// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the principal that SIGNED a request perform the action it asked for,
//! on the resource it addressed.
//!
//! Every operation of this API is signed with IAM credentials (`sigv4` is the only auth
//! scheme the model declares, `smithy_query(query="service_info")`), and AWS decides such a
//! call at the IAM layer: a caller whose identity-based policies do not allow the action on
//! the resource the request addresses is told it is not authorized, and the call changes
//! nothing. Which is what makes a least-privilege policy mean anything — a client can only
//! verify the grants its automation needs if the absence of a grant is answered.
//!
//! No error shape of this model carries that refusal (no operation of it lists an access
//! error), because it belongs to the authorization layer in front of the service's own code
//! rather than to any one operation: it is the AWS-common `AccessDeniedException`, answered
//! through this crate's error channel ([`crate::scaffolded::Scaffolded::access_denied`]).
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session the token
//!    service minted that key for ([`sts_store::resolve_caller`], the same record
//!    `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the one the
//!    caller reads back for the credentials it signed with), else the IAM user that owns the
//!    long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_in_force`), where the
//!    collection rule itself lives — so a document `iam:PutRolePolicy` wrote takes effect on
//!    the next request and deleting it lifts the refusal again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation
//!    of those documents against `(action, resource)`, so this service and every other one
//!    handed the same documents decide alike: an explicit `Deny` wins, otherwise an `Allow`
//!    about the request grants it, and with neither the request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the sentence does. They stay
//! in this crate rather than in `service-common` because hoisting them would make every
//! service that depends on that crate link the IAM and token-service crates.
//!
//! ## The action and the resource
//!
//! The action is `<signing name>:<OperationName>` — this service's `arnNamespace`, which is
//! also its `sigv4Name` — read off the request's own resolved identity rather than restated
//! here, so one statement scoped to this service's actions covers every operation of it and
//! nothing outside it.
//!
//! The resource is the ARN of the CodeDeploy resource the request addresses, which the
//! calling operation states: this API names its resources by NAME rather than by ARN, so
//! only the operation knows which record the name it carries stands for.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither the
//!   token service nor IAM holds a record for resolves to the account's own identity, which
//!   is not a principal the IAM store holds policies for — the position AWS account root
//!   credentials are in. Such a request is allowed, and it is what every in-process call
//!   another emulated service makes to this one presents.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the
//!   store DOES hold still caps the grant.
//! * **An engine carrying no token-service or IAM store**, where no session and no role can
//!   exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no principal
//! spelling, so every action it asks for falls to the default deny. (A session the
//! authenticating layer has already refused never reaches a handler at all.)

use ::std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// Why this caller may not perform the operation `operation` on `resource` — the whole
/// sentence a refusal is answered with — or `None` when it may, including every caller this
/// gate does not bound (see the module docs).
///
/// `operation` is the modelled operation's own name
/// ([`::smithy_server_runtime::Operation::NAME`]), which is what names the IAM action, and
/// `resource` the ARN of the resource the request addresses. Nothing is cached, so a
/// statement `iam:PutRolePolicy` wrote refuses the next call and one `iam:DeleteRolePolicy`
/// removed stops refusing it.
///
/// Resolving the caller goes through the token service's own `resolve_caller`, which first
/// materialises the session expiries the clock has already made due; that write is owed at
/// the same instant whether or not anybody called.
pub fn caller_action_denial<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
) -> Option<String> {
    let action = format!("{}:{operation}", ctx.identity().signing_name());
    let caller = caller(engine, ctx);
    let refused = denial(&caller, &action, resource)?;
    // The console the pointer names is the one of the Region this endpoint answered the
    // call in, which is the Region the request was signed for.
    let pointer = pointer_at_the_detail(
        engine,
        &crate::state::request_region(ctx.parts()),
        &caller,
        &action,
        resource,
        refused.explicit_deny,
    )
    .unwrap_or_default();
    Some(format!("{}{pointer}", refused.sentence))
}

/// What this gate decided when it refuses a call: the sentence stating the decision, and
/// whether a statement about the request explicitly denied it — which is what the record
/// filed for that decision reports as the effect it was reached under.
struct Refused {
    /// IAM's own sentence for the refusal.
    sentence: String,
    /// Whether a statement about the request said `Deny`, as against nothing allowing it.
    explicit_deny: bool,
}

/// Why `caller` may not perform `action` on `resource` under the documents in force on it,
/// or `None` when it may — IAM's own evaluation order, read in one place so two questions
/// about one principal cannot be decided differently.
fn denial(caller: &Caller, action: &str, resource: &str) -> Option<Refused> {
    let request = iam::Request::new(action, resource, &caller.principals);
    let documents = iam::prepare_documents(&caller.documents);
    let identity_said = iam::identity_decision_prepared(&documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the call whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a call no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Some(Refused {
            sentence: iam::not_authorized_by_identity_policy(
                &caller.arn,
                action,
                resource,
                iam::IDENTITY_POLICY_EXPLICIT_DENY,
            ),
            explicit_deny: true,
        });
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Some(Refused {
            sentence: iam::not_authorized_by_identity_policy(
                &caller.arn,
                action,
                resource,
                &iam::no_identity_policy_allows(action),
            ),
            explicit_deny: false,
        });
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy
    // can grant" (IAM, permissions boundaries): a grant the boundary does not also allow is
    // not a permission the principal has. The account's own credential carries none.
    let boundary = caller.boundary.as_ref()?;
    let (reason, explicit_deny) =
        match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return None,
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it — and names the policy that boundary IS, which in an account carrying
            // several is the only part of the message identifying which ceiling refused.
            Decision::Denied => (
                match caller.boundary_arn.as_deref() {
                    Some(boundary_arn) => iam::permissions_boundary_explicit_deny(boundary_arn),
                    None => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
                },
                true,
            ),
            Decision::NotStated => (iam::no_permissions_boundary_allows(action), false),
        };
    Some(Refused {
        sentence: iam::not_authorized_by_identity_policy(&caller.arn, action, resource, &reason),
        explicit_deny,
    })
}

/// File the authorization detail of a refusal this gate decided and answer the clause its
/// message CLOSES with, or `None` where there is no store to file it in — an engine this
/// emulator's IAM records cannot be reached through, where no detail exists for a caller to
/// read and the refusal therefore hands out no id for one.
///
/// Nothing of the record or of the clause is this service's own: the record is filed through
/// the IAM service's own seam, into the store the service that SERVES
/// `GetRequestAuthorizationDetails` owns, so the id this message hands out resolves through
/// the operation it names; and the clause is the tree's ONE wording of such a pointer, so
/// this service's refusal reads exactly as the identity service's own does.
fn pointer_at_the_detail<Eng: Send + Sync + 'static>(
    engine: &Eng,
    console_region: &str,
    caller: &Caller,
    action: &str,
    resource: &str,
    explicit_deny: bool,
) -> Option<String> {
    let store = iam_store::service_state(engine)?;
    let authorization_id = {
        let store = store.lock();
        iam_store::authorization::details::record_denial(
            &store,
            &iam_store::authorization::details::DecidedRequest {
                principal: &caller.arn,
                identity: &caller.identity,
                action,
                resource,
                // This gate decides on the action and the resource alone, so it assembled
                // no condition context to record.
                context: &[],
                explicit_deny,
                boundary: caller.boundary_arn.as_deref(),
                // It reads the documents in force on the identity and the ceiling that caps
                // them, and no scope of the credential itself, so the decision it files was
                // made against no session policy.
                session_policies: 0,
            },
        )
    };
    Some(iam::authorization_details_pointer(
        console_region,
        &authorization_id,
    ))
}

/// The principal a request speaks for, and everything a decision about it is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// The IAM identity whose documents were READ: the ROLE behind an assumed-role session,
    /// the user that owns the long-term key a request presented, and the principal itself
    /// for a caller this store holds no documents for.
    identity: String,
    /// Every spelling of the principal: the session ARN the token service reports, and the
    /// ARN of the IAM role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// The ARN of the managed policy that boundary IS, read beside its document so a
    /// refusal the ceiling decided can name the policy a caller has to change.
    boundary_arn: Option<String>,
    /// Set when this request presents the account's own published credential, which holds
    /// no IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no
    /// IAM policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's
    /// own accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        self.identity = identity_arn.to_string();
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's
            // own catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        // The ceiling and the POLICY it is are read in one lookup, through the one
        // definition of "the boundary in force on this identity", so the document the
        // decision is capped by and the ARN a refusal names cannot come from two records.
        match store.permissions_boundary_in_force(identity_arn) {
            Some((boundary_arn, document)) => {
                self.boundary_arn = Some(boundary_arn);
                self.boundary = Some(document);
            }
            None => {
                self.boundary_arn = None;
                self.boundary = None;
            }
        }
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No token store on this engine: the only identity a request can present is the
        // account's own published credential.
        None => Ok(sts_store::ambient_identity()),
    };
    let identity = match identity {
        Ok(identity) => identity,
        // The session credential has expired, so it speaks for nobody (see the module
        // docs). The key id it presented is NOT quoted back.
        Err(_expired) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                identity: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                principals: Vec::new(),
                documents: Vec::new(),
                boundary: None,
                boundary_arn: None,
                account_credential: false,
                unreadable_attachment: false,
            };
        }
    };

    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        identity: identity.arn.clone(),
        arn: identity.arn,
        documents: Vec::new(),
        boundary: None,
        boundary_arn: None,
        unreadable_attachment: false,
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: the token store holds SESSIONS, so its answer for a key it
    // never minted is the account's ambient identity — but IAM's store maps an access key
    // id to the user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a
    // caller through), so a request signed with one speaks for THAT user and is judged on
    // the user's policies. A key the IAM store does not hold either really is the account's
    // own published credential.
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
            caller.identity = user.arn.clone();
            caller.principals = vec![user.arn.clone()];
        }
    }
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed
        // by the ARN the account holds it under — which carries its PATH, where the session
        // ARN does not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            caller.principals.push(held.arn.clone());
            caller.read_policies_of(&store, &held.arn.clone());
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A caller carrying `documents` and nothing else: no boundary, and none of the
    /// positions this gate does not bound.
    fn bounded_caller(documents: &[&str]) -> Caller {
        let arn = format!(
            "arn:aws:sts::{}:assumed-role/hook/validate",
            ::engine::emulator_account_id()
        );
        Caller {
            principals: vec![arn.clone()],
            identity: format!(
                "arn:aws:iam::{}:role/hook",
                ::engine::emulator_account_id()
            ),
            arn,
            documents: documents.iter().map(|document| (*document).to_string()).collect(),
            boundary: None,
            boundary_arn: None,
            account_credential: false,
            unreadable_attachment: false,
        }
    }

    /// A document stating `effect` for `action` on `resource`.
    fn document(effect: &str, action: &str, resource: &str) -> String {
        ::serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{"Effect": effect, "Action": action, "Resource": resource}],
        })
        .to_string()
    }

    /// RULE: the decision is IAM's — an explicit `Deny` refuses whatever else is in force,
    /// an `Allow` about the request grants it, and with neither the request falls to the
    /// default deny — and the sentence names the principal, the action, the resource and
    /// which of IAM's rules refused.
    #[test]
    fn the_decision_and_its_sentence_follow_iams_own_order() {
        let group = "arn:aws:codedeploy:us-east-1:000000000000:deploymentgroup:app/dg";
        let other = "arn:aws:codedeploy:us-east-1:000000000000:deploymentgroup:app/sibling";
        let action = "codedeploy:PutLifecycleEventHookExecutionStatus";
        // Rows differ along what the documents in force state: nothing at all, a grant of
        // the action on the resource addressed, a grant on another resource of the same
        // kind, a grant of another action, a grant through wildcards, and an explicit deny
        // beside a grant.
        let rows: &[(&str, Vec<String>, Option<bool>)] = &[
            ("no document at all", Vec::new(), Some(false)),
            (
                "a grant of the action on the resource",
                vec![document("Allow", action, group)],
                None,
            ),
            (
                "a grant on another group",
                vec![document("Allow", action, other)],
                Some(false),
            ),
            (
                "a grant of another action",
                vec![document("Allow", "codedeploy:GetDeployment", group)],
                Some(false),
            ),
            (
                "a grant through wildcards",
                vec![document("Allow", "codedeploy:*", "*")],
                None,
            ),
            (
                "an explicit deny beside a grant",
                vec![
                    document("Allow", action, group),
                    document("Deny", action, group),
                ],
                Some(true),
            ),
        ];
        for (case, documents, expected) in rows {
            let held: Vec<&str> = documents.iter().map(String::as_str).collect();
            let caller = bounded_caller(&held);
            let refused = denial(&caller, action, group);
            match (expected, &refused) {
                (None, Some(refused)) => panic!(
                    "case {case:?}: expected the call to be allowed, got {:?}",
                    refused.sentence
                ),
                (Some(_), None) => panic!("case {case:?}: expected the call to be refused"),
                (Some(explicit), Some(refused)) => {
                    let reason = if *explicit {
                        iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string()
                    } else {
                        iam::no_identity_policy_allows(action)
                    };
                    assert_eq!(
                        refused.sentence,
                        format!(
                            "User: {} is not authorized to perform: {action} on resource: \
                             {group} {reason}",
                            caller.arn
                        ),
                        "case {case:?}: expected IAM's wording, got {:?}",
                        refused.sentence
                    );
                    assert_eq!(
                        refused.explicit_deny, *explicit,
                        "case {case:?}: expected explicit_deny={explicit}, got {}",
                        refused.explicit_deny
                    );
                }
                (None, None) => {}
            }
        }
    }

    /// RULE: a caller this gate does not bound is allowed whatever its documents state,
    /// unless a document that CAN be read denies the action.
    #[test]
    fn an_unbounded_caller_is_refused_only_by_an_explicit_deny() {
        let group = "arn:aws:codedeploy:us-east-1:000000000000:deploymentgroup:app/dg";
        let action = "codedeploy:PutLifecycleEventHookExecutionStatus";
        // Rows differ along WHY nothing can be shown about the caller's grants.
        for (case, unbounded) in [
            ("the account's own credential", 0usize),
            ("an attachment this emulator cannot read", 1usize),
        ] {
            for (denied, refused_expected) in [(false, false), (true, true)] {
                let documents = if denied {
                    vec![document("Deny", action, group)]
                } else {
                    Vec::new()
                };
                let held: Vec<&str> = documents.iter().map(String::as_str).collect();
                let mut caller = bounded_caller(&held);
                if unbounded == 0 {
                    caller.account_credential = true;
                } else {
                    caller.unreadable_attachment = true;
                }
                let refused = denial(&caller, action, group).is_some();
                assert_eq!(
                    refused, refused_expected,
                    "case {case:?} with an explicit deny={denied}: expected \
                     refused={refused_expected}, got {refused}"
                );
            }
        }
    }
}
