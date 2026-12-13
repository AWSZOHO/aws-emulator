// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports travels at, end to end over HTTP.
//!
//! Every timestamp member of this model targets the service's own `timestamp` shape, which
//! declares no format, so each of them goes on the restXml wire in the `date-time` form:
//! an RFC 3339 / ISO 8601 UTC date-time closed by `Z`. CloudFront publishes such a value at
//! MILLISECOND resolution — at most three fractional-second digits — so a client whose
//! date-time parser is built around that precision (every generated AWS SDK) reads every
//! instant the service reports.
//!
//! THE RULE: every instant this service reports is the stored instant truncated to the
//! millisecond it falls in, so its wire text carries at most three fractional-second digits
//! and the `Z` designator, whichever member reports it, whichever resource kind holds it and
//! on whichever read path — the create's own echo, a single-resource read or a listing
//! summary. The same stored instant therefore has ONE text, which every one of those paths
//! reports identically.
//!
//! The rows below span what that rule generalises over: the resource kind (a key value store,
//! a response headers policy, a cache policy, a public key, a distribution and an
//! invalidation under it), the member reporting the instant (`LastModifiedTime`, `CreatedTime`
//! and `CreateTime`), the operation class (a create echo, a single read, a listing page), and
//! — through the listings, which report this service's published managed policies as well as
//! the created ones — a record whose instant the clock of this run did not write.
//!
//! The harness (the router, the request helpers and the element scanner) is the distribution
//! lifecycle suite's, and each resource's request builder is its own lifecycle suite's, reused
//! rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::cache_policy_lifecycle::{
    create_policy as create_cache_policy, get_policy as get_cache_policy,
};
use crate::cache_policy_list::list_policies as list_cache_policies;
use crate::distribution_lifecycle::{
    batch_xml, call, config, create_distribution, create_invalidation, emulator, get_distribution,
    get_invalidation, list_distributions, Answer, Node, API_VERSION,
};
use crate::key_value_store_lifecycle::{
    create_key_value_store, describe_key_value_store, Create,
};
use crate::public_key_lifecycle::{create_key, get_key, pem, wire_instant, Key};
use crate::response_headers_policy_lifecycle::{create_policy, get_policy, Policy};
use crate::response_headers_policy_refusal_message::list_policies;

/// The most fractional-second digits a reported instant carries: CloudFront publishes an
/// instant at millisecond resolution, so three.
const MOST_FRACTION_DIGITS: usize = 3;

// ---------------------------------------------------------------------------
// Reading every instant out of an answer
// ---------------------------------------------------------------------------

/// Every instant a response document reports, as `(member name, wire text)` pairs in document
/// order.
///
/// An instant is recognised by its own wire FORM rather than by a member name, so a member
/// this suite never names is held to the rule as well: a leaf element whose text is a date,
/// `T`, a time and the `Z` designator.
fn reported_instants(node: &Node) -> Vec<(String, String)> {
    let mut found = Vec::new();
    collect_instants(node, &mut found);
    found
}

/// [`reported_instants`]' walk: depth first, leaf elements only.
fn collect_instants(node: &Node, found: &mut Vec<(String, String)>) {
    if node.children.is_empty() {
        if looks_like_an_instant(node.text()) {
            found.push((node.name().to_string(), node.text().to_string()));
        }
        return;
    }
    for child in &node.children {
        collect_instants(child, found);
    }
}

/// Whether `text` is written the way a restXml `date-time` is: `YYYY-MM-DDThh:mm:ss`, an
/// optional fractional-second group, and the `Z` designator.
///
/// Deliberately loose about the fraction — that width is what the rule is about, so a value
/// carrying a wider one has to be RECOGNISED here and refused by the assertion rather than
/// skipped as "not an instant".
fn looks_like_an_instant(text: &str) -> bool {
    let Some(body) = text.strip_suffix('Z') else {
        return false;
    };
    let Some((date, time)) = body.split_once('T') else {
        return false;
    };
    let date_shape: Vec<usize> = date.split('-').map(str::len).collect();
    let time_shape: Vec<usize> = time
        .split_once('.')
        .map_or(time, |(whole, _)| whole)
        .split(':')
        .map(str::len)
        .collect();
    date_shape == [4, 2, 2]
        && time_shape == [2, 2, 2]
        && date.chars().filter(char::is_ascii_digit).count() == 8
}

/// The fractional-second digits `text` carries, or `None` when it carries no fractional
/// group at all.
fn fraction_of(text: &str) -> Option<&str> {
    text.strip_suffix('Z')?.split_once('.').map(|(_, f)| f)
}

/// Hold every instant `answer` reports to the rule, and report them as `(member, text)` pairs
/// so a caller can compare one path's answer with another's.
///
/// `context` names the operation the answer came from and `case` the row, so every failure
/// names the case and the value it saw.
fn assert_reported_instants(answer: &Answer, case: &str, context: &str) -> Vec<(String, String)> {
    let instants = reported_instants(answer.root());
    assert!(
        !instants.is_empty(),
        "case {case:?} ({context}): the answer reports no instant at all, so there is nothing \
         to hold to the rule: {}",
        answer.raw
    );
    for (member, text) in &instants {
        // An instant that falls on a whole second carries no fractional group at all, which
        // is the canonical date-time rendering of exactly that instant; one that carries a
        // group is held to the published width.
        if let Some(fraction) = fraction_of(text) {
            assert!(
                fraction.len() <= MOST_FRACTION_DIGITS
                    && fraction.chars().all(|digit| digit.is_ascii_digit()),
                "case {case:?} ({context}): {member} must carry at most \
                 {MOST_FRACTION_DIGITS} fractional-second digits, got {text:?}"
            );
        }
        // The instant the text names, and the sub-second part of it: a value truncated to its
        // millisecond carries a whole number of milliseconds, whatever its text looks like.
        let (seconds, nanos) = wire_instant(text, case);
        assert!(
            seconds >= 0,
            "case {case:?} ({context}): {member} must name an instant at or after the epoch, \
             got {text:?}"
        );
        assert_eq!(
            nanos % 1_000_000,
            0,
            "case {case:?} ({context}): {member} must carry a whole number of milliseconds, \
             got {text:?}"
        );
    }
    instants
}

// ---------------------------------------------------------------------------
// The resources every rule below is asserted over
// ---------------------------------------------------------------------------

/// One resource kind under test: the answers its create, its single read and its listing gave.
struct Subject {
    case: &'static str,
    /// The member this kind's instant is reported under, named in the comparison below.
    member: &'static str,
    created: Answer,
    read: Answer,
    listed: Answer,
}

/// Create one resource of every kind in the table, read each back and list each kind.
///
/// Each builder is the owning lifecycle suite's, so these rows submit exactly what that
/// suite's own rows do.
async fn subjects(router: &MultiServiceRouter) -> Vec<Subject> {
    let mut rows = Vec::new();

    // A key value store: `KeyValueStore$LastModifiedTime`, required.
    let store = Create {
        case: "a key value store",
        name: "reported_instant_precision".to_string(),
        comment: Some("the instant a create stamps".to_string()),
        tags: Vec::new(),
    };
    let created = create_key_value_store(router, &store.xml()).await;
    assert_status(&created, 201, store.case, "CreateKeyValueStore");
    let read = describe_key_value_store(router, &store.name).await;
    assert_status(&read, 200, store.case, "DescribeKeyValueStore");
    let listed = call(
        router,
        "GET",
        &format!("/{API_VERSION}/key-value-store"),
        None,
        None,
    )
    .await;
    assert_status(&listed, 200, store.case, "ListKeyValueStores");
    rows.push(Subject {
        case: store.case,
        member: "LastModifiedTime",
        created,
        read,
        listed,
    });

    // A response headers policy: `ResponseHeadersPolicy$LastModifiedTime`, required, and
    // reported again inside every summary of the listing.
    let policy = Policy {
        case: "a response headers policy",
        name: "reported-instant-precision".to_string(),
        ..Policy::default()
    };
    let created = create_policy(router, &policy.xml()).await;
    assert_status(&created, 201, policy.case, "CreateResponseHeadersPolicy");
    let id = minted_id(&created, policy.case);
    let read = get_policy(router, &id).await;
    assert_status(&read, 200, policy.case, "GetResponseHeadersPolicy");
    let listed = list_policies(router, "").await;
    assert_status(&listed, 200, policy.case, "ListResponseHeadersPolicies");
    rows.push(Subject {
        case: policy.case,
        member: "LastModifiedTime",
        created,
        read,
        listed,
    });

    // A cache policy: the same member on another resource kind, whose listing also reports
    // the managed policies this service publishes.
    let cache_policy = crate::cache_policy_lifecycle::Policy {
        case: "a cache policy",
        name: "reported-instant-precision".to_string(),
        min_ttl: 1,
        ..crate::cache_policy_lifecycle::Policy::default()
    };
    let created = create_cache_policy(router, &cache_policy.xml()).await;
    assert_status(&created, 201, cache_policy.case, "CreateCachePolicy");
    let id = minted_id(&created, cache_policy.case);
    let read = get_cache_policy(router, &id).await;
    assert_status(&read, 200, cache_policy.case, "GetCachePolicy");
    let listed = list_cache_policies(router, "").await;
    assert_status(&listed, 200, cache_policy.case, "ListCachePolicies");
    rows.push(Subject {
        case: cache_policy.case,
        member: "LastModifiedTime",
        created,
        read,
        listed,
    });

    // A public key: `PublicKey$CreatedTime` — another member name, stamped by the create and
    // never moved afterwards.
    let key = Key {
        case: "a public key".to_string(),
        caller_reference: "reported-instant-precision".to_string(),
        name: "reported-instant-precision".to_string(),
        encoded_key: pem(0, 'A'),
        comment: None,
    };
    let created = create_key(router, &key.xml()).await;
    assert_status(&created, 201, "a public key", "CreatePublicKey");
    let id = minted_id(&created, "a public key");
    let read = get_key(router, &id).await;
    assert_status(&read, 200, "a public key", "GetPublicKey");
    let listed = call(
        router,
        "GET",
        &format!("/{API_VERSION}/public-key"),
        None,
        None,
    )
    .await;
    assert_status(&listed, 200, "a public key", "ListPublicKeys");
    rows.push(Subject {
        case: "a public key",
        member: "CreatedTime",
        created,
        read,
        listed,
    });

    // A distribution: `Distribution$LastModifiedTime`, on the heaviest document this service
    // serves, and `Invalidation$CreateTime` on a resource created UNDER it.
    let distribution = config("a distribution", "reported-instant-precision");
    let created = create_distribution(router, &distribution.xml()).await;
    assert_status(&created, 201, distribution.case, "CreateDistribution");
    let distribution_id = minted_id(&created, distribution.case);
    let read = get_distribution(router, &distribution_id).await;
    assert_status(&read, 200, distribution.case, "GetDistribution");
    let listed = list_distributions(router, "").await;
    assert_status(&listed, 200, distribution.case, "ListDistributions");
    rows.push(Subject {
        case: distribution.case,
        member: "LastModifiedTime",
        created,
        read,
        listed,
    });

    let batch = batch_xml("reported-instant-precision", &["/index.html"]);
    let created = create_invalidation(router, &distribution_id, &batch).await;
    assert_status(&created, 201, "an invalidation", "CreateInvalidation");
    let invalidation_id = minted_id(&created, "an invalidation");
    let read = get_invalidation(router, &distribution_id, &invalidation_id).await;
    assert_status(&read, 200, "an invalidation", "GetInvalidation");
    let listed = call(
        router,
        "GET",
        &format!("/{API_VERSION}/distribution/{distribution_id}/invalidation"),
        None,
        None,
    )
    .await;
    assert_status(&listed, 200, "an invalidation", "ListInvalidations");
    rows.push(Subject {
        case: "an invalidation",
        member: "CreateTime",
        created,
        read,
        listed,
    });

    rows
}

/// Assert `answer` carried `expected`, naming the case and the operation.
fn assert_status(answer: &Answer, expected: u16, case: &str, operation: &str) {
    assert_eq!(
        answer.status, expected,
        "case {case:?}: expected HTTP {expected} from {operation}, got {} with {}",
        answer.status, answer.raw
    );
}

/// The `Id` the create minted, read off its own answer.
fn minted_id(answer: &Answer, case: &str) -> String {
    answer
        .root()
        .find_text("Id")
        .unwrap_or_else(|| panic!("case {case:?}: the create reports no Id: {}", answer.raw))
        .to_string()
}

/// The text the member `member` is reported with, the first time it appears in `answer`.
fn instant_of(answer: &Answer, member: &str, case: &str, context: &str) -> String {
    answer
        .root()
        .find_text(member)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?} ({context}): the answer reports no {member}: {}",
                answer.raw
            )
        })
        .to_string()
}

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

/// THE RULE: every instant this service reports carries at most three fractional-second
/// digits and the `Z` designator, and names a whole number of milliseconds — on the create's
/// own echo, on a single-resource read and inside a listing summary, for every resource kind
/// and every member of the table.
#[tokio::test]
async fn every_reported_instant_carries_at_most_millisecond_precision() {
    let router = emulator();
    for subject in subjects(&router).await {
        assert_reported_instants(&subject.created, subject.case, "the create");
        assert_reported_instants(&subject.read, subject.case, "the read");
        assert_reported_instants(&subject.listed, subject.case, "the listing");
    }
}

/// One stored instant has ONE text: the create's echo, the single read and the listing
/// summary report the same member with the same value, so truncating to the millisecond is
/// done once — where the stored instant is projected — rather than per read path.
#[tokio::test]
async fn one_stored_instant_is_reported_identically_on_every_read_path() {
    let router = emulator();
    for subject in subjects(&router).await {
        let case = subject.case;
        let member = subject.member;
        let created = instant_of(&subject.created, member, case, "the create");
        let read = instant_of(&subject.read, member, case, "the read");
        assert_eq!(
            read, created,
            "case {case:?}: the read must report the {member} the create stamped ({created}), \
             got {read}"
        );
        // The listing reports more than one record for a kind whose managed catalogue this
        // service publishes, so the created record's instant is looked for among them.
        let listed = reported_instants(subject.listed.root());
        assert!(
            listed
                .iter()
                .any(|(name, text)| name == member && *text == created),
            "case {case:?}: the listing must report {member} {created} for the created record, \
             got {listed:?}"
        );
    }
}
