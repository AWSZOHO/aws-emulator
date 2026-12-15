// SPDX-License-Identifier: CC0-1.0

//! Which STATUS CLASS each refusal of Macie's tag plane belongs to, over all three
//! operations that share the `/tags/{resourceArn}` route.
//!
//! The rule under test: the resource-tagging layer in front of this service decides the
//! status class by WHERE the call failed, not by the fact that a caller made it. A
//! `resourceArn` the layer cannot read as an ARN is a refusal of the value itself, so it is
//! the client-input class (HTTP 400, `BadRequestException`); an ARN the layer read and
//! resolved to NO resource of the addressed region is a well-formed request about a resource
//! that is not there, so it is the not-found class (HTTP 404, `NotFoundException`); and an
//! ARN that resolves is served. Both sentences are fixed text, so neither refusal reports a
//! value the caller sent.
//!
//! Each case drives the production `MultiServiceRouter` through the harness
//! `macie_session_and_custom_data_identifiers` builds, so what is pinned is the HTTP
//! behaviour over the wire rather than a handler called directly. The rows differ along what
//! the rule generalises over: which of the three operations is called, how a value fails
//! (no ARN fields at all, too few, another scheme, an empty required field / an id nothing
//! carries, a resource of another region, a resource type this service mints none of,
//! another vendor's ARN, a region Macie was never enabled in), which kind of Macie resource
//! is addressed, and whether the signing region holds a Macie session.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::macie_session_and_custom_data_identifiers::{
    call_in, emulator, enable_in, error_code, error_message,
};

/// The region every case signs for, and which holds a Macie session.
const REGION: &str = "us-west-2";

/// A second region with its own session, for the rows that address a resource of another
/// region.
const OTHER_REGION: &str = "eu-west-1";

/// A region no case enables Macie in, for the row that addresses a resource there.
const UNENABLED_REGION: &str = "ap-south-1";

/// The fixed sentence the layer refuses an ARN it resolved to no resource with, and the wire
/// code it carries. Spelled out here rather than read from the crate, so a change to either
/// side is a failure rather than a tautology.
const NOT_FOUND: (u16, &str, &str) = (404, "NotFoundException", "Resource was not found");

/// The same for a `resourceArn` the layer cannot read as an ARN: a different class, so a
/// client can tell "this string is not an ARN" from "that ARN names nothing".
const BAD_REQUEST: (u16, &str, &str) = (
    400,
    "BadRequestException",
    "Invalid input resource arn: bad syntax",
);

/// The `resourceArn` written into the non-greedy `@httpLabel` the three operations address a
/// resource by: the ARN carries both `:` and `/`, so every character outside the unreserved
/// set is percent-encoded.
fn label(resource_arn: &str) -> String {
    ::percent_encoding::utf8_percent_encode(resource_arn, ::percent_encoding::NON_ALPHANUMERIC)
        .to_string()
}

/// The three operations of the tag plane, each as the request its own `@http` binding
/// describes.
#[derive(Debug, Clone, Copy)]
enum Operation {
    List,
    Tag,
    Untag,
}

impl Operation {
    /// The modelled name of this operation, for the case a failure names.
    fn name(self) -> &'static str {
        match self {
            Self::List => "ListTagsForResource",
            Self::Tag => "TagResource",
            Self::Untag => "UntagResource",
        }
    }

    /// Call this operation in `region` against `resource_arn`.
    async fn call(
        self,
        router: &MultiServiceRouter,
        region: &str,
        resource_arn: &str,
    ) -> (u16, Value) {
        let path = format!("/tags/{}", label(resource_arn));
        match self {
            Self::List => call_in(router, region, "GET", &path, "").await,
            Self::Tag => {
                call_in(
                    router,
                    region,
                    "POST",
                    &path,
                    &json!({ "tags": { "owner": "security" } }).to_string(),
                )
                .await
            }
            Self::Untag => {
                let uri = format!("{path}?tagKeys=owner");
                call_in(router, region, "DELETE", &uri, "").await
            }
        }
    }

    /// The status this operation answers a call it serves with: `ListTagsForResource` reports
    /// a map, the two mutations answer the modelled empty 204.
    fn served_status(self) -> u16 {
        match self {
            Self::List => 200,
            Self::Tag | Self::Untag => 204,
        }
    }

    /// Every operation of the plane, so each row is asserted over all three.
    fn all() -> [Self; 3] {
        [Self::List, Self::Tag, Self::Untag]
    }
}

/// Mint one findings filter in `region`, as the ARN a tagging call addresses it by.
async fn filter(router: &MultiServiceRouter, region: &str, seed: usize, case: &str) -> String {
    let (status, reply) = call_in(
        router,
        region,
        "POST",
        "/findingsfilters",
        &json!({
            "action": "NOOP",
            "name": format!("filter-{seed}"),
            "findingCriteria": { "criterion": {} },
            "tags": { "owner": "platform" },
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: minting a filter must answer 200, got {status} with {reply:?}"
    );
    reply["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create must report an arn, got {reply:?}"))
        .to_string()
}

/// One addressed `resourceArn` and the class every operation of the plane answers it in.
struct Row {
    case: &'static str,
    resource_arn: String,
    expected: (u16, &'static str, &'static str),
}

/// Every refusal of the tag plane answers in the status class of what failed, whichever of
/// the three operations is called.
#[tokio::test]
async fn each_tag_plane_refusal_answers_in_the_status_class_of_what_failed() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;
    enable_in(&router, OTHER_REGION, "{}").await;

    let elsewhere = filter(&router, OTHER_REGION, 1, "a filter of another region").await;
    let account = ::engine::emulator_account_id();

    let rows: Vec<Row> = vec![
        Row {
            case: "a bare resource id, which is no ARN",
            resource_arn: "227efdf0-148e-4858-839b-30b9a4d4cf77".to_string(),
            expected: BAD_REQUEST,
        },
        Row {
            case: "an ARN cut short",
            resource_arn: "arn:aws:macie2".to_string(),
            expected: BAD_REQUEST,
        },
        Row {
            case: "another scheme",
            resource_arn: format!("urn:aws:macie2:{REGION}:{account}:member/111122223333"),
            expected: BAD_REQUEST,
        },
        Row {
            case: "an ARN whose resource field is empty",
            resource_arn: format!("arn:aws:macie2:{REGION}:{account}:"),
            expected: BAD_REQUEST,
        },
        Row {
            case: "an id no custom data identifier of the region carries",
            resource_arn: format!(
                "arn:aws:macie2:{REGION}:{account}:custom-data-identifier/\
                 00000000-0000-0000-0000-000000000000"
            ),
            expected: NOT_FOUND,
        },
        Row {
            case: "an id no findings filter of the region carries",
            resource_arn: format!("arn:aws:macie2:{REGION}:{account}:findings-filter/nothing-here"),
            expected: NOT_FOUND,
        },
        Row {
            case: "an id no allow list of the region carries",
            resource_arn: format!("arn:aws:macie2:{REGION}:{account}:allow-list/nothing-here"),
            expected: NOT_FOUND,
        },
        Row {
            case: "a resource of another region",
            resource_arn: elsewhere,
            expected: NOT_FOUND,
        },
        Row {
            case: "a resource type this service mints no ARN for",
            resource_arn: format!("arn:aws:macie2:{REGION}:{account}:nothing-of-the-kind/abc123"),
            expected: NOT_FOUND,
        },
        Row {
            case: "another vendor's ARN, which parses and names nothing here",
            resource_arn: "arn:aws:s3:::a-bucket/an-object".to_string(),
            expected: NOT_FOUND,
        },
        Row {
            case: "a resource of a region where Macie was never enabled",
            resource_arn: format!(
                "arn:aws:macie2:{UNENABLED_REGION}:{account}:findings-filter/nothing-here"
            ),
            expected: NOT_FOUND,
        },
    ];

    for row in &rows {
        let (status_expected, code, sentence) = row.expected;
        for operation in Operation::all() {
            let name = operation.name();
            let (status, reply) = operation.call(&router, REGION, &row.resource_arn).await;
            assert_eq!(
                status, status_expected,
                "case {:?} on {name}: expected status {status_expected}, got {status} \
                 with {reply:?}",
                row.case
            );
            assert_eq!(
                error_code(&reply),
                code,
                "case {:?} on {name}: expected the error code {code:?}, got {reply:?}",
                row.case
            );
            assert_eq!(
                error_message(&reply),
                sentence,
                "case {:?} on {name}: expected the sentence {sentence:?}, got {reply:?}",
                row.case
            );
        }
    }
}

/// The same plane SERVES an ARN that resolves, in the region that holds the resource — so
/// the refusals above rest on the ARN resolving to nothing and not on the route.
///
/// The rows are the regions a call can be signed for: the one holding the resource, and one
/// holding a session but not that resource.
#[tokio::test]
async fn an_arn_that_resolves_is_served_in_the_region_that_holds_the_resource() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;
    enable_in(&router, OTHER_REGION, "{}").await;

    let held = filter(&router, REGION, 0, "a filter of this region").await;

    for operation in Operation::all() {
        let name = operation.name();
        let (status, reply) = operation.call(&router, REGION, &held).await;
        assert_eq!(
            status,
            operation.served_status(),
            "case \"the region holding the resource\" on {name}: expected {}, got \
             {status} with {reply:?}",
            operation.served_status()
        );

        // The SAME ARN, addressed from a region that holds a session but not this
        // resource, resolves to nothing there.
        let (status, reply) = operation.call(&router, OTHER_REGION, &held).await;
        let (status_expected, code, sentence) = NOT_FOUND;
        assert_eq!(
            status, status_expected,
            "case \"another region's endpoint\" on {name}: expected \
             {status_expected}, got {status} with {reply:?}"
        );
        assert_eq!(
            error_code(&reply),
            code,
            "case \"another region's endpoint\" on {name}: expected {code:?}, got \
             {reply:?}"
        );
        assert_eq!(
            error_message(&reply),
            sentence,
            "case \"another region's endpoint\" on {name}: expected {sentence:?}, got \
             {reply:?}"
        );
    }
}
