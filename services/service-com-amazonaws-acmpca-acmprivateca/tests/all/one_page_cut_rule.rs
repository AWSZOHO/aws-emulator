// SPDX-License-Identifier: CC0-1.0

//! The one page-cut rule every listing of ONE private CA's items follows, driven over the
//! wire through ALL FOUR of them: `ListTags`, `ListPermissions`,
//! `ListCertificateAuthorityReplicas` and `ListCertificateAuthorityAssociations`.
//!
//! The rule under test: such a listing reports the CA's items in one total order, resumes a
//! page at the first item sorting strictly after the cursor the previous page minted,
//! carries at most as many items as the caller's `MaxResults` asks for (the ceiling the
//! listing publishes when the request names none), and carries a `NextToken` exactly when
//! items were left beyond the page — so walking the pages of any of the four yields every
//! item the CA holds, once, in order.
//!
//! The harness — the router, the signed request and the success helper — is the one
//! `private_ca_lifecycle` drives the rest of this service with.

use serde_json::{json, Value};

use crate::private_ca_lifecycle::{
    active_ca, replicas_once_settled, service_affiliated_ca, string, Emulator, ACCOUNT, REGION,
};

/// The Regions the primary CA this suite builds is replicated into (`AwsRegion`, pattern
/// ^([a-z]+-){2,3}\d+$), listed here in no particular order: a listing reports them in its
/// own.
const REPLICA_REGIONS: [&str; 4] = ["us-west-2", "ap-southeast-1", "us-east-1", "eu-central-1"];

/// The accounts the primary CA is granted to (`AccountId`, len 12..12, pattern ^[0-9]+$).
const SOURCE_ACCOUNTS: [&str; 4] = [
    "000000000004",
    "000000000002",
    "000000000003",
    "000000000001",
];

/// The tag keys the primary CA holds.
const TAG_KEYS: [&str; 4] = ["delta", "alpha", "charlie", "bravo"];

/// The resources the service-affiliated CA this suite builds is associated with.
const ASSOCIATED_RESOURCES: [&str; 4] = ["delta", "bravo", "alpha", "charlie"];

/// Every `ActionType` member the model declares
/// (`smithy_query(query="shape",shape="ActionType")`); a grant names all of them.
const ACTIONS: [&str; 3] = ["IssueCertificate", "GetCertificate", "ListPermissions"];

/// "At this time, the only valid principal is acm.amazonaws.com"
/// (`CreatePermissionRequest$Principal`).
const PRINCIPAL: &str = "acm.amazonaws.com";

/// The ceiling a listing of this service that publishes no smaller one of its own cuts a
/// page by, which is also what a request naming no `MaxResults` gets: the maximum the model
/// allows for `MaxResults` (`MaxResults`, `range 1..1000`).
const CEILING: i64 = 1_000;

/// One paginated read of a single private CA's items, as a test drives it: the operation
/// that cuts and resumes its pages, the output member the page arrives in, the member that
/// identifies one item within it, the request that addresses the CA whose items it reports,
/// and the keys that CA holds in the order the listing reports them.
struct Listing {
    operation: &'static str,
    items_member: &'static str,
    key_member: &'static str,
    request: Value,
    held: Vec<String>,
}

/// One page of `listing`: the keys it reports, in page order, and the cursor it minted.
async fn page_of(
    emulator: &Emulator,
    case: &str,
    listing: &Listing,
    max_results: Option<i64>,
    next_token: Option<&str>,
) -> (Vec<String>, Option<String>) {
    let mut body = listing.request.clone();
    if let Some(max) = max_results {
        body["MaxResults"] = json!(max);
    }
    if let Some(token) = next_token {
        body["NextToken"] = json!(token);
    }
    let answer = emulator.ok(case, listing.operation, &body).await;
    let keys = answer
        .get(listing.items_member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected {} to report a {} list, got {answer:?}",
                listing.operation, listing.items_member
            )
        })
        .iter()
        .map(|item| string(item, listing.key_member, case))
        .collect();
    let token = answer.get("NextToken").map(|value| {
        value
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: NextToken is a string, got {answer:?}"))
            .to_string()
    });
    (keys, token)
}

/// `keys` sorted the way a listing of this service reports its items: ascending by the key
/// a cursor names, which is what makes "the items sorting after this one" well defined.
fn in_listing_order(keys: &[&str]) -> Vec<String> {
    let mut ordered: Vec<String> = keys.iter().map(|key| (*key).to_string()).collect();
    ordered.sort();
    ordered
}

/// All four listings of one private CA's items cut their pages by the ONE shared rule: a
/// page holds at most the number of items asked for, carries a cursor exactly when items
/// were left beyond it, and the pages of a walk concatenate to every item the CA holds,
/// each exactly once and in the listing's own order.
///
/// The rows span what the rule generalises over: the listing (all four of them, which
/// between them key their items on a single string, an optional string and a pair of
/// strings) crossed with the page size — the lower bound of `MaxResults`' `range 1..1000`,
/// sizes that divide and that do not divide the items held, the ceiling itself, and no
/// `MaxResults` at all.
#[tokio::test]
async fn every_per_ca_listing_cuts_its_page_by_the_one_shared_rule() {
    let emulator = Emulator::new();
    let case = "page-cut";

    // A primary CA holding items for three of the four listings: replicas in four Regions,
    // four grants and four tags.
    let (primary, _) = active_ca(&emulator, "page-cut-primary").await;
    emulator
        .ok(
            case,
            "BatchCreateCertificateAuthorityReplica",
            &json!({
                "CertificateAuthorityArn": primary,
                "Replicas": REPLICA_REGIONS
                    .iter()
                    .map(|region| json!({
                        "ReplicaRegion": region,
                        "IdempotencyToken": format!("page-cut-{region}"),
                    }))
                    .collect::<Vec<Value>>(),
            }),
        )
        .await;
    replicas_once_settled(&emulator, case, &primary).await;
    for source_account in SOURCE_ACCOUNTS {
        emulator
            .ok(
                case,
                "CreatePermission",
                &json!({
                    "CertificateAuthorityArn": primary,
                    "Principal": PRINCIPAL,
                    "SourceAccount": source_account,
                    "Actions": ACTIONS,
                }),
            )
            .await;
    }
    emulator
        .ok(
            case,
            "TagCertificateAuthority",
            &json!({
                "CertificateAuthorityArn": primary,
                "Tags": TAG_KEYS
                    .iter()
                    .map(|key| json!({"Key": key, "Value": "paged"}))
                    .collect::<Vec<Value>>(),
            }),
        )
        .await;

    // And a service-affiliated CA for the fourth: only such a CA is associated with
    // resources.
    let affiliated = service_affiliated_ca(&emulator, "page-cut-affiliated", "ACM").await;
    let associated: Vec<String> = ASSOCIATED_RESOURCES
        .iter()
        .map(|name| format!("arn:aws:es:{REGION}:{ACCOUNT}:domain/{name}"))
        .collect();
    for resource in &associated {
        emulator
            .ok(
                case,
                "CreateCertificateAuthorityAssociation",
                &json!({
                    "CertificateAuthorityArn": affiliated,
                    "AssociatedResourceArn": resource,
                }),
            )
            .await;
    }

    let listings = [
        Listing {
            operation: "ListTags",
            items_member: "Tags",
            key_member: "Key",
            request: json!({"CertificateAuthorityArn": primary}),
            held: in_listing_order(&TAG_KEYS),
        },
        Listing {
            operation: "ListPermissions",
            items_member: "Permissions",
            key_member: "SourceAccount",
            request: json!({"CertificateAuthorityArn": primary}),
            held: in_listing_order(&SOURCE_ACCOUNTS),
        },
        Listing {
            operation: "ListCertificateAuthorityReplicas",
            items_member: "Replicas",
            key_member: "Region",
            request: json!({"CertificateAuthorityArn": primary}),
            held: in_listing_order(&REPLICA_REGIONS),
        },
        Listing {
            operation: "ListCertificateAuthorityAssociations",
            items_member: "Associations",
            key_member: "AssociatedResourceArn",
            request: json!({"CertificateAuthorityArn": affiliated}),
            held: in_listing_order(
                &associated
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<&str>>(),
            ),
        },
    ];

    for listing in &listings {
        for max_results in [None, Some(1_i64), Some(2), Some(3), Some(CEILING)] {
            let case = format!("{} at MaxResults {max_results:?}", listing.operation);
            let limit = usize::try_from(max_results.unwrap_or(CEILING))
                .expect("a page size is a positive count");

            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0_usize;
            loop {
                let (keys, next) = page_of(&emulator, &case, listing, max_results, token.as_deref())
                    .await;
                pages += 1;
                assert!(
                    !keys.is_empty() && keys.len() <= limit,
                    "case {case:?}: expected page {pages} to hold 1..={limit} items, got {keys:?}"
                );
                walked.extend(keys.iter().cloned());
                // A cursor is minted exactly where items were left beyond this page, and it
                // is the LAST key the page reported that the next one resumes after.
                let left = listing.held.len() - walked.len();
                assert_eq!(
                    next.is_some(),
                    left > 0,
                    "case {case:?}: with {left} item(s) left beyond page {pages}, expected \
                     a NextToken to be minted: {}, got {next:?}",
                    left > 0
                );
                token = next;
                if token.is_none() {
                    break;
                }
                assert!(
                    pages <= listing.held.len(),
                    "case {case:?}: paging must terminate, still paging after {pages} page(s)"
                );
            }

            assert_eq!(
                walked, listing.held,
                "case {case:?}: expected the pages to concatenate to {:?}, got {walked:?}",
                listing.held
            );
            let expected_pages = listing.held.len().div_ceil(limit);
            assert_eq!(
                pages, expected_pages,
                "case {case:?}: expected {expected_pages} page(s) over {} items, took {pages}",
                listing.held.len()
            );
        }
    }
}
