// SPDX-License-Identifier: CC0-1.0

//! The tag namespace AWS keeps for its own services, end to end over the wire.
//!
//! THE RULE: a tag key that OPENS with the reserved `aws:` namespace is not a tag a caller
//! may set on an Amazon EMR resource, so the tagging operation refuses such a key — with the
//! modelled `InvalidRequestException`, the discriminator Amazon EMR publishes for a rejected
//! input parameter, and the sentence that quotes the key and states the namespace — and
//! nothing of the refused request is stored: the resource carries exactly the tags it carried
//! before.
//!
//! The rows differ along what the rule generalises over: the CASE the namespace is spelled
//! in, what follows it (nothing, one segment, a service-managed key's full path), the
//! POSITION of the offending tag in the submitted list, and the resource kind the tags are
//! for. Beside them are the near misses — a key that shares only part of the prefix, or
//! carries it anywhere but at the opening — which are a caller's own keys and are stored
//! and read back unchanged.
//!
//! Every case drives the real HTTP path through the harness `tests/all/job_flow_lifecycle.rs`
//! owns, and a tag set is only ever read back through `DescribeCluster` / `DescribeStudio`.

use serde_json::json;
use service_com_amazonaws_emr_elasticmapreduce::state::RESERVED_TAG_PREFIX;

use crate::job_flow_lifecycle::{assert_refused, kept_alive_request, Emr};
use crate::refusal_messages::message;
use crate::resource_tags::{
    add_tags_ok, assert_tags, create_studio, error_code, pair, tag_list, CLUSTER,
    INVALID_REQUEST_EXCEPTION, STUDIO,
};

/// The discriminator Amazon EMR publishes for an input parameter it will not accept, which
/// a reserved tag key is one of. Spelled out here rather than read from the service, so a
/// drift in the code fails these cases.
const INVALID_INPUT_PARAMETER: &str = "InvalidInputParameter";

/// Keys inside the reserved namespace, spanning the case it is spelled in and what follows
/// it: the namespace alone, one segment, and the full path of a tag Amazon EMR manages
/// itself ("Amazon EMR automatically tags each Amazon EC2 instance it creates with
/// `aws:elasticmapreduce:job-flow-id`", Amazon EMR Management Guide).
const RESERVED_KEYS: [&str; 6] = [
    "aws:",
    "aws:reserved-prefix",
    "aws:elasticmapreduce:job-flow-id",
    "AWS:reserved-prefix",
    "Aws:reserved-prefix",
    "aws:cost-allocation/owner",
];

/// Keys that merely resemble the namespace: the prefix without its colon, a longer word
/// that only begins like it, and the prefix anywhere but at the opening. Every one of them
/// is drawn from the tag character class, so nothing else refuses them.
const NEAR_MISSES: [&str; 4] = ["aws", "awsome", "team:aws:owner", "owner-aws:"];

/// The sentence Amazon EMR refuses a reserved tag key with, spelled out here rather than
/// read from the service.
fn reserved_key_refusal(key: &str) -> String {
    format!("Invalid tag key: '{key}'. Tag keys cannot start with the reserved prefix 'aws:'.")
}

/// THE RULE on `AddTags`: a reserved key is refused for both resource kinds the operation
/// names, wherever it sits in the submitted list, and the resource keeps exactly the tags it
/// had.
#[tokio::test]
async fn a_reserved_tag_key_is_refused_and_nothing_of_the_request_is_stored() {
    assert_eq!(
        RESERVED_TAG_PREFIX, "aws:",
        "case \"the namespace\": the service must keep the namespace these cases state, got \
         {RESERVED_TAG_PREFIX:?}"
    );

    let emr = Emr::new();
    let cluster = emr.run_job_flow(kept_alive_request("reserved-tags")).await;
    let studio = create_studio(&emr, "reserved-tags-studio").await;
    // A tag both resources carry throughout, so every refusal below is a rejected tag
    // rather than a blanket refusal of the operation.
    let held = [pair("stack", Some("Prod"))];
    for resource_id in [&cluster, &studio] {
        add_tags_ok(&emr, "the held tag", resource_id, &held).await;
    }

    for key in RESERVED_KEYS {
        // Where the offending tag sits in the list: the rule is about the key, not its
        // position, and a list is judged in the order the request sent it.
        let lists = [
            ("alone", tag_list(&[pair(key, Some("x"))])),
            (
                "behind an ordinary tag",
                tag_list(&[pair("team", Some("data")), pair(key, Some("x"))]),
            ),
            (
                "in front of an ordinary tag",
                tag_list(&[pair(key, Some("x")), pair("team", Some("data"))]),
            ),
            ("with no value at all", tag_list(&[pair(key, None)])),
        ];
        for (placement, tags) in lists {
            for (kind, resource_id) in [(CLUSTER, &cluster), (STUDIO, &studio)] {
                let case = format!("the key {key:?} {placement} on a {kind}");
                let (status, payload) = emr
                    .call(
                        "AddTags",
                        json!({ "ResourceId": resource_id, "Tags": tags.clone() }),
                    )
                    .await;
                assert_refused(&case, status, &payload, INVALID_REQUEST_EXCEPTION);
                assert_eq!(
                    message(&case, &payload),
                    reserved_key_refusal(key),
                    "case {case:?}: unexpected message in {payload}"
                );
                assert_eq!(
                    error_code(&payload).as_deref(),
                    Some(INVALID_INPUT_PARAMETER),
                    "case {case:?}: expected the rejected-parameter code, got {payload}"
                );
            }
        }
    }

    // Every refusal above left both resources carrying exactly the tag they were given.
    for (kind, resource_id) in [(CLUSTER, &cluster), (STUDIO, &studio)] {
        assert_tags(
            &emr,
            &format!("the held {kind} after the refusals"),
            kind,
            resource_id,
            &held,
        )
        .await;
    }
}

/// THE OTHER HALF of the rule: a key that only resembles the namespace is a caller's own, so
/// it is stored and read back unchanged on both resource kinds — and so is a key of the
/// namespace itself when the SERVICE is what sets it, which is why a cluster's own launch
/// carries the `aws:cloudformation:*` records CloudFormation stamps on what it provisions.
#[tokio::test]
async fn a_key_that_only_resembles_the_namespace_is_a_callers_own_tag() {
    let emr = Emr::new();
    let cluster = emr.run_job_flow(kept_alive_request("near-miss-tags")).await;
    let studio = create_studio(&emr, "near-miss-tags-studio").await;

    let tags: Vec<_> = NEAR_MISSES
        .iter()
        .map(|key| pair(key, Some("kept")))
        .collect();
    for (kind, resource_id) in [(CLUSTER, &cluster), (STUDIO, &studio)] {
        let case = format!("the near misses on a {kind}");
        add_tags_ok(&emr, &case, resource_id, &tags).await;
        assert_tags(&emr, &case, kind, resource_id, &tags).await;
    }

    // A refused `AddTags` does not stop the next one: the surface still takes a caller's own
    // tag after it, and the resource reports the merged set.
    let case = "a tag after a refusal";
    let (status, payload) = emr
        .call(
            "AddTags",
            json!({
                "ResourceId": &cluster,
                "Tags": tag_list(&[pair("aws:owner", Some("x"))]),
            }),
        )
        .await;
    assert_refused(case, status, &payload, INVALID_REQUEST_EXCEPTION);
    let mut merged = tags.clone();
    merged.push(pair("after", Some("the refusal")));
    add_tags_ok(&emr, case, &cluster, &merged[tags.len()..]).await;
    assert_tags(&emr, case, CLUSTER, &cluster, &merged).await;
}

/// The tags a LAUNCH carries are not a caller's tagging request: `RunJobFlow$Tags` is also how
/// the records a provisioning service keeps about the cluster travel (CloudFormation stamps
/// its `aws:cloudformation:*` provenance tags through it), which is the namespace being used
/// for what it exists for. So a launch stores what it carries, reserved keys included, and
/// `DescribeCluster` reports them — the refusal above is the TAGGING request's rule.
#[tokio::test]
async fn a_launch_stores_the_tags_the_cluster_is_provisioned_with() {
    let emr = Emr::new();

    let kept = [
        pair("team", Some("data")),
        pair("aws", Some("not-reserved")),
        pair("aws:cloudformation:stack-name", Some("a-stack")),
    ];
    let mut request = kept_alive_request("launch-with-provisioned-tags");
    request["Tags"] = tag_list(&kept);
    let cluster = emr.run_job_flow(request).await;
    assert_tags(&emr, "the launch's own tags", CLUSTER, &cluster, &kept).await;
}
