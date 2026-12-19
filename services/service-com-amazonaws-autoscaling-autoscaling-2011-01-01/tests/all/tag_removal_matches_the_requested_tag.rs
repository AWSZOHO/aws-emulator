// SPDX-License-Identifier: CC0-1.0

//! Which stored tag a `DeleteTags` request removes, and which key a caller may not ask to
//! have removed at all.
//!
//! The rules under test:
//!
//! 1. A requested tag removes a stored tag only where it MATCHES it: `DeleteTags.Tags` is a
//!    list of `Tag{ResourceId, ResourceType, Key, Value}`, so an entry naming the stored
//!    tag's key with another value removes nothing (and the call still answers 200), while
//!    an entry naming the key alone removes the tag whatever value it holds. An empty value
//!    and an absent one are the same value on this wire.
//! 2. The tag keys in the namespace the service keeps for its own tags (`aws:`) are not a
//!    caller's to remove: such a request is refused with `ValidationError`, naming the key,
//!    and the group's tags are left exactly as they were.
//!
//! What the tables span: the relation between the value a request states and the value the
//! tag holds (absent, equal, different, differently cased, empty against an empty tag), and
//! the shapes a reserved key comes in (the prefix with a service's own suffix, a differently
//! cased prefix, the prefix alone) beside the keys that merely begin like it and are served.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{
    borrowed, emulator, list_members, p, query, tag_value, xml_unescape, REGION,
};

/// The launch template the groups here launch from, seeded by the shared harness.
const LAUNCH_TEMPLATE: &str = "lt-1";

/// The one `ResourceType` a tag of an Auto Scaling group is written and read under.
const GROUP_RESOURCE_TYPE: &str = "auto-scaling-group";

/// The Region's first Availability Zone, from Amazon EC2's own catalog.
fn zone() -> String {
    ec2::availability_zones_in_region(REGION)
        .first()
        .expect("the Region has Availability Zones")
        .zone_name
        .clone()
}

/// Create one group that holds no instances, so every assertion here is about its tags.
async fn given_group(router: &MultiServiceRouter, case: &str, name: &str) {
    let params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("AvailabilityZones.member.1", zone()),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group {name:?} must be created, got {status} with {body}"
    );
}

/// The `Tags.member.1.*` parameters of one requested tag; `value` is `None` for a request
/// that states no `Value` at all.
fn tag_params(group: &str, key: &str, value: Option<&str>) -> Vec<(String, String)> {
    let mut params = vec![
        p("Tags.member.1.ResourceId", group),
        p("Tags.member.1.ResourceType", GROUP_RESOURCE_TYPE),
        p("Tags.member.1.Key", key),
    ];
    if let Some(value) = value {
        params.push(p("Tags.member.1.Value", value));
    }
    params
}

/// Write one tag onto the group and assert the write was served.
async fn given_tag(router: &MultiServiceRouter, case: &str, group: &str, key: &str, value: &str) {
    let params = tag_params(group, key, Some(value));
    let (status, body) = query(router, "CreateOrUpdateTags", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the tag {key:?} must be written, got {status} with {body}"
    );
}

/// POST one `DeleteTags` naming one tag, and answer the status, the error code and the
/// message.
async fn delete_tag(
    router: &MultiServiceRouter,
    group: &str,
    key: &str,
    value: Option<&str>,
) -> (u16, String, String) {
    let params = tag_params(group, key, value);
    let (status, body) = query(router, "DeleteTags", &borrowed(&params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// The `(key, value)` pairs the account's tag read reports, in the order it reports them.
async fn described_tags(router: &MultiServiceRouter, case: &str) -> Vec<(String, String)> {
    let (status, body) = query(router, "DescribeTags", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeTags expected 200, got {status}: {body}"
    );
    list_members(&body, "Tags")
        .into_iter()
        .map(|member| (tag_value(member, "Key"), tag_value(member, "Value")))
        .collect()
}

/// One row of the match table: the value the stored tag holds, the value the request states
/// (`None` for a request that states none), and whether the stored tag is then gone.
struct MatchRow {
    case: &'static str,
    stored: &'static str,
    requested: Option<&'static str>,
    removed: bool,
}

/// A `DeleteTags` entry removes a stored tag only where it matches that tag's key AND, where
/// the request states a `Value`, that tag's value.
#[tokio::test]
async fn delete_tags_removes_only_the_tag_the_request_matches() {
    let rows: &[MatchRow] = &[
        MatchRow {
            case: "the key alone, with no value at all",
            stored: "square",
            requested: None,
            removed: true,
        },
        MatchRow {
            case: "the value the tag holds",
            stored: "square",
            requested: Some("square"),
            removed: true,
        },
        MatchRow {
            case: "a value the tag does not hold",
            stored: "square",
            requested: Some("circle"),
            removed: false,
        },
        MatchRow {
            case: "the tag's value in another case",
            stored: "square",
            requested: Some("SQUARE"),
            removed: false,
        },
        MatchRow {
            case: "an empty value against a tag that holds one",
            stored: "square",
            requested: Some(""),
            removed: false,
        },
        MatchRow {
            case: "an empty value against a tag that holds none",
            stored: "",
            requested: Some(""),
            removed: true,
        },
        MatchRow {
            case: "the key alone against a tag that holds no value",
            stored: "",
            requested: None,
            removed: true,
        },
        MatchRow {
            case: "a value against a tag that holds none",
            stored: "",
            requested: Some("square"),
            removed: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let group = format!("asg-tag-match-{index}");
        given_group(&router, case, &group).await;
        given_tag(&router, case, &group, "shape", row.stored).await;

        let (status, code, message) = delete_tag(&router, &group, "shape", row.requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteTags must answer 200 whether or not it matched, got {status} \
             with {code:?}: {message:?}"
        );
        let held = described_tags(&router, case).await;
        let expected: Vec<(String, String)> = if row.removed {
            Vec::new()
        } else {
            vec![("shape".to_string(), row.stored.to_string())]
        };
        assert_eq!(
            held, expected,
            "case {case:?}: expected the account to hold {expected:?} after the delete, got \
             {held:?}"
        );
    }
}

/// A request that names several tags removes exactly those of them it matches, and leaves
/// the rest: the matching rule is per tag, not per call.
#[tokio::test]
async fn one_call_removes_exactly_the_tags_it_matches() {
    let case = "two keys, one matched by value and one mismatched";
    let (router, _engine) = emulator();
    let group = "asg-tag-batch";
    given_group(&router, case, group).await;
    given_tag(&router, case, group, "shape", "square").await;
    given_tag(&router, case, group, "size", "large").await;

    let params = vec![
        p("Tags.member.1.ResourceId", group),
        p("Tags.member.1.ResourceType", GROUP_RESOURCE_TYPE),
        p("Tags.member.1.Key", "shape"),
        p("Tags.member.1.Value", "circle"),
        p("Tags.member.2.ResourceId", group),
        p("Tags.member.2.ResourceType", GROUP_RESOURCE_TYPE),
        p("Tags.member.2.Key", "size"),
        p("Tags.member.2.Value", "large"),
    ];
    let (status, body) = query(&router, "DeleteTags", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteTags expected 200, got {status}: {body}"
    );
    let held = described_tags(&router, case).await;
    assert_eq!(
        held,
        vec![("shape".to_string(), "square".to_string())],
        "case {case:?}: the mismatched tag must survive and the matched one must be gone, got \
         {held:?}"
    );
}

/// One row of the reserved-key table: the key a caller names, and whether the removal is
/// refused for naming the service's own namespace.
struct ReservedRow {
    case: &'static str,
    key: &'static str,
    refused: bool,
}

/// A caller may not have a tag of the service's own namespace removed, whatever the group
/// carries; a key that merely begins like the prefix is the caller's own.
#[tokio::test]
async fn delete_tags_refuses_a_key_of_the_services_own_namespace() {
    let rows: &[ReservedRow] = &[
        ReservedRow {
            case: "a key of the namespace",
            key: "aws:origin",
            refused: true,
        },
        ReservedRow {
            case: "another service's record in the namespace",
            key: "aws:cloudformation:stack-name",
            refused: true,
        },
        ReservedRow {
            case: "the prefix spelled in another case",
            key: "AWS:origin",
            refused: true,
        },
        ReservedRow {
            case: "the prefix and nothing else",
            key: "aws:",
            refused: true,
        },
        ReservedRow {
            case: "a key that merely begins like the prefix",
            key: "awsome",
            refused: false,
        },
        ReservedRow {
            case: "a key carrying the prefix further along",
            key: "team-aws:origin",
            refused: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, _engine) = emulator();
        let group = format!("asg-reserved-{index}");
        given_group(&router, case, &group).await;
        // The group carries a tag of its own, so a refused call is seen to leave it alone.
        given_tag(&router, case, &group, "shape", "square").await;

        let (status, code, message) = delete_tag(&router, &group, row.key, None).await;
        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the removal of {:?} to be refused, got {status} with \
                 {message:?}",
                row.key
            );
            assert_eq!(
                code, "ValidationError",
                "case {case:?}: expected the ValidationError code, got {code:?}: {message:?}"
            );
            assert_eq!(
                message,
                format!("Your account is not allowed to delete tag {}", row.key),
                "case {case:?}: expected the refusal to name the key, got {message:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: a key of the caller's own must be served, got {status} with \
                 {message:?}"
            );
        }
        let held = described_tags(&router, case).await;
        assert_eq!(
            held,
            vec![("shape".to_string(), "square".to_string())],
            "case {case:?}: the group's own tag must be left exactly as it was, got {held:?}"
        );
    }
}

/// A refused removal leaves every tag of the call in place, including the keys the caller
/// does own: the request is taken as a whole.
#[tokio::test]
async fn a_reserved_key_refuses_the_whole_call() {
    let case = "a reserved key beside a key of the caller's own";
    let (router, _engine) = emulator();
    let group = "asg-reserved-whole";
    given_group(&router, case, group).await;
    given_tag(&router, case, group, "shape", "square").await;

    let params = vec![
        p("Tags.member.1.ResourceId", group),
        p("Tags.member.1.ResourceType", GROUP_RESOURCE_TYPE),
        p("Tags.member.1.Key", "shape"),
        p("Tags.member.2.ResourceId", group),
        p("Tags.member.2.ResourceType", GROUP_RESOURCE_TYPE),
        p("Tags.member.2.Key", "aws:origin"),
    ];
    let (status, body) = query(&router, "DeleteTags", &borrowed(&params)).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the call to be refused whole, got {status}: {body}"
    );
    let held = described_tags(&router, case).await;
    assert_eq!(
        held,
        vec![("shape".to_string(), "square".to_string())],
        "case {case:?}: the refused call must remove none of the tags it named, got {held:?}"
    );
}
