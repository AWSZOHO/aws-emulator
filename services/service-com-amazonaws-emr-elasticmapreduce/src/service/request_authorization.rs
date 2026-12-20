// SPDX-License-Identifier: CC0-1.0

//! Whether the IAM policies in force on the CALLER let it act on the clusters a request
//! names — the decision taken ahead of every operation, before any handler reads or writes
//! this service's store.
//!
//! Every request to an AWS service is signed, and the credential it is signed with speaks
//! for a principal: an IAM user's long-term access key, or a temporary session the token
//! service minted for a ROLE. A cluster is a RESOURCE a policy statement can be written
//! about — `arn:aws:elasticmapreduce:<region>:<account>:cluster/<id>`
//! ([`crate::state::cluster_arn`]) — so a request that names a cluster is decided against
//! that cluster, not against the operation name alone: an explicit `Deny` written about one
//! cluster refuses the call, and the call then changes nothing at all.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, and which IAM
//!    identity's documents are in force for it: the token service's OWN resolution of both
//!    ([`sts_store::resolve_request_caller`] and [`sts_store::Caller::identity_policies_arn`],
//!    the readings `sts:GetCallerIdentity` answers from), so the principal a refusal blames
//!    is the one the caller reads back for the credentials it signed with;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    identity, read through the IAM service's OWN accessor (`principal_policies`), where the
//!    collection rule lives — so a document `iam:PutRolePolicy` wrote takes effect on the
//!    next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation
//!    of those documents against `(action, resource, condition context)`, and the SENTENCE a
//!    refusal carries, so nothing of IAM's wording is spelled here.
//!
//! Only the store LOOKUPS live here; neither the collection nor the decision nor the wording
//! does.
//!
//! ## The action, the resources and the condition context
//!
//! The action is `elasticmapreduce:<OperationName>` ([`ACTION_PREFIX`]): `elasticmapreduce`
//! is this service's `arnNamespace` and its `sigv4Name` alike
//! (`smithy_query(query="service_info")`), which is the namespace its actions are published
//! under.
//!
//! The RESOURCES are the clusters the request's own body names ([`named_clusters`]), read off
//! the members this API names a cluster by: `ClusterId`, the legacy surface's `JobFlowId` and
//! its `JobFlowIds` list, and the `ResourceId` of a tagging call, which names a cluster when
//! it carries a cluster's own id prefix (that member also names a Studio). A request that
//! names SEVERAL is decided against each, because a statement written about one cluster is
//! about that cluster alone.
//!
//! A request that names NO cluster addresses no cluster resource, and nothing here is decided
//! for it: the asymmetry is the service's own, since an instance-group id alone leaves the
//! caller's cluster-scoped statements with no cluster to be about.
//!
//! The CONDITION CONTEXT is the global `aws:ResourceTag/<key>` family
//! ([`RESOURCE_TAG_PREFIX`]) — "compares the tag key-value pair that you specify in the policy
//! with the key-value pair attached to the resource" (IAM, global condition context keys) —
//! answered from the tags the addressed cluster HOLDS, the ones `RunJobFlow` and `AddTags`
//! wrote and `DescribeCluster` reports. The family is PUBLISHED only for a cluster this
//! service holds a record of, whose tag set is therefore known in full; for an id it holds
//! none under, a clause over the family stays undecided, which never grants and never weakens
//! a deny.
//!
//! ## What this decides, and what it leaves alone
//!
//! An explicit `Deny` about the request WINS, "whatever any `Allow` says"
//! ([`::service_common::iam_authorization`]), which is the decision taken here: a call a
//! readable document denies is refused with this service's `AccessDeniedException`
//! ([`crate::scaffolded::AccessDeniedException`], HTTP 400) carrying IAM's own sentence for
//! that refusal, and the operation never runs.
//!
//! Whether a call that NO document denies also needs a grant is deliberately not decided
//! here, for the reason every other reading of IAM in this crate gives
//! ([`crate::state::step_catalog_access`]): a policy set this emulator cannot read in full —
//! an AWS-managed policy attached to the principal belongs to AWS rather than to this account
//! — is no evidence about what the principal may do, so a missing grant withholds nothing
//! while a statement that says NO is an answer about this very request.
//!
//! The caller is resolved through the token service's own resolution, which first
//! materialises the session expiries the clock has already made due; that write is owed at
//! the same instant whether or not anybody called, which is why a REPORTING operation of this
//! service is decided here too.

use ::std::time::SystemTime;

use ::serde_json::Value;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::OperationContext;

/// The namespace this service's actions are published under, which is its `arnNamespace` and
/// its SigV4 signing name alike (`smithy_query(query="service_info")`).
pub const ACTION_PREFIX: &str = "elasticmapreduce";

/// The members this API names a cluster by, as the wire spells them: the cluster-plane
/// member, the legacy job-flow surface's singular and plural members, and the resource a
/// tagging call addresses.
const CLUSTER_ID: &str = "ClusterId";
const JOB_FLOW_ID: &str = "JobFlowId";
const JOB_FLOW_IDS: &str = "JobFlowIds";
const RESOURCE_ID: &str = "ResourceId";

/// The global condition-key FAMILY whose values are the tags the addressed resource carries,
/// each member named after the tag key it holds.
const RESOURCE_TAG_PREFIX: &str = "aws:ResourceTag/";

/// [`RESOURCE_TAG_PREFIX`] as the published set of one, for a cluster whose tags are known in
/// full (see the module docs).
const RESOURCE_TAG_KEYS: &[&str] = &[RESOURCE_TAG_PREFIX];

/// How many clusters ONE request is decided against. CHOSEN: a bound on what deciding one
/// request costs, above the clusters a legacy job-flow call names by a wide margin.
const MAX_CLUSTERS_DECIDED: usize = 64;

/// The sentence this service refuses `operation` with when a document in force on the caller
/// explicitly DENIES it on one of the clusters the request names, and `None` when none does.
///
/// The clusters are decided in the order the request names them, so the refusal is about the
/// first one the caller may not act on.
#[must_use]
pub fn explicit_deny_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    operation: &str,
    req: &::aws_smithy_runtime_api::http::Request,
) -> Option<String> {
    let named = named_clusters(req);
    if named.is_empty() {
        return None;
    }
    let caller = caller(engine, ctx);
    // Nothing readable in force on this principal is nothing that can say no.
    if caller.documents.is_empty() {
        return None;
    }
    let documents = iam::prepare_documents(&caller.documents);
    let action = iam::iam_action(ACTION_PREFIX, operation);
    let region = crate::state::request_region(ctx.parts());
    for addressed in addressed_clusters(engine, &region, &named) {
        let request = iam::Request::new(&action, &addressed.resource, &[])
            .with_context(&addressed.context)
            .with_published_keys(addressed.published);
        if iam::identity_decision_prepared(&documents, &request) == Decision::Denied {
            return Some(iam::not_authorized_by_identity_policy(
                &caller.arn,
                &action,
                &addressed.resource,
                iam::IDENTITY_POLICY_EXPLICIT_DENY,
            ));
        }
    }
    None
}

/// A cluster one request names, as the decision needs it: the ARN IAM judges the action
/// against, and the condition keys that cluster answers.
///
/// The context travels with the ARN because every key in it is a fact ABOUT that cluster, so
/// the cluster judged and the values a clause is compared against can never be read from two
/// different clusters.
#[derive(Debug, Clone)]
struct Addressed {
    /// The ARN IAM judges the action against.
    resource: String,
    /// The condition keys this cluster carries values for, as `(key, value)` pairs.
    context: Vec<(String, String)>,
    /// The condition keys the decision answers whether or not a value is carried. See
    /// [`RESOURCE_TAG_KEYS`].
    published: &'static [&'static str],
}

/// The clusters `named` as IAM judges an action on them: the ARN each cluster itself carries
/// and the tags it holds, read from this service's own store, and the ARN the id would have in
/// the Region the request was signed for — with no tags read — for an id this account holds no
/// cluster under.
///
/// ONE read of this service's store for the whole request, taken and given up again before the
/// operation runs, so it changes nothing a later caller sees.
fn addressed_clusters<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    named: &[String],
) -> Vec<Addressed> {
    let held = crate::state::service_state(engine);
    let store = held.as_ref().map(|state| state.lock());
    named
        .iter()
        .map(|cluster_id| {
            match store
                .as_ref()
                .and_then(|store| store.clusters.get(cluster_id))
            {
                Some(cluster) => Addressed {
                    resource: cluster.arn.clone(),
                    context: cluster
                        .tags
                        .iter()
                        .filter_map(|tag| {
                            let key = tag.key.as_deref()?;
                            Some((
                                format!("{RESOURCE_TAG_PREFIX}{key}"),
                                // A tag stored with no value carries the empty one, which
                                // is the value every read of it reports.
                                tag.value.clone().unwrap_or_default(),
                            ))
                        })
                        .collect(),
                    published: RESOURCE_TAG_KEYS,
                },
                None => Addressed {
                    resource: crate::state::cluster_arn(region, cluster_id),
                    context: Vec::new(),
                    published: &[],
                },
            }
        })
        .collect()
}

/// The clusters a request's own body names, in the order it names them and without repeating
/// one it names twice.
///
/// The body is this service's one protocol (`smithy_query(query="service_info")`: awsJson1_1),
/// so a body that is not readable as a JSON object names no cluster this decision can read.
fn named_clusters(req: &::aws_smithy_runtime_api::http::Request) -> Vec<String> {
    let Some(body) = req.body().bytes() else {
        return Vec::new();
    };
    let Ok(document) = ::serde_json::from_slice::<Value>(body) else {
        return Vec::new();
    };
    let mut named: Vec<String> = Vec::new();
    for member in [CLUSTER_ID, JOB_FLOW_ID] {
        if let Some(cluster_id) = document.get(member).and_then(Value::as_str) {
            take(&mut named, cluster_id, false);
        }
    }
    if let Some(cluster_ids) = document.get(JOB_FLOW_IDS).and_then(Value::as_array) {
        for cluster_id in cluster_ids.iter().filter_map(Value::as_str) {
            take(&mut named, cluster_id, false);
        }
    }
    // The resource a tagging call addresses is a cluster or a Studio ("such as a cluster or an
    // Amazon EMR Studio", `AddTags` doc), told apart by the id prefix each resource is minted
    // under ([`crate::state::CLUSTER_ID_PREFIX`]).
    if let Some(resource_id) = document.get(RESOURCE_ID).and_then(Value::as_str) {
        take(&mut named, resource_id, true);
    }
    named
}

/// Keep `cluster_id` as a cluster this request names, unless it is already there or the
/// request has named as many as one request is decided against ([`MAX_CLUSTERS_DECIDED`]).
///
/// A value carrying characters no cluster id is drawn from names no cluster this service could
/// hold ([`crate::state::is_cluster_id_shaped`]), so there is no cluster resource to judge an
/// action on; `prefixed` additionally holds the value to the prefix a cluster id is minted
/// under, for a member that names resources of more than one type.
fn take(named: &mut Vec<String>, cluster_id: &str, prefixed: bool) {
    if cluster_id.is_empty() || !crate::state::is_cluster_id_shaped(cluster_id) {
        return;
    }
    if prefixed && !cluster_id.starts_with(crate::state::CLUSTER_ID_PREFIX) {
        return;
    }
    if named.len() < MAX_CLUSTERS_DECIDED && !named.iter().any(|held| held == cluster_id) {
        named.push(cluster_id.to_string());
    }
}

/// The principal a request speaks for, and the documents the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
}

/// The principal this request speaks for, with the identity-based policies in force on it.
///
/// The IAM guard is taken and given up again around the session registry's rather than held
/// across it, so no request holds the two at once.
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let access_key_id = ::service_common::request_access_key_id(ctx.parts());
    let iam_state = sts_store::iam_state(engine);
    // A LONG-TERM access key speaks for the IAM user that holds it, and a key IAM holds no
    // record of is the account's own published credential — the identity service's own reading
    // of both.
    let long_term = match &iam_state {
        Some(iam) => sts_store::long_term_identity(Some(&iam.lock()), &access_key_id),
        None => sts_store::ambient_identity(),
    };
    let (arn, policies_arn) = match sts_store::service_state(engine) {
        Some(sts) => {
            let resolved = {
                let mut sessions = sts.lock();
                sts_store::resolve_request_caller(
                    &mut sessions,
                    &access_key_id,
                    SystemTime::now(),
                    ctx.credential_store(),
                    long_term,
                )
            };
            match resolved {
                Ok(resolved) => (
                    resolved.identity.arn.clone(),
                    resolved.identity_policies_arn().to_string(),
                ),
                // An expired session credential speaks for nobody, so it carries no document
                // to refuse on — and in the assembled emulator the layer that authenticates a
                // request refuses it before any handler runs. The key it presented is not
                // quoted back: this module echoes no value of the request.
                Err(_) => return Caller::default(),
            }
        }
        // No session registry on this engine: the only identity a request can present is a
        // long-term one.
        None => (long_term.arn.clone(), long_term.arn),
    };
    let mut caller = Caller {
        arn,
        documents: Vec::new(),
    };
    let Some(iam) = &iam_state else {
        return caller;
    };
    if let Some(policies) = iam.lock().principal_policies(&policies_arn) {
        caller.documents = policies.documents;
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One awsJson1_1 request carrying `body`.
    fn request(body: Value) -> ::aws_smithy_runtime_api::http::Request {
        let built = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .body(::aws_smithy_types::body::SdkBody::from(
                ::serde_json::to_vec(&body).expect("the body serializes"),
            ))
            .expect("a well-formed request");
        ::aws_smithy_runtime_api::http::Request::try_from(built)
            .expect("the runtime request builds")
    }

    /// RULE: the clusters a request is decided against are the ones its own body names, under
    /// each member this API names a cluster by — and nothing else.
    #[test]
    fn the_clusters_a_request_names_are_read_off_its_own_body() {
        // (case, body, the cluster ids the request names)
        let rows: Vec<(&str, Value, Vec<&str>)> = vec![
            (
                "the cluster-plane member",
                ::serde_json::json!({"ClusterId": "j-ONE"}),
                vec!["j-ONE"],
            ),
            (
                "the legacy singular member",
                ::serde_json::json!({"JobFlowId": "j-TWO"}),
                vec!["j-TWO"],
            ),
            (
                "the legacy plural member",
                ::serde_json::json!({"JobFlowIds": ["j-ONE", "j-TWO"]}),
                vec!["j-ONE", "j-TWO"],
            ),
            (
                "one cluster named twice",
                ::serde_json::json!({"ClusterId": "j-ONE", "JobFlowIds": ["j-ONE"]}),
                vec!["j-ONE"],
            ),
            (
                "a tagging call addressing a cluster",
                ::serde_json::json!({"ResourceId": "j-THREE"}),
                vec!["j-THREE"],
            ),
            (
                "a tagging call addressing a Studio",
                ::serde_json::json!({"ResourceId": "es-STUDIO"}),
                vec![],
            ),
            (
                "a request naming no cluster at all",
                ::serde_json::json!({"InstanceGroups": [{"InstanceGroupId": "ig-ONE"}]}),
                vec![],
            ),
            (
                "an id no cluster could be minted under",
                ::serde_json::json!({"ClusterId": "arn:aws:elasticmapreduce:::cluster/j-ONE"}),
                vec![],
            ),
            (
                "an empty cluster id",
                ::serde_json::json!({"ClusterId": ""}),
                vec![],
            ),
        ];
        for (case, body, expected) in rows {
            let named = named_clusters(&request(body));
            assert_eq!(
                named,
                expected
                    .iter()
                    .map(|id| (*id).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: the action asked about is `elasticmapreduce:<OperationName>`, so a statement
    /// naming the operation's own action is about the call and one naming another is not.
    #[test]
    fn the_action_is_this_services_namespace_and_the_operation_name() {
        let action = iam::iam_action(ACTION_PREFIX, "ModifyInstanceGroups");
        assert_eq!(
            action, "elasticmapreduce:ModifyInstanceGroups",
            "case the action of ModifyInstanceGroups: got {action:?}"
        );
    }
}
