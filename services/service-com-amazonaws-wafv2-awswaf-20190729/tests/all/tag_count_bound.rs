// SPDX-License-Identifier: CC0-1.0

//! The per-resource TAG COUNT bound, end to end over the wire.
//!
//! "You can specify one or more tags to add to each Amazon Web Services resource,
//! up to 50 tags for a resource" (`TagResource`'s own doc), so the RULE these suites
//! assert is: a request whose tags would take one resource past that number is
//! refused as a TAGGING failure — 400 `WAFTagOperationException` carrying the
//! two-sentence tagging message — wherever a request supplies tags, and nothing of it
//! is stored. It is not the account's entity quota
//! (`WAFLimitsExceededException`, "the maximum number of WebACL objects that you can
//! create for an Amazon Web Services account"): what the caller corrects is the tag
//! set it sent, and the two refusals share HTTP 400, so the error type and its
//! sentence are all that tell them apart.
//!
//! Each suite drives that over a TABLE spanning the class rather than one request:
//! the rows differ in the operation that supplies the tags (the tagging operation
//! and each of the four creates that take a `TagList`), in HOW the bound is passed
//! (one request past it, a request far past it, and a second request that adds one
//! tag to a resource already holding the full number), and in what counts towards it
//! (a key the resource already carries adds no tag, and a key named twice in one
//! request is one tag), crossed with both scopes for the tagging operation.
//!
//! The reserved-key refusal of the same exception type, and the collection a listing
//! reports, are spanned by [`crate::resource_tagging`]. Every call goes through the
//! router's front door with the harness in [`crate::web_acl_lifecycle`], so what
//! these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    MAX_TAGS_PER_RESOURCE, SCOPE_CLOUDFRONT, SCOPE_REGIONAL,
};

use crate::permission_policy::error_message;
use crate::resource_tagging::{listed_tags, taggable_resources};
use crate::web_acl_lifecycle::{create_ip_set, Waf};

/// `WAFTagOperationException`'s sentence for a request past the per-resource tag
/// count, as recorded from WAF: the sentence WAF states for the class, then the one
/// the tagging operation it delegates to returned, separated by a newline. Spelled
/// out here independently of the service's own constant, so this suite pins the text
/// and not merely its reuse.
const TAG_COUNT_EXCEEDED: &str = "An error occurred during the tagging operation. \
     Retry your request.\nError message returned by the tagging operation: The \
     request exceeds the maximum allowed number of tags allowed per resource.";

/// `count` tags under distinct keys, numbered from `first`, each with the same
/// value.
fn numbered_tags(first: usize, count: usize) -> Value {
    Value::Array(
        (first..first + count)
            .map(|index| json!({ "Key": format!("key-{index}"), "Value": "v" }))
            .collect(),
    )
}

/// [`numbered_tags`] with the FIRST key named a second time at the end: a list one
/// element longer than the bound that still names only as many distinct keys as the
/// bound allows, because "you can use a tag key to describe a category of
/// information" (`Tag$Key`) and a key named twice is one tag.
fn numbered_tags_repeating_a_key(count: usize) -> Value {
    let mut tags = numbered_tags(0, count)
        .as_array()
        .cloned()
        .unwrap_or_default();
    tags.push(json!({ "Key": "key-0", "Value": "again" }));
    Value::Array(tags)
}

/// A create per taggable kind: the operation and a body builder taking the name to
/// create under, the scope and the `Tags` to carry.
struct Create {
    /// What the case is called, and the operation it calls.
    operation: &'static str,
    /// The request body, for a name, a scope and a `TagList`.
    body: fn(&str, &str, Value) -> Value,
}

/// The four creates that take a `TagList` — the resource kinds WAF tags ("web ACLs,
/// rule groups, IP sets, and regex pattern sets", `TagResource`'s own doc).
const CREATES: &[Create] = &[
    Create {
        operation: "CreateIPSet",
        body: |name, scope, tags| {
            json!({
                "Name": name,
                "Scope": scope,
                "IPAddressVersion": "IPV4",
                "Addresses": ["10.0.0.0/8"],
                "Tags": tags,
            })
        },
    },
    Create {
        operation: "CreateWebACL",
        body: |name, scope, tags| {
            json!({
                "Name": name,
                "Scope": scope,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": {
                    "SampledRequestsEnabled": true,
                    "CloudWatchMetricsEnabled": true,
                    "MetricName": name,
                },
                "Tags": tags,
            })
        },
    },
    Create {
        operation: "CreateRuleGroup",
        body: |name, scope, tags| {
            json!({
                "Name": name,
                "Scope": scope,
                "Capacity": 10,
                "Rules": [],
                "VisibilityConfig": {
                    "SampledRequestsEnabled": true,
                    "CloudWatchMetricsEnabled": true,
                    "MetricName": name,
                },
                "Tags": tags,
            })
        },
    },
    Create {
        operation: "CreateRegexPatternSet",
        body: |name, scope, tags| {
            json!({
                "Name": name,
                "Scope": scope,
                "RegularExpressionList": [{ "RegexString": "^/admin" }],
                "Tags": tags,
            })
        },
    },
];

/// The tagging operation refuses a request past the bound as a tagging failure, and
/// stores nothing: the request that fills the collection is accepted, each row past
/// it is refused with the two-sentence message, and the resource keeps exactly the
/// tags it had.
#[tokio::test]
async fn tagging_past_the_bound_is_a_tag_operation_failure() {
    for scope in [SCOPE_REGIONAL, SCOPE_CLOUDFRONT] {
        let waf = Waf::new();
        let (_id, arn, _lock) = create_ip_set(&waf, scope, "tag-count-ips").await;

        // The published bound, in one request.
        waf.ok(
            "TagResource",
            json!({ "ResourceARN": &arn, "Tags": numbered_tags(0, MAX_TAGS_PER_RESOURCE) }),
        )
        .await;
        let filled = listed_tags(&waf, &arn).await;
        assert_eq!(
            filled.len(),
            MAX_TAGS_PER_RESOURCE,
            "case {scope:?}: the resource must carry the tags that filled the \
             collection, got {filled:?}"
        );

        // One tag past the bound, and a whole second collection past it: both are
        // the same failure, because what they exceed is the number of tags the
        // resource may carry.
        for (case, request_tags) in [
            ("one tag past the bound", numbered_tags(MAX_TAGS_PER_RESOURCE, 1)),
            (
                "a whole second collection past the bound",
                numbered_tags(MAX_TAGS_PER_RESOURCE, MAX_TAGS_PER_RESOURCE),
            ),
        ] {
            let case = format!("{scope}: {case}");
            let refused = waf
                .refused(
                    "TagResource",
                    json!({ "ResourceARN": &arn, "Tags": request_tags }),
                    "WAFTagOperationException",
                    &case,
                )
                .await;
            assert_eq!(
                error_message(&refused),
                TAG_COUNT_EXCEEDED,
                "case {case:?}: the refusal must carry the tagging message, got {refused}"
            );
            let after = listed_tags(&waf, &arn).await;
            assert_eq!(
                after, filled,
                "case {case:?}: a refused tagging must store nothing, got {after:?}"
            );
        }

        // What counts towards the bound is the resource's distinct KEYS: replacing
        // the value of a key the resource already holds adds no tag, so it is
        // accepted on a full resource.
        waf.ok(
            "TagResource",
            json!({ "ResourceARN": &arn, "Tags": [{ "Key": "key-0", "Value": "replaced" }] }),
        )
        .await;
        let replaced = listed_tags(&waf, &arn).await;
        assert_eq!(
            replaced.len(),
            MAX_TAGS_PER_RESOURCE,
            "case {scope:?}: replacing a value must add no tag, got {replaced:?}"
        );
    }
}

/// Every create that takes a `TagList` applies the same bound and the same refusal:
/// a create carrying more tags than one resource may hold is refused as a tagging
/// failure and creates nothing, while one carrying exactly the bound is created and
/// lists every tag it was given.
#[tokio::test]
async fn every_create_that_takes_tags_applies_the_same_bound() {
    let waf = Waf::new();
    for create in CREATES {
        let case = format!("{} one tag past the bound", create.operation);
        let refused = waf
            .refused(
                create.operation,
                (create.body)(
                    "tag-count-refused",
                    SCOPE_REGIONAL,
                    numbered_tags(0, MAX_TAGS_PER_RESOURCE + 1),
                ),
                "WAFTagOperationException",
                &case,
            )
            .await;
        assert_eq!(
            error_message(&refused),
            TAG_COUNT_EXCEEDED,
            "case {case:?}: the refusal must carry the tagging message, got {refused}"
        );

        // Nothing was created under that name: the same create succeeds now with a
        // collection exactly at the bound, which it could not if the refused one had
        // stored a resource (a duplicate name is refused).
        let created = waf
            .ok(
                create.operation,
                (create.body)(
                    "tag-count-refused",
                    SCOPE_REGIONAL,
                    numbered_tags(0, MAX_TAGS_PER_RESOURCE),
                ),
            )
            .await;
        let arn = created["Summary"]["ARN"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create must answer an ARN, got {created}"))
            .to_string();
        let listed = listed_tags(&waf, &arn).await;
        assert_eq!(
            listed.len(),
            MAX_TAGS_PER_RESOURCE,
            "case {case:?}: a create at the bound must store every tag it was given, \
             got {listed:?}"
        );

        // A list one element LONGER than the bound that names a key twice is inside
        // it: what the bound counts is the tags the resource ends up carrying.
        let case = format!("{} a list past the bound repeating a key", create.operation);
        let created = waf
            .ok(
                create.operation,
                (create.body)(
                    "tag-count-repeated",
                    SCOPE_REGIONAL,
                    numbered_tags_repeating_a_key(MAX_TAGS_PER_RESOURCE),
                ),
            )
            .await;
        let arn = created["Summary"]["ARN"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create must answer an ARN, got {created}"))
            .to_string();
        let listed = listed_tags(&waf, &arn).await;
        assert_eq!(
            listed.len(),
            MAX_TAGS_PER_RESOURCE,
            "case {case:?}: a key named twice must count once, got {listed:?}"
        );
    }
}

/// The bound is per RESOURCE: filling one resource's collection leaves every other
/// taggable resource free to take its own full collection.
#[tokio::test]
async fn the_bound_is_per_resource() {
    let waf = Waf::new();
    let resources = taggable_resources(&waf, SCOPE_REGIONAL).await;
    for (kind, arn) in &resources {
        waf.ok(
            "TagResource",
            json!({ "ResourceARN": arn, "Tags": numbered_tags(0, MAX_TAGS_PER_RESOURCE) }),
        )
        .await;
        let listed = listed_tags(&waf, arn).await;
        assert_eq!(
            listed.len(),
            MAX_TAGS_PER_RESOURCE,
            "case {kind:?}: each resource carries its own full collection, got {listed:?}"
        );
    }
    // And each of them refuses the next tag on its own account.
    for (kind, arn) in &resources {
        let case = format!("{kind} past its own bound");
        waf.refused(
            "TagResource",
            json!({
                "ResourceARN": arn,
                "Tags": numbered_tags(MAX_TAGS_PER_RESOURCE, 1),
            }),
            "WAFTagOperationException",
            &case,
        )
        .await;
    }
}
