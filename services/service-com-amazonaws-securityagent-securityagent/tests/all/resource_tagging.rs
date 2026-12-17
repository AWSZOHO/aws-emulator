// SPDX-License-Identifier: CC0-1.0

//! The tags of one resource, end to end over the wire: `TagResource`, `UntagResource`
//! and `ListTagsForResource` against the resource a `resourceArn` names.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, signed for
//! the `securityagent` signing name; the harness is `crate::support`. The three tagging
//! operations are the only ones of this service bound to a URI of their own —
//! `GET|POST|DELETE /tags/{resourceArn}` (source: this crate's `OPERATIONS.md` "Route"
//! lines) — so each case sends the request the model routes, with the ARN encoded as one
//! path segment the way an SDK renders a non-greedy `@httpLabel`. Nothing here can pass
//! against a handler that answers a canned body: every tag a write left has to come back
//! out of the shared store through a read before a case counts.
//!
//! The rules this suite owns:
//!
//! * the tags a `ListTagsForResource` reports are the tags the last write left ON that
//!   resource — the ones its create persisted, merged with what `TagResource` added and
//!   less what `UntagResource` removed — and no other resource's tags move with them;
//! * a `resourceArn` names the stored record of whichever TAGGABLE class its resource type
//!   belongs to — an agent space or a target domain — so all three operations serve every
//!   one of them off that record's own tag map;
//! * either resource type an agent space's ARN is written with names the same resource, so
//!   a write addressed through one form is read back through the other;
//! * the two refusals of the resource-tagging layer in front of this service: a
//!   `resourceArn` it cannot read as an ARN is a bad request, and an ARN that names no
//!   resource this account holds — never minted, minted for a resource since deleted, or
//!   naming another partition, vendor, Region, account, resource type or id — is not
//!   found; each is answered by all three operations and a refused write persists nothing;
//! * reading the tags changes nothing a later caller sees.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::{
    VERIFICATION_METHOD_DNS_TXT, VERIFICATION_METHOD_HTTP_ROUTE, VERIFICATION_METHOD_PRIVATE_VPC,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{call, call_in, emulator, encoded_uri_component, member, ok, Answer};

/// What the resource-tagging layer in front of this service answers for an ARN it read and
/// resolved to no resource: that layer's own wire error code and status, and wholly fixed
/// text naming nothing of the request.
///
/// Spelled out here rather than read off the code under test, so a change to either shows
/// up as a failure. These are the values the shared `service_common::tagging_refusal`
/// states for every service that layer fronts.
const NOT_FOUND: (u16, &str, &str) = (404, "NotFoundException", "Resource was not found");

/// What that layer answers for a `resourceArn` it cannot read as an ARN at all — a
/// different class, so a client can tell "this string is not an ARN" from "that ARN names
/// nothing".
const BAD_REQUEST: (u16, &str, &str) = (
    400,
    "BadRequestException",
    "Invalid input resource arn: bad syntax",
);

/// The ARN resource type the tagging surface addresses an agent space by, beside the
/// `agent-instance` type every agent space response reports its ARN under.
const TAGGING_ARN_KIND: &str = "agent-space";

/// The ARN resource type a target domain is addressed by: the type the recorded tagging
/// calls on a target domain carry, and the one this service mints a target domain's ARN
/// under.
///
/// Spelled out here rather than read off the code under test, so a change to the form a
/// caller holds shows up as a failure.
const TARGET_DOMAIN_ARN_KIND: &str = "target-domain";

/// The ARN of the target domain `target_domain_id`, registered in `region`:
/// `arn:aws:securityagent:<region>:<account>:target-domain/<targetDomainId>`.
///
/// The account segment is the one account every resource of this emulator belongs to
/// (`engine::emulator_account_id`) and the Region is the one the registration was signed
/// for, so this is the ARN a caller of that create holds.
fn target_domain_arn(region: &str, target_domain_id: &str) -> String {
    format!(
        "arn:aws:securityagent:{region}:{}:{TARGET_DOMAIN_ARN_KIND}/{target_domain_id}",
        engine::emulator_account_id()
    )
}

/// `CreateTargetDomain` signed for `region`, as the (id, ARN) pair of the registration it
/// minted.
async fn register_domain(
    router: &MultiServiceRouter,
    region: &str,
    request: &Value,
    case: &str,
) -> (String, String) {
    let answer = call_in(router, region, "CreateTargetDomain", request).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected CreateTargetDomain to answer 200, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
    let id = member(&answer.body, "targetDomainId").unwrap_or_else(|| {
        panic!(
            "case {case:?}: CreateTargetDomain minted no targetDomainId: {}",
            answer.body
        )
    });
    let arn = target_domain_arn(region, &id);
    (id, arn)
}

/// Whether `BatchGetTargetDomains` still answers a record for `target_domain_id`.
///
/// The round trip behind every target-domain case below: a tag this API wrote lives ON the
/// record the domain's own read resolves, so that record has to still be there afterwards.
async fn domain_is_registered(
    router: &MultiServiceRouter,
    target_domain_id: &str,
    case: &str,
) -> bool {
    let payload = ok(
        router,
        "BatchGetTargetDomains",
        &json!({"targetDomainIds": [target_domain_id]}),
        case,
    )
    .await;
    payload
        .get("targetDomains")
        .and_then(Value::as_array)
        .is_some_and(|records| {
            records
                .iter()
                .any(|record| member(record, "targetDomainId").as_deref() == Some(target_domain_id))
        })
}

/// `CreateAgentSpace`, as the (id, arn) pair of the record it minted.
///
/// The ARN is the one the create itself reports, so every tagging call below addresses the
/// resource by the identity the service handed out rather than by one this test built.
async fn create_space(
    router: &MultiServiceRouter,
    request: &Value,
    case: &str,
) -> (String, String) {
    let created = ok(router, "CreateAgentSpace", request, case).await;
    let id = member(&created, "agentSpaceId").unwrap_or_else(|| {
        panic!("case {case:?}: CreateAgentSpace minted no agentSpaceId: {created}")
    });
    let arn = member(&created, "arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateAgentSpace reported no arn: {created}"));
    (id, arn)
}

/// The path the tagging operations are bound to, for `resource_arn`.
fn tags_path(resource_arn: &str) -> String {
    format!("/tags/{}", encoded_uri_component(resource_arn))
}

/// `ListTagsForResource` for `resource_arn`, as the whole answer it gave.
async fn list_tags(router: &MultiServiceRouter, resource_arn: &str) -> Answer {
    crate::support::call_route(router, "GET", &tags_path(resource_arn), None).await
}

/// `TagResource` for `resource_arn` with `tags`, as the whole answer it gave.
async fn tag_resource(
    router: &MultiServiceRouter,
    resource_arn: &str,
    tags: &BTreeMap<String, String>,
) -> Answer {
    crate::support::call_route(
        router,
        "POST",
        &tags_path(resource_arn),
        Some(&json!({"tags": tags})),
    )
    .await
}

/// `UntagResource` for `resource_arn` over `keys`, as the whole answer it gave.
///
/// `tagKeys` is a `@required` `@httpQuery` member (source:
/// `smithy_query(query="operation",operation="UntagResource")`), so the keys travel as
/// repeated query parameters and a call naming none matches no route at all — which is
/// why every case below names at least one.
async fn untag_resource(
    router: &MultiServiceRouter,
    resource_arn: &str,
    keys: &[&str],
) -> Answer {
    assert!(
        !keys.is_empty(),
        "UntagResource is bound to a required tagKeys query parameter"
    );
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", encoded_uri_component(key)))
        .collect::<Vec<_>>()
        .join("&");
    let target = format!("{}?{query}", tags_path(resource_arn));
    crate::support::call_route(router, "DELETE", &target, None).await
}

/// The `tags` map a `ListTagsForResource` answer reports.
///
/// The member has to be PRESENT — the operation's one output member is the tag map and a
/// read of the store reports the collection the record holds — so a resource carrying no
/// tags is reported as an empty map rather than by an absent member.
fn reported_tags(answer: &Answer, case: &str) -> BTreeMap<String, String> {
    let reported = answer
        .body
        .get("tags")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected ListTagsForResource to report a tags map, got {}",
                answer.body
            )
        })
        .as_object()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected tags to be a map, got {}",
                answer.body
            )
        });
    reported
        .iter()
        .map(|(key, value)| {
            let value = value.as_str().unwrap_or_else(|| {
                panic!("case {case:?}: the tag {key:?} carries no string value: {value}")
            });
            (key.clone(), value.to_string())
        })
        .collect()
}

/// The tags `resource_arn` carries, requiring the read to answer 200.
async fn tags_of(router: &MultiServiceRouter, resource_arn: &str, case: &str) -> BTreeMap<String, String> {
    let answer = list_tags(router, resource_arn).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListTagsForResource to answer 200, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
    reported_tags(&answer, case)
}

/// A tag map as a table row writes one.
fn tags(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// `count` distinct tags under `prefix`, for the cases that span the per-resource bound.
fn numbered_tags(prefix: &str, count: usize) -> BTreeMap<String, String> {
    (0..count)
        .map(|index| (format!("{prefix}{index}"), format!("v{index}")))
        .collect()
}

/// `arn` with its `field`th colon-separated field replaced by `replacement`.
///
/// An ARN is `arn:<partition>:<service>:<region>:<account>:<resource>`, so this builds a
/// well-formed ARN that names something else: another Region, account, service or
/// resource. Done field by field rather than by text substitution, so a value that also
/// appears elsewhere in the ARN cannot be replaced by accident.
fn with_field(arn: &str, field: usize, replacement: &str) -> String {
    let mut fields: Vec<String> = arn.split(':').map(str::to_string).collect();
    assert!(
        field < fields.len(),
        "the minted ARN {arn:?} has no field {field}"
    );
    fields[field] = replacement.to_string();
    fields.join(":")
}

/// RULE: the tags `ListTagsForResource` reports for a resource are the tags the last write
/// left on it — its create's, merged with what `TagResource` added (a key already carried
/// taking the new value) and less the keys `UntagResource` named, and nothing else.
#[tokio::test]
async fn the_tags_reported_are_the_tags_the_last_write_left() {
    // (case, tags at create, tags added, the map after the add, keys removed, the map
    // after the removal). The rows differ along how many tags the resource starts with and
    // the write carries, whether a key is new or already carried, whether a removed key is
    // one the resource holds, the form of the keys and values (empty value, another
    // script), and whether the write names anything at all.
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        &str,
        &[(&str, &str)],
        &[(&str, &str)],
        &[(&str, &str)],
        &[&str],
        &[(&str, &str)],
    )> = vec![
        (
            "no tags at create, one added and then removed",
            &[],
            &[("env", "prod")],
            &[("env", "prod")],
            &["env"],
            &[],
        ),
        (
            "the create's tags kept while a key is added",
            &[("env", "test")],
            &[("team", "sec")],
            &[("env", "test"), ("team", "sec")],
            &["team"],
            &[("env", "test")],
        ),
        (
            "a key already carried takes the new value",
            &[("env", "test"), ("team", "sec")],
            &[("env", "prod")],
            &[("env", "prod"), ("team", "sec")],
            &["owner"],
            &[("env", "prod"), ("team", "sec")],
        ),
        (
            "several keys at once, only the named ones removed",
            &[("a", "1")],
            &[("b", "2"), ("c", "3"), ("d", "4")],
            &[("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")],
            &["b", "d"],
            &[("a", "1"), ("c", "3")],
        ),
        (
            "a write that names no tag and a removal of a key not carried",
            &[("env", "test")],
            &[],
            &[("env", "test")],
            &["absent"],
            &[("env", "test")],
        ),
        (
            "a key in another script and an empty value",
            &[],
            &[("проект", "безопасность"), ("blank", "")],
            &[("blank", ""), ("проект", "безопасность")],
            &["blank"],
            &[("проект", "безопасность")],
        ),
        (
            "every key removed leaves an empty map",
            &[("x", "1"), ("y", "2")],
            &[("z", "3")],
            &[("x", "1"), ("y", "2"), ("z", "3")],
            &["x", "y", "z"],
            &[],
        ),
    ];

    // One account for every row, so a write that reached the wrong record shows up on the
    // rows beside it: each row's bystander keeps the tags its create persisted throughout.
    let router = emulator();
    let mut bystanders: Vec<(String, BTreeMap<String, String>)> = Vec::new();

    for (case, created, added, after_add, removed, after_removal) in rows {
        let created = tags(created);
        let (_, arn) = create_space(
            &router,
            &json!({"name": format!("space-{case}"), "tags": created}),
            case,
        )
        .await;
        // A second resource of the same account, carrying tags of its own that no call of
        // this row names.
        let bystander_tags = tags(&[("row", case), ("untouched", "true")]);
        let (_, bystander) = create_space(
            &router,
            &json!({"name": format!("bystander-{case}"), "tags": bystander_tags}),
            case,
        )
        .await;

        // The tags the create persisted are the tags the resource carries before any
        // tagging call.
        let at_create = tags_of(&router, &arn, case).await;
        assert_eq!(
            at_create, created,
            "case {case:?}: expected the create's tags {created:?}, got {at_create:?}"
        );

        let answer = tag_resource(&router, &arn, &tags(added)).await;
        // `TagResource` carries its own success status
        // (`smithy_query(query="operation",operation="TagResource")`: http code 204).
        assert_eq!(
            answer.status, 204,
            "case {case:?}: expected TagResource to answer 204, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let merged = tags_of(&router, &arn, case).await;
        assert_eq!(
            merged,
            tags(after_add),
            "case {case:?}: expected the merged tags {:?}, got {merged:?}",
            tags(after_add)
        );

        let answer = untag_resource(&router, &arn, removed).await;
        assert_eq!(
            answer.status, 204,
            "case {case:?}: expected UntagResource to answer 204, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let remaining = tags_of(&router, &arn, case).await;
        assert_eq!(
            remaining,
            tags(after_removal),
            "case {case:?}: expected the remaining tags {:?}, got {remaining:?}",
            tags(after_removal)
        );

        // Replaying both writes leaves the same state: the merge writes the keys it
        // already wrote, and a key the resource no longer carries is nothing to remove.
        tag_resource(&router, &arn, &tags(added)).await;
        untag_resource(&router, &arn, removed).await;
        let replayed = tags_of(&router, &arn, case).await;
        assert_eq!(
            replayed, remaining,
            "case {case:?}: expected replaying both writes to leave {remaining:?}, got \
             {replayed:?}"
        );

        bystanders.push((bystander, bystander_tags));
    }

    // No write reached a resource it did not name, in this row or any earlier one.
    for (index, (arn, expected)) in bystanders.iter().enumerate() {
        let case = format!("bystander {index}");
        let carried = tags_of(&router, arn, &case).await;
        assert_eq!(
            carried, *expected,
            "case {case:?}: expected the bystander to keep {expected:?}, got {carried:?}"
        );
    }
}

/// RULE: the resource-tagging layer in front of this service refuses a `resourceArn` it
/// cannot read as an ARN as a bad request, and an ARN that names no resource this account
/// holds as not found — each in that layer's own class, from all three operations, and a
/// refused write persists nothing.
#[tokio::test]
async fn an_unusable_resource_arn_is_refused_by_every_tagging_operation() {
    let router = emulator();
    let live_tags = tags(&[("env", "test")]);
    let (_, live) = create_space(
        &router,
        &json!({"name": "live-space", "tags": live_tags}),
        "the live resource",
    )
    .await;
    // A second space, created and then deleted, so one row's ARN is one this service
    // really minted for a resource that is now gone.
    let (deleted_id, deleted) = create_space(
        &router,
        &json!({"name": "doomed-space", "tags": {"env": "test"}}),
        "the deleted resource",
    )
    .await;
    // Before the delete the ARN names a resource, so the refusal below is about the
    // resource being gone and not about the ARN form.
    let before = tags_of(&router, &deleted, "before the delete").await;
    assert_eq!(
        before,
        tags(&[("env", "test")]),
        "case \"before the delete\": expected the doomed space's tags, got {before:?}"
    );
    let removed = call(
        &router,
        "DeleteAgentSpace",
        &json!({"agentSpaceId": deleted_id}),
    )
    .await;
    assert_eq!(
        removed.status, 200,
        "expected DeleteAgentSpace to answer 200, got {} ({}) with {}",
        removed.status, removed.error_code, removed.body
    );

    // The ARN fields are `arn:<partition>:<vendor>:<region>:<account>:<resource>`.
    let (partition, vendor, region, account, resource) = (1, 2, 3, 4, 5);
    let id = live
        .rsplit('/')
        .next()
        .unwrap_or_else(|| panic!("the minted ARN {live:?} names no resource id"))
        .to_string();

    // The rows differ along WHY the ARN is unusable, and so along which class the layer
    // refuses it in: a value it cannot read as an ARN at all, against an ARN it read and
    // resolved to nothing.
    let rows: Vec<(&str, String, (u16, &str, &str))> = vec![
        ("an agent space that was deleted", deleted.clone(), NOT_FOUND),
        (
            "a well-formed ARN whose id nothing minted",
            with_field(
                &live,
                resource,
                "agent-space/as-00000000-0000-0000-0000-000000000000",
            ),
            NOT_FOUND,
        ),
        (
            "another partition",
            with_field(&live, partition, "aws-us-gov"),
            NOT_FOUND,
        ),
        (
            "another vendor",
            with_field(&live, vendor, "securityhub"),
            NOT_FOUND,
        ),
        (
            "another Region",
            with_field(&live, region, "eu-west-1"),
            NOT_FOUND,
        ),
        (
            "another account",
            with_field(&live, account, "123456789012"),
            NOT_FOUND,
        ),
        (
            // A resource type of this service that is not an agent space's: the id is one
            // the account holds, but not under that type.
            "another resource type under the same id",
            with_field(&live, resource, &format!("target-domain/{id}")),
            NOT_FOUND,
        ),
        (
            "an ARN naming a resource type with no id",
            with_field(&live, resource, "agent-space"),
            NOT_FOUND,
        ),
        (
            "a value that is not an ARN at all",
            "not-an-arn".to_string(),
            BAD_REQUEST,
        ),
        (
            "an ARN of too few fields",
            "arn:aws:securityagent".to_string(),
            BAD_REQUEST,
        ),
        (
            "an ARN with no partition",
            with_field(&live, partition, ""),
            BAD_REQUEST,
        ),
        (
            "an ARN with no vendor",
            with_field(&live, vendor, ""),
            BAD_REQUEST,
        ),
        (
            "an ARN with no resource",
            with_field(&live, resource, ""),
            BAD_REQUEST,
        ),
    ];

    for (case, arn, (status, code, message)) in rows {
        for (operation, answer) in [
            ("ListTagsForResource", list_tags(&router, &arn).await),
            (
                "TagResource",
                tag_resource(&router, &arn, &tags(&[("added", "by-a-refused-call")])).await,
            ),
            ("UntagResource", untag_resource(&router, &arn, &["env"]).await),
        ] {
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (status, code),
                "case {case:?}: expected {operation} to refuse {arn:?} with {status} {code}, \
                 got {} ({}) with {}",
                answer.status,
                answer.error_code,
                answer.body
            );
            assert_eq!(
                member(&answer.body, "message").as_deref(),
                Some(message),
                "case {case:?}: expected {operation} to state {message:?}, got {}",
                answer.body
            );
        }

        // The refused calls persisted nothing: the resource the account DOES hold still
        // carries exactly the tags its create left, and the ARN that named nothing still
        // names nothing — a refused tag did not bring a resource into being.
        let carried = tags_of(&router, &live, case).await;
        assert_eq!(
            carried, live_tags,
            "case {case:?}: expected the live resource to keep {live_tags:?}, got {carried:?}"
        );
        let again = list_tags(&router, &arn).await;
        assert_eq!(
            (again.status, again.error_code.as_str()),
            (status, code),
            "case {case:?}: expected {arn:?} to stay unusable, got {} ({}) with {}",
            again.status,
            again.error_code,
            again.body
        );
    }
}

/// RULE: either resource type an agent space's ARN is written with names the same agent
/// space, so a tag written through one form is read back through the other.
#[tokio::test]
async fn either_resource_type_of_an_agent_space_arn_names_the_same_tags() {
    let router = emulator();

    // The rows differ along WHICH form the write is addressed through, and so along which
    // form the read that has to see it uses.
    let rows: Vec<(&str, bool)> = vec![
        ("written through the reported agent-instance ARN", false),
        ("written through the agent-space ARN", true),
    ];

    for (case, write_through_tagging_form) in rows {
        let (_, reported) = create_space(
            &router,
            &json!({"name": format!("either-{case}"), "tags": {"env": "test"}}),
            case,
        )
        .await;
        // The second form of the same ARN: the resource type the tagging surface addresses
        // the class by, over the id the create minted.
        let id = reported
            .rsplit('/')
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the ARN {reported:?} names no id"));
        let addressed = with_field(&reported, 5, &format!("{TAGGING_ARN_KIND}/{id}"));
        assert_ne!(
            addressed, reported,
            "case {case:?}: the two ARN forms must differ, got {addressed:?}"
        );

        // Both forms report the tags the create persisted.
        for (form, arn) in [("reported", &reported), ("tagging", &addressed)] {
            let carried = tags_of(&router, arn, case).await;
            assert_eq!(
                carried,
                tags(&[("env", "test")]),
                "case {case:?}: expected the {form} ARN to report the create's tags, got \
                 {carried:?}"
            );
        }

        // A write through one form and a read through the other see ONE resource.
        let (written_through, read_through) = if write_through_tagging_form {
            (&addressed, &reported)
        } else {
            (&reported, &addressed)
        };
        let answer = tag_resource(&router, written_through, &tags(&[("team", "sec")])).await;
        assert_eq!(
            answer.status, 204,
            "case {case:?}: expected TagResource to answer 204, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let merged = tags_of(&router, read_through, case).await;
        assert_eq!(
            merged,
            tags(&[("env", "test"), ("team", "sec")]),
            "case {case:?}: expected the other ARN form to read the write back, got {merged:?}"
        );

        let answer = untag_resource(&router, written_through, &["env"]).await;
        assert_eq!(
            answer.status, 204,
            "case {case:?}: expected UntagResource to answer 204, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let remaining = tags_of(&router, read_through, case).await;
        assert_eq!(
            remaining,
            tags(&[("team", "sec")]),
            "case {case:?}: expected the removal to reach the same resource, got {remaining:?}"
        );
    }
}

/// RULE: reading the tags is a report — it changes nothing a later caller sees, whatever
/// the resource carries and however often it is read.
#[tokio::test]
async fn reading_the_tags_changes_nothing_a_later_caller_sees() {
    let router = emulator();

    // The rows differ along what the resource carries when it is read: nothing, one tag,
    // and several.
    let rows: Vec<(&str, &[(&str, &str)])> = vec![
        ("a resource carrying no tags", &[]),
        ("a resource carrying one tag", &[("env", "test")]),
        (
            "a resource carrying several tags",
            &[("a", "1"), ("b", "2"), ("c", "3")],
        ),
    ];

    for (case, carried) in rows {
        let expected = tags(carried);
        let (_, arn) = create_space(
            &router,
            &json!({"name": format!("read-{case}"), "tags": expected}),
            case,
        )
        .await;

        // Three reads in a row report the same map: the first did not consume, move or
        // materialise anything for the ones after it.
        for read in 0..3 {
            let reported = tags_of(&router, &arn, case).await;
            assert_eq!(
                reported, expected,
                "case {case:?}: expected read {read} to report {expected:?}, got {reported:?}"
            );
        }

        // And the resource itself is still the one the create minted: a read of its tags
        // left the record a read of the agent space resolves untouched.
        let resolved = ok(
            &router,
            "BatchGetAgentSpaces",
            &json!({"agentSpaceIds": [arn.rsplit('/').next().unwrap_or_default()]}),
            case,
        )
        .await;
        let found = resolved
            .get("agentSpaces")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            found, 1,
            "case {case:?}: expected the agent space to still resolve after the reads, got \
             {resolved}"
        );
    }
}

/// RULE: a merge is refused, and stores NONE of its tags, exactly when it would leave the
/// resource carrying more tags than one may hold; the refusal names the member.
#[tokio::test]
async fn a_merge_is_refused_only_past_the_per_resource_tag_bound() {
    // AWS's resource-tagging rules allow a resource at most this many tags, and the
    // service applies that limit (`crate::state::MAX_RESOURCE_TAGS`).
    const MAX_TAGS: usize = 50;
    let violation = format!("resource must have at most {MAX_TAGS} tags");
    let message = format!(
        "1 validation error detected: value for 'tags' failed to satisfy constraint: \
         {violation}"
    );

    let router = emulator();

    // The rows walk up to the bound and one past it from both sides: how many tags the
    // create persists, how many fresh keys the call adds, and whether it also rewrites a
    // key the resource already carries.
    let rows: Vec<(&str, usize, usize, bool)> = vec![
        ("an empty resource filled to the bound", 0, MAX_TAGS, false),
        ("an empty resource one tag past the bound", 0, MAX_TAGS + 1, false),
        ("the last tag that fits", MAX_TAGS - 1, 1, false),
        ("one tag past a full resource", MAX_TAGS, 1, false),
        // A key the resource already carries is not a new tag, so a full resource can
        // still be rewritten: the bound is on what the resource would HOLD.
        ("a rewrite of a full resource", MAX_TAGS, 0, true),
        ("half of the bound added to half of it", MAX_TAGS / 2, MAX_TAGS / 2, false),
        (
            "one past the bound from the middle",
            MAX_TAGS / 2,
            MAX_TAGS / 2 + 1,
            false,
        ),
    ];

    for (case, held, fresh, rewrite) in rows {
        let carried = numbered_tags("held", held);
        let (_, arn) = create_space(
            &router,
            &json!({"name": format!("bound-{case}"), "tags": carried}),
            case,
        )
        .await;

        let mut request = numbered_tags("fresh", fresh);
        if rewrite {
            request.insert("held0".to_string(), "rewritten".to_string());
        }
        let expected_total = held + fresh;
        let answer = tag_resource(&router, &arn, &request).await;

        if expected_total <= MAX_TAGS {
            assert_eq!(
                answer.status, 204,
                "case {case:?}: expected TagResource to accept {expected_total} tags, got {} \
                 ({}) with {}",
                answer.status, answer.error_code, answer.body
            );
            let mut after = carried.clone();
            after.extend(request.clone());
            let reported = tags_of(&router, &arn, case).await;
            assert_eq!(
                reported, after,
                "case {case:?}: expected the merged tags {after:?}, got {reported:?}"
            );
        } else {
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected TagResource to refuse {expected_total} tags, got {} \
                 ({}) with {}",
                answer.status,
                answer.error_code,
                answer.body
            );
            assert_eq!(
                member(&answer.body, "message").as_deref(),
                Some(message.as_str()),
                "case {case:?}: expected {message:?}, got {}",
                answer.body
            );
            let field = answer
                .body
                .get("fieldList")
                .and_then(Value::as_array)
                .and_then(|fields| fields.first())
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                (
                    member(&field, "path").as_deref(),
                    member(&field, "message").as_deref()
                ),
                (Some("tags"), Some(violation.as_str())),
                "case {case:?}: expected the refusal to name the member, got {}",
                answer.body
            );
            // None of the refused request's tags was stored: the resource still carries
            // exactly what its create left.
            let reported = tags_of(&router, &arn, case).await;
            assert_eq!(
                reported, carried,
                "case {case:?}: expected the refused merge to store nothing, got {reported:?}"
            );
        }
    }
}

/// RULE: a `resourceArn` names the stored record of whichever TAGGABLE class its resource
/// type belongs to, so a target domain — a resource this service mints an ARN for and
/// whose create takes a `tags` map — is served by all three tagging operations off that
/// record's own tag map: the read reports what the record holds, the merge writes into it,
/// and the removal takes only the named keys out of it.
#[tokio::test]
async fn a_target_domain_arn_is_served_by_every_tagging_operation() {
    // (case, verification method, the Region the registration is signed for, tags at
    // create, tags added, the map after the add, keys removed, the map after the removal).
    // The rows differ along how many tags the registration starts with and the write
    // carries, whether a key is new or already carried, whether a removed key is one the
    // domain holds, the form of the keys and values, the `DomainVerificationMethod` the
    // domain was registered with (every member of the enum), and the Region its ARN names.
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        &str,
        &str,
        &str,
        &[(&str, &str)],
        &[(&str, &str)],
        &[(&str, &str)],
        &[&str],
        &[(&str, &str)],
    )> = vec![
        (
            "the create's tags read back, then one added and removed",
            VERIFICATION_METHOD_DNS_TXT,
            "us-east-1",
            &[("purpose", "pentest")],
            &[("env", "prod")],
            &[("env", "prod"), ("purpose", "pentest")],
            &["env"],
            &[("purpose", "pentest")],
        ),
        (
            "no tags at create, several added, only the named ones removed",
            VERIFICATION_METHOD_HTTP_ROUTE,
            "us-east-1",
            &[],
            &[("a", "1"), ("b", "2"), ("c", "3")],
            &[("a", "1"), ("b", "2"), ("c", "3")],
            &["b"],
            &[("a", "1"), ("c", "3")],
        ),
        (
            "a key already carried takes the new value",
            VERIFICATION_METHOD_PRIVATE_VPC,
            "us-east-1",
            &[("scope", "in"), ("owner", "sec")],
            &[("scope", "out")],
            &[("owner", "sec"), ("scope", "out")],
            &["absent"],
            &[("owner", "sec"), ("scope", "out")],
        ),
        (
            "a write naming no tag and every key then removed",
            VERIFICATION_METHOD_DNS_TXT,
            "us-east-1",
            &[("x", "1"), ("y", "2")],
            &[],
            &[("x", "1"), ("y", "2")],
            &["x", "y"],
            &[],
        ),
        (
            "a key in another script and an empty value",
            VERIFICATION_METHOD_HTTP_ROUTE,
            "us-east-1",
            &[],
            &[("проект", "безопасность"), ("blank", "")],
            &[("blank", ""), ("проект", "безопасность")],
            &["blank"],
            &[("проект", "безопасность")],
        ),
        (
            // The ARN is minted from the Region the registration was signed for, so a
            // domain registered elsewhere is addressed by the ARN naming THAT Region.
            "a domain registered in another Region",
            VERIFICATION_METHOD_DNS_TXT,
            "eu-west-1",
            &[("purpose", "pentest")],
            &[("team", "appsec")],
            &[("purpose", "pentest"), ("team", "appsec")],
            &["purpose"],
            &[("team", "appsec")],
        ),
    ];

    // One account for every row, so a write that reached the wrong record shows up: each
    // row leaves behind an agent space and a target domain of its own that no call names.
    let router = emulator();
    let mut bystanders: Vec<(String, BTreeMap<String, String>)> = Vec::new();

    for (index, (case, method, region, created, added, after_add, removed, after_removal)) in
        rows.into_iter().enumerate()
    {
        let created = tags(created);
        let (id, arn) = register_domain(
            &router,
            region,
            &json!({
                "targetDomainName": format!("row{index}.example.com"),
                "verificationMethod": method,
                "tags": created,
            }),
            case,
        )
        .await;
        // Two bystanders of the same account — one of each taggable class — carrying tags
        // of their own that no call of this row names.
        let bystander_tags = tags(&[("row", case), ("untouched", "true")]);
        let (_, bystander_space) = create_space(
            &router,
            &json!({"name": format!("bystander-{index}"), "tags": bystander_tags}),
            case,
        )
        .await;
        let (_, bystander_domain) = register_domain(
            &router,
            "us-east-1",
            &json!({
                "targetDomainName": format!("bystander{index}.example.com"),
                "verificationMethod": VERIFICATION_METHOD_DNS_TXT,
                "tags": bystander_tags,
            }),
            case,
        )
        .await;

        // The tags the registration persisted are the tags the resource carries before any
        // tagging call — read back through the tagging surface, not echoed by the create.
        let at_create = tags_of(&router, &arn, case).await;
        assert_eq!(
            at_create, created,
            "case {case:?}: expected the create's tags {created:?}, got {at_create:?}"
        );

        let answer = tag_resource(&router, &arn, &tags(added)).await;
        // `TagResource` carries its own success status
        // (`smithy_query(query="operation",operation="TagResource")`: http code 204).
        assert_eq!(
            answer.status, 204,
            "case {case:?}: expected TagResource to answer 204, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let merged = tags_of(&router, &arn, case).await;
        assert_eq!(
            merged,
            tags(after_add),
            "case {case:?}: expected the merged tags {:?}, got {merged:?}",
            tags(after_add)
        );

        let answer = untag_resource(&router, &arn, removed).await;
        assert_eq!(
            answer.status, 204,
            "case {case:?}: expected UntagResource to answer 204, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let remaining = tags_of(&router, &arn, case).await;
        assert_eq!(
            remaining,
            tags(after_removal),
            "case {case:?}: expected the remaining tags {:?}, got {remaining:?}",
            tags(after_removal)
        );

        // The tags live ON the target domain record, so the domain its own read resolves is
        // still there after both writes.
        assert!(
            domain_is_registered(&router, &id, case).await,
            "case {case:?}: expected the target domain {id:?} to still resolve after the \
             tagging calls"
        );

        bystanders.push((bystander_space, bystander_tags.clone()));
        bystanders.push((bystander_domain, bystander_tags));
    }

    // No write reached a resource it did not name, in this row or any earlier one.
    for (index, (arn, expected)) in bystanders.iter().enumerate() {
        let case = format!("bystander {index}");
        let carried = tags_of(&router, arn, &case).await;
        assert_eq!(
            carried, *expected,
            "case {case:?}: expected the bystander to keep {expected:?}, got {carried:?}"
        );
    }
}

/// RULE: a target domain's ARN resolves through the STORE and not through its form, so an
/// ARN whose target domain this account does not hold — one never minted, one minted for a
/// registration since deleted, or one naming another partition, vendor, Region or account —
/// is refused as not found by all three operations, and a refused write persists nothing.
#[tokio::test]
async fn a_target_domain_arn_the_account_does_not_hold_is_refused() {
    let router = emulator();
    let live_tags = tags(&[("purpose", "pentest")]);
    let (live_id, live) = register_domain(
        &router,
        "us-east-1",
        &json!({
            "targetDomainName": "live.example.com",
            "verificationMethod": VERIFICATION_METHOD_DNS_TXT,
            "tags": live_tags,
        }),
        "the live target domain",
    )
    .await;
    // A second registration, deregistered again, so one row's ARN is one this service
    // really minted for a resource that is now gone.
    let (doomed_id, doomed) = register_domain(
        &router,
        "us-east-1",
        &json!({
            "targetDomainName": "doomed.example.com",
            "verificationMethod": VERIFICATION_METHOD_HTTP_ROUTE,
            "tags": {"purpose": "pentest"},
        }),
        "the deregistered target domain",
    )
    .await;
    // Before the delete the ARN names a resource, so the refusal below is about the
    // resource being gone and not about the ARN form.
    let before = tags_of(&router, &doomed, "before the delete").await;
    assert_eq!(
        before,
        tags(&[("purpose", "pentest")]),
        "case \"before the delete\": expected the doomed domain's tags, got {before:?}"
    );
    let removed = call(
        &router,
        "DeleteTargetDomain",
        &json!({"targetDomainId": doomed_id}),
    )
    .await;
    assert_eq!(
        removed.status, 200,
        "expected DeleteTargetDomain to answer 200, got {} ({}) with {}",
        removed.status, removed.error_code, removed.body
    );

    // The ARN fields are `arn:<partition>:<vendor>:<region>:<account>:<resource>`.
    let (partition, vendor, region, account, resource) = (1, 2, 3, 4, 5);

    // The rows differ along WHY the account holds no target domain under the ARN.
    let rows: Vec<(&str, String)> = vec![
        ("a target domain that was deregistered", doomed.clone()),
        (
            "a target-domain id nothing minted",
            target_domain_arn("us-east-1", "td-00000000-0000-0000-0000-000000000000"),
        ),
        ("another partition", with_field(&live, partition, "aws-cn")),
        ("another vendor", with_field(&live, vendor, "securityhub")),
        ("another Region", with_field(&live, region, "ap-south-1")),
        ("another account", with_field(&live, account, "123456789012")),
        (
            // The id is one the account holds, but not under the agent space's type.
            "the live id under another resource type",
            with_field(&live, resource, &format!("{TAGGING_ARN_KIND}/{live_id}")),
        ),
        (
            "the target-domain type with no id",
            with_field(&live, resource, TARGET_DOMAIN_ARN_KIND),
        ),
    ];

    let (status, code, message) = NOT_FOUND;
    for (case, arn) in rows {
        for (operation, answer) in [
            ("ListTagsForResource", list_tags(&router, &arn).await),
            (
                "TagResource",
                tag_resource(&router, &arn, &tags(&[("added", "by-a-refused-call")])).await,
            ),
            (
                "UntagResource",
                untag_resource(&router, &arn, &["purpose"]).await,
            ),
        ] {
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (status, code),
                "case {case:?}: expected {operation} to refuse {arn:?} with {status} {code}, \
                 got {} ({}) with {}",
                answer.status,
                answer.error_code,
                answer.body
            );
            assert_eq!(
                member(&answer.body, "message").as_deref(),
                Some(message),
                "case {case:?}: expected {operation} to state {message:?}, got {}",
                answer.body
            );
        }

        // The refused calls persisted nothing: the domain the account DOES hold still
        // carries exactly the tags its registration left.
        let carried = tags_of(&router, &live, case).await;
        assert_eq!(
            carried, live_tags,
            "case {case:?}: expected the live target domain to keep {live_tags:?}, got \
             {carried:?}"
        );
    }
}
