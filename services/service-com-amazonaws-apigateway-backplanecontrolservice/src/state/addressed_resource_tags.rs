// SPDX-License-Identifier: CC0-1.0

//! The TAGS the resource a control-plane request addresses holds — what
//! `aws:ResourceTag/<key>` answers for that request.
//!
//! "Use the `aws:ResourceTag/<key>` condition key to allow (or deny) access based on the tags
//! attached to a resource" (IAM User Guide, *Controlling access to AWS resources using tags*):
//! a request whose caller carries a grant scoped by that key is decided against the tags of
//! the resource IT ADDRESSED, so the authorization gate
//! ([`crate::service::control_plane_authorization`]) has to answer the key before it can take
//! the decision — and a grant it cannot answer the key for grants nothing, which is what makes
//! such a call refused however the resource is tagged.
//!
//! WHICH resource that is comes from the request's own PATH, which is the resource portion of
//! the ARN the decision is taken over: this control plane's actions are the HTTP methods of
//! its REST API, taken on `arn:aws:apigateway:{region}::{request path}`. Not every such path
//! names a resource API Gateway TAGS — an api's resources, methods, integrations and
//! deployments carry no tag collection of their own, and neither does a usage plan's key — so
//! the tags a path answers with are those of the NEAREST ENCLOSING resource this service holds
//! a tag collection for ([`super::TaggedResource`]): a request about an api's resources is
//! decided against the api's tags, and one about a usage plan's keys against the plan's. That
//! is what AWS publishes as the tag INHERITANCE of API Gateway's sub-resources, and it falls
//! out of the one reading of a path this service already has
//! ([`super::tagged_resource_at_path`]) rather than from a list of path shapes written here.
//!
//! A resource that is held and carries NO tag answers the family with no value, which is a
//! different answer from a path naming no held resource at all: the first says the request
//! carried no value for a key this service models, and the second that the tags are unknown —
//! so a clause over a key the resource does not carry decides for the first and stays
//! undecided for the second, which is the fail-closed reading an unmodelled key gets
//! (`::service_common::iam_authorization`).
//!
//! A READ of this service's own store, taken and released before the operation runs: it
//! changes nothing a later caller sees.

/// The global condition-key FAMILY the tags of the addressed resource are answered under:
/// "`aws:ResourceTag/tag-key` — works with string operators" (AWS General Reference, *Global
/// condition context keys*), one key per tag the resource holds.
pub const RESOURCE_TAG_KEY_PREFIX: &str = "aws:ResourceTag/";

/// The condition context the tags of the resource `request_path` addresses answer: one
/// `aws:ResourceTag/<key>` entry per tag held by the nearest enclosing resource this service
/// tags (see the [module docs](self)).
///
/// `None` where the path names no resource this service holds a tag collection for, which is
/// the answer "the tags of this resource are not known here" rather than "it carries none".
#[must_use]
pub fn addressed_resource_tag_conditions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    request_path: &str,
) -> Option<Vec<(String, String)>> {
    let held = addressed_resource_tags(engine, request_path)?;
    Some(
        held.into_iter()
            .map(|(key, value)| (format!("{RESOURCE_TAG_KEY_PREFIX}{key}"), value))
            .collect(),
    )
}

/// The tag collection the resource `request_path` addresses holds, as `(key, value)` pairs —
/// the collection `GetTags` reports for that resource, or for the nearest enclosing one this
/// service tags.
///
/// `None` for a path no held resource of this service answers to.
#[must_use]
pub fn addressed_resource_tags<Eng: Send + Sync + 'static>(
    engine: &Eng,
    request_path: &str,
) -> Option<Vec<(String, String)>> {
    let state = super::service_state(engine)?;
    let store = state.lock();
    // From the ROOT of the path outwards, keeping the LONGEST prefix that names a resource this
    // service holds: that resource is the one the request is about, so a sub-resource is decided
    // against its own tags where it has them and against its parent's where it has none of its
    // own. One pass, over a prefix that grows a segment at a time, so what the walk costs is the
    // length of the path the request carried.
    let mut prefix = String::with_capacity(request_path.len());
    let mut answered = None;
    for segment in request_path.split('/').filter(|segment| !segment.is_empty()) {
        prefix.push('/');
        prefix.push_str(segment);
        let Some(resource) = super::tagged_resource_at_path(&prefix) else {
            continue;
        };
        if let Ok(held) = store.tags_of(&resource) {
            answered = Some(
                held.iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
            );
        }
    }
    answered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{RestApiEntry, StageEntry, UsagePlanEntry};
    use ::std::collections::BTreeMap;

    /// The api, the stage, the usage plan and the tags every row below is about.
    const API: &str = "api00000001";
    const STAGE: &str = "prod";
    const PLAN: &str = "plan000001";

    /// One tag collection, as the store holds one.
    fn tags(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// An engine holding one tagged api with one tagged stage and one tagged usage plan,
    /// written straight into this service's own store.
    fn engine_with_records() -> ::engine::InMemoryEngine {
        let engine = ::engine::InMemoryEngine::new();
        let state = crate::state::service_state(&engine).expect("this service's store");
        let mut store = state.lock();
        store.rest_apis.insert(
            API.to_string(),
            RestApiEntry {
                id: API.to_string(),
                tags: tags(&[("team", "payments")]),
                stages: BTreeMap::from([(
                    STAGE.to_string(),
                    StageEntry {
                        stage_name: STAGE.to_string(),
                        tags: tags(&[("tier", "live")]),
                        ..StageEntry::default()
                    },
                )]),
                ..RestApiEntry::default()
            },
        );
        store.usage_plans.insert(
            PLAN.to_string(),
            UsagePlanEntry {
                id: PLAN.to_string(),
                tags: tags(&[("team", "search")]),
                ..UsagePlanEntry::default()
            },
        );
        drop(store);
        engine
    }

    /// What one row expects a path to answer with: the tags held, or `None` for a path no held
    /// resource of this service answers to.
    type Answered = Option<Vec<(&'static str, &'static str)>>;

    /// RULE: a path answers the tags of the nearest enclosing resource this service tags, so
    /// an api's sub-resources answer the api's tags and a usage plan's keys the plan's.
    #[test]
    fn a_path_answers_the_tags_of_the_nearest_enclosing_tagged_resource() {
        let engine = engine_with_records();
        // Rows differ along WHAT the path addresses: the tagged resource itself, each depth of
        // sub-resource under it, a collection under it, a sub-resource that carries tags of its
        // own, and the paths no held resource answers to.
        let rows: Vec<(&str, String, Answered)> = vec![
            (
                "the api itself",
                format!("/restapis/{API}"),
                Some(vec![("team", "payments")]),
            ),
            (
                "the api's resource collection",
                format!("/restapis/{API}/resources"),
                Some(vec![("team", "payments")]),
            ),
            (
                "one resource of the api",
                format!("/restapis/{API}/resources/abc123"),
                Some(vec![("team", "payments")]),
            ),
            (
                "one method of that resource",
                format!("/restapis/{API}/resources/abc123/methods/GET"),
                Some(vec![("team", "payments")]),
            ),
            (
                "the api's deployments",
                format!("/restapis/{API}/deployments"),
                Some(vec![("team", "payments")]),
            ),
            (
                "a stage of its own",
                format!("/restapis/{API}/stages/{STAGE}"),
                Some(vec![("tier", "live")]),
            ),
            (
                "a stage the api does not hold",
                format!("/restapis/{API}/stages/absent"),
                Some(vec![("team", "payments")]),
            ),
            (
                "the usage plan itself",
                format!("/usageplans/{PLAN}"),
                Some(vec![("team", "search")]),
            ),
            (
                "the plan's key collection",
                format!("/usageplans/{PLAN}/keys"),
                Some(vec![("team", "search")]),
            ),
            (
                "one key of the plan",
                format!("/usageplans/{PLAN}/keys/key0000001"),
                Some(vec![("team", "search")]),
            ),
            ("an api nothing is held for", "/restapis/absent0001".to_string(), None),
            ("a collection root", "/restapis".to_string(), None),
            ("the account", "/account".to_string(), None),
            ("no path at all", String::new(), None),
        ];
        for (case, path, expected) in &rows {
            let answered = addressed_resource_tags(&engine, path);
            let expected: Option<Vec<(String, String)>> = expected.as_ref().map(|pairs| {
                pairs
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect()
            });
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?} for {path:?}, got {answered:?}"
            );
        }
    }

    /// RULE: each tag held is answered as one `aws:ResourceTag/<key>` entry of the condition
    /// context, and a held resource carrying no tag answers the family with no value at all.
    #[test]
    fn each_held_tag_is_one_condition_key_of_the_resource_tag_family() {
        let engine = engine_with_records();
        let api = format!("/restapis/{API}/resources/abc123");
        let answered = addressed_resource_tag_conditions(&engine, &api);
        assert_eq!(
            answered,
            Some(vec![("aws:ResourceTag/team".to_string(), "payments".to_string())]),
            "case \"one tag held\": got {answered:?}"
        );

        // A resource this service HOLDS and that carries no tag: the family is answered with
        // no value, which is not the same as a path naming no held resource.
        let state = crate::state::service_state(&engine).expect("this service's store");
        state
            .lock()
            .usage_plans
            .insert(
                "plan000002".to_string(),
                UsagePlanEntry {
                    id: "plan000002".to_string(),
                    ..UsagePlanEntry::default()
                },
            );
        let answered = addressed_resource_tag_conditions(&engine, "/usageplans/plan000002/keys");
        assert_eq!(
            answered,
            Some(Vec::new()),
            "case \"a held resource carrying no tag\": got {answered:?}"
        );
        let answered = addressed_resource_tag_conditions(&engine, "/usageplans/absent0001");
        assert_eq!(
            answered, None,
            "case \"a plan nothing is held for\": got {answered:?}"
        );
    }
}
