// SPDX-License-Identifier: CC0-1.0

//! The addresses the extension CATALOG publishes: the ARN of a published extension, and the
//! address its documentation is announced at.
//!
//! Two rules, both about a resource the SERVICE publishes rather than one an account owns:
//!
//! * an extension's ARN names a partition-wide, service-published resource — the `Extension`
//!   resource is annotated `noRegion`, so the Region field is empty, and the account field
//!   carries the published-resource token rather than this emulator's account id, which is
//!   the one other value the modelled `Arn` pattern admits there;
//! * a URL this service announces for a caller to FETCH is rooted at the endpoint the
//!   request reached this emulator on, never at a host this emulator does not serve.
//!
//! The rows span the whole catalog and, for the announced address, the forms a client's
//! endpoint takes: an address literal with a port, a name with a port, and a host of AWS's
//! own — which is a caller that resolves AWS's hostnames and is answered the address this
//! process itself is served at.

use serde_json::Value;

use crate::harness::{call, call_reaching, emulator, ACCOUNT, REGION};

/// The ARN fields of a published extension, as the model's `Arn` pattern lays them out:
/// `arn:<partition>:<vendor>:<region>:<account>:<resource>`.
struct ArnFields<'a> {
    partition: &'a str,
    vendor: &'a str,
    region: &'a str,
    account: &'a str,
    resource: &'a str,
}

/// `arn`'s six fields, or `None` for a value that is not an ARN at all.
fn arn_fields(arn: &str) -> Option<ArnFields<'_>> {
    let mut fields = arn.splitn(6, ':');
    let ("arn", Some(partition), Some(vendor), Some(region), Some(account), Some(resource)) = (
        fields.next()?,
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return None;
    };
    Some(ArnFields {
        partition,
        vendor,
        region,
        account,
        resource,
    })
}

/// Every item one `ListExtensions` page reports.
async fn catalog(router: &::smithy_server_runtime::MultiServiceRouter) -> Vec<Value> {
    let (status, listed) = call(router, "GET", "/extensions", None).await;
    assert_eq!(status, 200, "list extensions: unexpected answer {listed}");
    let items = listed["items"].as_array().cloned().unwrap_or_default();
    assert!(
        items.len() > 1,
        "the seeded catalog must publish more than one extension, got {listed}"
    );
    items
}

/// RULE: every extension the catalog publishes carries an ARN of the service-published,
/// partition-wide kind — no Region, the published-resource account token, and the
/// `extensions/{extensionIdentifier}` resource the `Extension` resource's own ARN template
/// states — and never this emulator's account id.
///
/// Asserted field by field for every item, so a value that merely contains the right text
/// cannot pass, and against the ARN of each extension rather than the one the issue cited.
#[tokio::test]
async fn a_published_extension_arn_names_no_region_and_no_account() {
    let router = emulator();
    for item in catalog(&router).await {
        let id = item["id"].as_str().unwrap_or_default();
        let arn = item["arn"].as_str().unwrap_or_default();
        let fields =
            arn_fields(arn).unwrap_or_else(|| panic!("case {id:?}: not an ARN: {arn:?}"));
        assert_eq!(
            fields.partition, "aws",
            "case {id:?}: the partition every ARN of this emulator names, got {arn:?}"
        );
        assert_eq!(
            fields.vendor, "cloudextensions",
            "case {id:?}: the service's own ARN namespace, got {arn:?}"
        );
        assert_eq!(
            fields.region, "",
            "case {id:?}: the Extension resource is annotated noRegion, got {arn:?}"
        );
        assert_eq!(
            fields.account, "aws",
            "case {id:?}: a service-published catalog resource belongs to no account, got \
             {arn:?}"
        );
        assert_ne!(
            fields.account, ACCOUNT,
            "case {id:?}: a published extension is not owned by the caller's account, got \
             {arn:?}"
        );
        assert_eq!(
            fields.resource,
            format!("extensions/{id}"),
            "case {id:?}: the resource's own ARN template, got {arn:?}"
        );
    }
}

/// One endpoint a client reached this emulator at, and the base every address this service
/// announces to it is then rooted at.
struct ReachedCase {
    case: &'static str,
    /// The `Host` the client states, which is the endpoint it was configured with.
    host: &'static str,
    /// The base the announced address carries, or `None` for a client that resolves AWS's
    /// own hostnames — which is answered the base this process itself is served at.
    base: Option<&'static str>,
}

/// RULE: a URL this service announces for a caller to fetch is rooted at the endpoint the
/// request reached this emulator on; a host this emulator does not serve is never
/// announced.
///
/// The rows span the endpoint forms a client is configured with. The last one is the client
/// that resolves AWS's own hostnames: it states no address of this emulator, so it is
/// answered the base this process is served at — which, for a service mounted in-process on
/// no port, is the reserved host the framework names for an emulator that is served nowhere,
/// and still not a host AWS serves.
#[tokio::test]
async fn an_announced_documentation_address_is_rooted_at_the_reached_endpoint() {
    for ReachedCase { case, host, base } in [
        ReachedCase {
            case: "an address literal with a port",
            host: "127.0.0.1:9297",
            base: Some("https://127.0.0.1:9297"),
        },
        ReachedCase {
            case: "a loopback name with a port",
            host: "localhost:44043",
            base: Some("https://localhost:44043"),
        },
        ReachedCase {
            case: "a host of AWS's own",
            host: "cloudextensions.us-west-2.amazonaws.com",
            base: None,
        },
    ] {
        let router = emulator();
        let (status, listed) =
            call_reaching(&router, REGION, host, "GET", "/extensions", None).await;
        assert_eq!(status, 200, "case {case:?}: unexpected answer {listed}");
        let expected = base.unwrap_or(::smithy_server_runtime::UNSERVED_URL_BASE);
        let items = listed["items"].as_array().cloned().unwrap_or_default();
        let announced: Vec<&str> = items
            .iter()
            .filter_map(|item| item["documentationLink"].as_str())
            .collect();
        assert!(
            !announced.is_empty(),
            "case {case:?}: the catalog must announce a documentation address, got {listed}"
        );
        for link in announced {
            assert!(
                link.starts_with(&format!("{expected}/")),
                "case {case:?}: an announced address is rooted at the endpoint reached, \
                 expected a URL under {expected:?}, got {link:?}"
            );
            assert!(
                !link.contains("amazonaws.com"),
                "case {case:?}: a host this emulator does not serve is never announced, got \
                 {link:?}"
            );
        }
    }
}

/// RULE: the member is announced only for a release the catalog publishes documentation
/// for — the catalog holds a release that publishes none, and that one reports no address
/// rather than an invented one.
#[tokio::test]
async fn a_release_that_publishes_no_documentation_announces_no_address() {
    let router = emulator();
    let items = catalog(&router).await;
    let without: Vec<&str> = items
        .iter()
        .filter(|item| item.get("documentationLink").is_none())
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert_eq!(
        without.len(),
        1,
        "exactly one seeded release publishes no documentation, got {items:?}"
    );
}
