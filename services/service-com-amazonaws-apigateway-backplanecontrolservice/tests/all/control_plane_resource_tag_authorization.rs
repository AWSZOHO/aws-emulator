// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for TAG-CONDITIONED (ABAC) authorization of this service's CONTROL
//! plane: what a modelled operation answers a caller whose grant is scoped by the tags of
//! the resource the request addresses.
//!
//! THE RULE UNDER TEST: API Gateway answers `aws:ResourceTag/<key>` for a control-plane
//! request from the tag collection of the resource the request's own path names — or, where
//! that path names something under a resource API Gateway tags and carries no tag collection
//! of its own (an api's resources and methods, a usage plan's keys), from the tag collection
//! of the nearest enclosing resource that does. So a caller whose identity-based policy
//! allows an action only under `StringEquals aws:ResourceTag/<key>` is served for a resource
//! carrying that tag and refused `403 AccessDeniedException` for one that does not, with the
//! sentence IAM words an authorization failure in — and retagging the resource to match
//! admits the very same call. A path whose tags no held record answers for leaves such a
//! clause undecided, which grants nothing.
//!
//! The tables span what the rule generalises over: the RESOURCE the path addresses (the
//! tagged resource itself, a collection under it, one sub-resource, one sub-resource of that,
//! and the key of a usage plan), the VERB (a read and a delete, which are different actions
//! on this plane), and whether the addressed resource's tag MATCHES the clause, does not
//! match, is absent, or is not known at all.
//!
//! The role, its policy and the session live in the IAM and STS stores of the SAME shared
//! engine — the stores those services' own handlers write — and every api, resource, usage
//! plan, api key and tag is written through this service's own control plane under the
//! account's published credential, so what is asserted is what a client holding the session's
//! credentials sees.

use serde_json::{json, Value};

use crate::control_plane_fidelity_rules::call_as;
use crate::rest_api_lifecycle::{create_api, resource_under, string_member, Gateway};
use crate::stage_invoke_identity_policy::{
    given_policy, given_session, session_arn, Entity, SESSION_KEY_ID,
};
use crate::tag_reads_by_arn::{apigateway_arn, encode_label};

/// The wire error code an authorization refusal carries, which is in no operation's modelled
/// error set: authorization is decided ahead of the service.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The tag key every grant below is scoped by, and the two values a resource carries for it:
/// the one the grant names and one it does not.
const TAG_KEY: &str = "team";
const GRANTED: &str = "payments";
const OTHER: &str = "search";

/// An identity-based policy allowing `actions` on every resource ONLY where the addressed
/// resource carries [`TAG_KEY`] = `value` — attribute-based access control as a developer
/// writes it.
fn allow_under_resource_tag(actions: &[&str], value: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": actions,
            "Resource": "*",
            "Condition": {
                "StringEquals": { format!("aws:ResourceTag/{TAG_KEY}"): value }
            }
        }]
    })
}

/// The sentence IAM refuses an unauthorized call with, as every authorizing service in this
/// tree words it: who was refused, which action, on which resource, and which of IAM's rules
/// refused it.
fn not_authorized(action: &str, path: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action",
        principal = session_arn(),
        resource = apigateway_arn(path),
    )
}

/// `TagResource` for the resource `path` names, carrying [`TAG_KEY`] = `value`.
async fn tag_resource(gateway: &Gateway, path: &str, value: &str) {
    let arn = apigateway_arn(path);
    let tagged = gateway
        .call(
            "PUT",
            &format!("/tags/{}", encode_label(&arn)),
            Some(json!({ "tags": { TAG_KEY: value } })),
        )
        .await;
    assert_eq!(
        tagged.status, 204,
        "setup TagResource({arn:?}) = {value:?}: expected 204, got {} with {:?}",
        tagged.status, tagged.body
    );
}

/// One usage plan carrying an api key, written through this service's own control plane: the
/// plan id and the id of the key associated with it.
async fn usage_plan_with_a_key(gateway: &Gateway, name: &str) -> (String, String) {
    let plan = gateway
        .call("POST", "/usageplans", Some(json!({ "name": name })))
        .await;
    assert_eq!(
        plan.status, 201,
        "setup CreateUsagePlan({name:?}): expected 201, got {} with {:?}",
        plan.status, plan.body
    );
    let plan_id = string_member(&plan.body, "id", name);
    let key = gateway
        .call(
            "POST",
            "/apikeys",
            Some(json!({ "name": format!("{name}-key"), "enabled": true })),
        )
        .await;
    assert_eq!(
        key.status, 201,
        "setup CreateApiKey({name:?}): expected 201, got {} with {:?}",
        key.status, key.body
    );
    let key_id = string_member(&key.body, "id", name);
    let associated = gateway
        .call(
            "POST",
            &format!("/usageplans/{plan_id}/keys"),
            Some(json!({ "keyId": key_id, "keyType": "API_KEY" })),
        )
        .await;
    assert_eq!(
        associated.status, 201,
        "setup CreateUsagePlanKey({name:?}): expected 201, got {} with {:?}",
        associated.status, associated.body
    );
    (plan_id, key_id)
}

#[tokio::test]
async fn the_tags_of_the_addressed_resource_decide_a_tag_scoped_read() {
    let gateway = Gateway::new();
    // Two apis, each carrying one resource: one tagged with the value the grant names, one
    // tagged with another value.
    let (granted_api, granted_root) = create_api(&gateway, "abac-granted-api").await;
    let granted_resource = resource_under(&gateway, &granted_api, &granted_root, "orders").await;
    let (other_api, other_root) = create_api(&gateway, "abac-other-api").await;
    let other_resource = resource_under(&gateway, &other_api, &other_root, "orders").await;
    let (untagged_api, _) = create_api(&gateway, "abac-untagged-api").await;
    tag_resource(&gateway, &format!("/restapis/{granted_api}"), GRANTED).await;
    tag_resource(&gateway, &format!("/restapis/{other_api}"), OTHER).await;
    // Two usage plans, each carrying a key, tagged the same two ways.
    let (granted_plan, granted_key) = usage_plan_with_a_key(&gateway, "abac-granted-plan").await;
    let (other_plan, other_key) = usage_plan_with_a_key(&gateway, "abac-other-plan").await;
    tag_resource(&gateway, &format!("/usageplans/{granted_plan}"), GRANTED).await;
    tag_resource(&gateway, &format!("/usageplans/{other_plan}"), OTHER).await;

    given_session(&gateway);
    given_policy(
        &gateway,
        Entity::Role,
        Some(&allow_under_resource_tag(&["apigateway:GET"], GRANTED)),
    );

    // Rows differ along WHAT the path addresses and whether the tags that resource answers
    // with match the clause the grant is scoped by.
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "the tagged api itself",
            format!("/restapis/{granted_api}"),
            true,
        ),
        (
            "the tagged api's resource collection",
            format!("/restapis/{granted_api}/resources"),
            true,
        ),
        (
            "one resource of the tagged api",
            format!("/restapis/{granted_api}/resources/{granted_resource}"),
            true,
        ),
        (
            "the tagged plan itself",
            format!("/usageplans/{granted_plan}"),
            true,
        ),
        (
            "the tagged plan's key collection",
            format!("/usageplans/{granted_plan}/keys"),
            true,
        ),
        (
            "one key of the tagged plan",
            format!("/usageplans/{granted_plan}/keys/{granted_key}"),
            true,
        ),
        (
            "an api tagged another value",
            format!("/restapis/{other_api}"),
            false,
        ),
        (
            "a resource of an api tagged another value",
            format!("/restapis/{other_api}/resources/{other_resource}"),
            false,
        ),
        (
            "an api carrying no tag at all",
            format!("/restapis/{untagged_api}"),
            false,
        ),
        (
            "a key of a plan tagged another value",
            format!("/usageplans/{other_plan}/keys/{other_key}"),
            false,
        ),
        (
            "a collection no single resource answers for",
            "/restapis".to_string(),
            false,
        ),
        (
            "an api nothing is held for",
            "/restapis/absent0001".to_string(),
            false,
        ),
    ];

    for (case, path, served) in &rows {
        let answered = call_as(&gateway, SESSION_KEY_ID, "GET", path, None).await;
        let (status, error, body) = (answered.status, answered.error.clone(), answered.body);
        if *served {
            assert_eq!(
                (status, error.as_deref()),
                (200, None),
                "case {case:?}: expected the tag-scoped read of {path:?} to be served, got \
                 {status} {error:?} with {body:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error.as_deref()),
            (403, Some(ACCESS_DENIED)),
            "case {case:?}: expected 403 {ACCESS_DENIED} for {path:?}, got {status} {error:?} \
             with {body:?}"
        );
        let message = string_member(&body, "message", case);
        assert_eq!(
            message,
            not_authorized("apigateway:GET", path),
            "case {case:?}: expected IAM's authorization sentence, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_usage_plan_keys_delete_is_scoped_by_the_plans_own_tag() {
    let gateway = Gateway::new();
    let (plan, key) = usage_plan_with_a_key(&gateway, "abac-delete-plan").await;
    let plan_path = format!("/usageplans/{plan}");
    let key_path = format!("/usageplans/{plan}/keys/{key}");
    given_session(&gateway);
    given_policy(
        &gateway,
        Entity::Role,
        Some(&allow_under_resource_tag(&["apigateway:DELETE"], GRANTED)),
    );

    // The plan carrying no tag at all, and then one carrying another value: the delete of its
    // key is refused for the action the request's own VERB names, on the ARN of the key's own
    // path, and the key is still associated with the plan afterwards.
    for (case, tagged) in [
        ("a plan carrying no tag at all", None),
        ("a plan tagged another value", Some(OTHER)),
    ] {
        if let Some(value) = tagged {
            tag_resource(&gateway, &plan_path, value).await;
        }
        let refused = call_as(&gateway, SESSION_KEY_ID, "DELETE", &key_path, None).await;
        let (status, error, body) = (refused.status, refused.error.clone(), refused.body);
        assert_eq!(
            (status, error.as_deref()),
            (403, Some(ACCESS_DENIED)),
            "case {case:?}: expected 403 {ACCESS_DENIED}, got {status} {error:?} with {body:?}"
        );
        let message = string_member(&body, "message", case);
        assert_eq!(
            message,
            not_authorized("apigateway:DELETE", &key_path),
            "case {case:?}: expected IAM's authorization sentence naming the key's own ARN, got \
             {message:?}"
        );
        let held = gateway
            .call("GET", &format!("/usageplans/{plan}/keys"), None)
            .await;
        assert_eq!(
            held.body["item"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: expected the refused delete to have removed nothing, got {:?}",
            held.body
        );
    }

    // RETAGGING the plan to the value the grant names admits the very same call, and the key
    // it deleted is gone from the plan afterwards.
    tag_resource(&gateway, &plan_path, GRANTED).await;
    let deleted = call_as(&gateway, SESSION_KEY_ID, "DELETE", &key_path, None).await;
    let (status, error, body) = (deleted.status, deleted.error.clone(), deleted.body);
    assert_eq!(
        (status, error.as_deref()),
        (202, None),
        "case \"the plan retagged to match\": expected the delete to be served, got {status} \
         {error:?} with {body:?}"
    );
    let held = gateway
        .call("GET", &format!("/usageplans/{plan}/keys"), None)
        .await;
    assert_eq!(
        held.body["item"].as_array().map(Vec::len).unwrap_or(0),
        0,
        "case \"the plan retagged to match\": expected the key to be gone, got {:?}",
        held.body
    );
}

#[tokio::test]
async fn a_grant_scoped_by_one_tag_covers_no_other_action_or_value() {
    let gateway = Gateway::new();
    let (api, _) = create_api(&gateway, "abac-action-scope").await;
    let path = format!("/restapis/{api}");
    tag_resource(&gateway, &path, GRANTED).await;
    given_session(&gateway);

    // Rows differ along the DOCUMENT in force on the caller: the verb and the tag value the
    // call needs, another verb under the same value, the same verb under another value, and
    // the same clause written over another tag key.
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "the verb under the tag the api carries",
            allow_under_resource_tag(&["apigateway:GET"], GRANTED),
            true,
        ),
        (
            "another verb under that tag",
            allow_under_resource_tag(&["apigateway:DELETE"], GRANTED),
            false,
        ),
        (
            "the verb under another value of that tag",
            allow_under_resource_tag(&["apigateway:GET"], OTHER),
            false,
        ),
        (
            "the verb under a tag key the api does not carry",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": "apigateway:GET",
                    "Resource": "*",
                    "Condition": { "StringEquals": { "aws:ResourceTag/tier": GRANTED } }
                }]
            }),
            false,
        ),
    ];

    for (case, document, served) in &rows {
        given_policy(&gateway, Entity::Role, Some(document));
        let answered = call_as(&gateway, SESSION_KEY_ID, "GET", &path, None).await;
        let (status, error, body) = (answered.status, answered.error.clone(), answered.body);
        let expected = if *served { 200 } else { 403 };
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} {error:?} with {body:?}"
        );
    }
}
