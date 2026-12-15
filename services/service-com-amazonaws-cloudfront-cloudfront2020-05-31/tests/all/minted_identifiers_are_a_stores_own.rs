// SPDX-License-Identifier: CC0-1.0

//! WHAT an identifier this service mints is drawn FROM, end to end over HTTP.
//!
//! RULE: an identifier this service mints names ONE resource — it is drawn per resource from
//! the minting store's own state, so the identifier a create publishes in its payload is the
//! one its `Location` announces and the one its record answers a read to, and it is never a
//! function of how many resources were created before it: two stores served the very same
//! requests, in the same order, mint different identifiers for the resources those requests
//! create. A client holds such an identifier as the name of its resource and stores it beside
//! it, so an identifier that depended only on the creation order would name the first
//! invalidation of one store as readily as the first invalidation of the next, and a caller
//! could write down the identifier of a resource nobody has created yet.
//!
//! The rows span what the rule generalises over: the KIND of value the mint renders (an
//! `E`-prefixed distribution id and the version token handed back beside it, the `I`-prefixed
//! invalidation ids of the two surfaces that create an invalidation, and the opaque
//! namespace-prefixed id a connection function is keyed by, announced through its ARN), the
//! route the resource is created on (flat, nested under a distribution, nested under a
//! distribution tenant), and the store that minted it (two independent ones, each served the
//! identical request sequence).
//!
//! The harness (the router, the request helpers and the element scanner) is
//! [`crate::distribution_lifecycle`]'s, the tenant surface is reached through
//! [`crate::tenant_invalidations`]'s helpers and the connection function document is written by
//! [`crate::connection_function_lifecycle`]'s writer, so nothing here is a second spelling of
//! either.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use crate::connection_function_lifecycle::{
    create_connection_function, describe_connection_function, Create as ConnectionFunctionCreate,
};
use crate::distribution_lifecycle::{
    batch_xml, config, create_distribution, create_invalidation, emulator, get_distribution,
    get_invalidation, is_distribution_id, is_invalidation_id, is_version_token, Answer,
    API_VERSION, HOST,
};
use crate::tenant_invalidations::{
    create_invalidation_for_tenant, distribution_with_tenant, get_invalidation_for_tenant,
};

/// The caller-supplied values every store below is driven with: identical across the stores, so
/// the only thing that can make two stores answer with different identifiers is the mint.
const CASE: &str = "minted-identifiers";

/// One value a store minted, with the case that minted it.
struct Minted {
    case: &'static str,
    value: String,
}

/// The text of the member `name` an answer reports.
fn member(answer: &Answer, name: &str, case: &str) -> String {
    answer
        .root()
        .find_text(name)
        .unwrap_or_else(|| panic!("case {case}: the answer carries no {name}: {}", answer.raw))
        .to_string()
}

/// Assert `answer` is a create that announced the new resource at `path`.
fn announced_at(answer: &Answer, path: &str, case: &str) {
    assert_eq!(
        answer.status, 201,
        "case {case}: expected the create to be accepted with HTTP 201, got {} with {}",
        answer.status, answer.raw
    );
    let location = answer.header("location");
    assert_eq!(
        location,
        format!("https://{HOST}{path}"),
        "case {case}: expected the new resource announced at {path}, got {location:?}"
    );
}

/// Drive one store through every create under test and report the values its mint rendered.
///
/// Each create is checked, in the store that served it, against the other half of the rule: the
/// identifier its payload publishes is the one its `Location` ends at, and the one its own read
/// answers to.
async fn minted_by(router: &MultiServiceRouter) -> Vec<Minted> {
    let mut minted: Vec<Minted> = Vec::new();

    // A distribution: an `E`-prefixed id, plus the version token handed back beside it — both
    // rendered by the same mint.
    let case = "CreateDistribution";
    let created = create_distribution(router, &config("minted identifiers", CASE).xml()).await;
    let distribution = member(&created, "Id", case);
    announced_at(
        &created,
        &format!("/{API_VERSION}/distribution/{distribution}"),
        case,
    );
    assert!(
        is_distribution_id(&distribution),
        "case {case}: expected an `E`+13 distribution id, got {distribution:?}"
    );
    let version = created.header("etag").to_string();
    assert!(
        is_version_token(&version),
        "case {case}: expected an `E`+13 version token, got {version:?}"
    );
    let read = get_distribution(router, &distribution).await;
    assert_eq!(
        member(&read, "Id", case),
        distribution,
        "case {case}: expected the read to answer to {distribution}, got {}",
        read.raw
    );
    minted.push(Minted {
        case,
        value: distribution.clone(),
    });
    minted.push(Minted {
        case: "CreateDistribution/ETag",
        value: version,
    });

    // An invalidation of that distribution: the `I`-prefixed id the create announces and the
    // read answers to.
    let case = "CreateInvalidation";
    let created = create_invalidation(
        router,
        &distribution,
        &batch_xml(CASE, &["/index.html", "/assets/*"]),
    )
    .await;
    let invalidation = member(&created, "Id", case);
    announced_at(
        &created,
        &format!("/{API_VERSION}/distribution/{distribution}/invalidation/{invalidation}"),
        case,
    );
    assert!(
        is_invalidation_id(&invalidation),
        "case {case}: expected an `I`+25 invalidation id, got {invalidation:?}"
    );
    let read = get_invalidation(router, &distribution, &invalidation).await;
    assert_eq!(
        member(&read, "Id", case),
        invalidation,
        "case {case}: expected the read to answer to {invalidation}, got {}",
        read.raw
    );
    minted.push(Minted {
        case,
        value: invalidation,
    });

    // An invalidation of a distribution TENANT: the same kind of identifier under another
    // parent, so the mint is exercised on the second surface that creates one.
    let case = "CreateInvalidationForDistributionTenant";
    let tenant = distribution_with_tenant(router, CASE).await;
    let created =
        create_invalidation_for_tenant(router, &tenant, &batch_xml(CASE, &["/index.html"])).await;
    let tenant_invalidation = member(&created, "Id", case);
    announced_at(
        &created,
        &format!("/{API_VERSION}/distribution-tenant/{tenant}/invalidation/{tenant_invalidation}"),
        case,
    );
    assert!(
        is_invalidation_id(&tenant_invalidation),
        "case {case}: expected an `I`+25 invalidation id, got {tenant_invalidation:?}"
    );
    let read = get_invalidation_for_tenant(router, &tenant, &tenant_invalidation).await;
    assert_eq!(
        member(&read, "Id", case),
        tenant_invalidation,
        "case {case}: expected the read to answer to {tenant_invalidation}, got {}",
        read.raw
    );
    minted.push(Minted {
        case: "CreateInvalidationForDistributionTenant/tenant",
        value: tenant,
    });
    minted.push(Minted {
        case,
        value: tenant_invalidation,
    });

    // A connection function: an opaque namespace-prefixed id, announced through the ARN minted
    // around it, which its own describe reports.
    let case = "CreateConnectionFunction";
    let created = create_connection_function(
        router,
        &ConnectionFunctionCreate {
            case: "minted identifiers",
            name: "minted-identifiers".to_string(),
            comment: "minted identifiers".to_string(),
            runtime: "cloudfront-js-2.0",
            code: b"function handler(event) { return event.request; }".to_vec(),
            associations: Vec::new(),
            tags: Vec::new(),
        }
        .xml(),
    )
    .await;
    let function = member(&created, "Id", case);
    let arn = member(&created, "ConnectionFunctionArn", case);
    announced_at(
        &created,
        &format!("/{API_VERSION}/connection-function/{arn}"),
        case,
    );
    assert!(
        arn.ends_with(&format!(":connection-function/{function}")),
        "case {case}: expected the announced ARN to end at the function's own id {function:?}, \
         got {arn:?}"
    );
    let described = describe_connection_function(router, &function, None).await;
    assert_eq!(
        member(&described, "ConnectionFunctionArn", case),
        arn,
        "case {case}: expected the describe to report the announced ARN {arn}, got {}",
        described.raw
    );
    minted.push(Minted {
        case,
        value: function,
    });

    minted
}

/// Two stores, served the identical request sequence, mint identifiers of their own: no value
/// either of them hands out repeats a value the other minted, and within a store no two
/// resources share one.
#[tokio::test]
async fn two_stores_serving_one_request_sequence_mint_their_own_identifiers() {
    let first = minted_by(&emulator()).await;
    let second = minted_by(&emulator()).await;

    assert_eq!(
        first.len(),
        second.len(),
        "case every store: the two stores were driven through the same creates"
    );

    // Case by case: the same request, against a store of its own, cannot answer with the
    // identifier the other store minted for it — that value would be a function of the position
    // the create took in the sequence rather than of the resource it created.
    for (one, other) in first.iter().zip(second.iter()) {
        assert_eq!(
            one.case, other.case,
            "case {}: the two stores were driven in the same order",
            one.case
        );
        assert_ne!(
            one.value, other.value,
            "case {}: two stores minted the same value {:?} for the resource the same request \
             created",
            one.case, one.value
        );
    }

    // And across both stores: one mint, so every value it rendered names exactly one resource,
    // of one kind, in one store.
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for Minted { case, value } in first.iter().chain(second.iter()) {
        assert!(
            seen.insert(value.as_str()),
            "case {case}: the value {value:?} was minted twice"
        );
    }
}
