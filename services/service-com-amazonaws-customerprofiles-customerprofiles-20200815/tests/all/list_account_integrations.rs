// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListAccountIntegrations`: the listing of the integrations of the
//! ACCOUNT that read one source.
//!
//! The rules under test:
//!
//! 1. The listing reports every integration the account holds under the `Uri` the request
//!    names, whichever domain holds it and whatever form that source takes — including a
//!    source read through an Amazon AppFlow flow, which is addressed by that flow's ARN —
//!    and each entry is the SAME projection the listing of one domain's integrations
//!    serves, carrying the `DomainName` of the domain holding it.
//! 2. A source no integration of the account reads is an EMPTY listing rather than a
//!    refusal, and the listing follows the store: a delete removes the entry, and reading
//!    changes nothing.
//! 3. The listing is paged by the arguments the model binds to the query string: a page
//!    holds at most `MaxResults` entries, `NextToken` resumes where the page stopped, and
//!    the whole walk reports every holder of the source exactly once.
//!
//! Every case goes through the real router with Customer Profiles and Amazon AppFlow on one
//! shared engine — the harness in `tests/all/integration_appflow_flow.rs` — so what is
//! asserted is the wire behaviour a client sees.

use serde_json::{json, Value};

use crate::integration_appflow_flow::{Emulator, KMS_ARN};

/// `ListAccountIntegrations`: `POST /integrations`, with the paging arguments the model
/// binds to the query string (`max-results`, `next-token`, `include-hidden`).
async fn list_account_integrations(
    emulator: &Emulator,
    uri: &str,
    max_results: Option<u32>,
    next_token: Option<&str>,
    include_hidden: Option<bool>,
) -> (u16, Value) {
    let mut query = Vec::new();
    if let Some(max) = max_results {
        query.push(format!("max-results={max}"));
    }
    if let Some(token) = next_token {
        query.push(format!("next-token={token}"));
    }
    if let Some(hidden) = include_hidden {
        query.push(format!("include-hidden={hidden}"));
    }
    let path = if query.is_empty() {
        "/integrations".to_string()
    } else {
        format!("/integrations?{}", query.join("&"))
    };
    emulator
        .call("profile", "POST", &path, Some(json!({ "Uri": uri })))
        .await
}

/// One account listing, asserting it succeeded, and answering the `Items` it reported and
/// the `NextToken` it handed back.
async fn page(
    emulator: &Emulator,
    case: &str,
    uri: &str,
    max_results: Option<u32>,
    next_token: Option<&str>,
) -> (Vec<Value>, Option<String>) {
    let (status, body) = list_account_integrations(emulator, uri, max_results, next_token, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListAccountIntegrations 200, got {status} {body:?}"
    );
    let items = body
        .get("Items")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an Items list, got {body:?}"))
        .clone();
    let token = body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (items, token)
}

/// The `DomainName`s one listing reported, in the order it reported them.
fn listed_domains(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| {
            item.get("DomainName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The entry the listing of ONE domain's integrations reports for `uri`, so the two
/// listings can be compared member for member.
async fn domain_entry(emulator: &Emulator, domain: &str, uri: &str) -> Option<Value> {
    let (status, body) = emulator
        .call(
            "profile",
            "GET",
            &format!("/domains/{domain}/integrations?max-results=100"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected ListIntegrations 200 for {domain:?}, got {status} {body:?}"
    );
    body.get("Items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("Uri").and_then(Value::as_str) == Some(uri))
                .cloned()
        })
}

/// A `FlowDefinition` a put reads its source through: an on-demand Amazon S3 flow of this
/// name, which Amazon AppFlow mints the ARN the integration is then addressed by.
fn flow_definition(flow_name: &str, bucket: &str) -> Value {
    json!({
        "FlowName": flow_name,
        "KmsArn": KMS_ARN,
        "SourceFlowConfig": {
            "ConnectorType": "S3",
            "SourceConnectorProperties": { "S3": { "BucketName": bucket } }
        },
        "Tasks": [{ "SourceFields": ["order_id"], "TaskType": "Map" }],
        "TriggerConfig": { "TriggerType": "OnDemand" }
    })
}

/// `PutIntegration`, asserting it attached the source, and answering the `Uri` the
/// integration is addressed by — the value the put itself reports, which for a source read
/// through a flow is the ARN Amazon AppFlow minted for that flow.
async fn attach(emulator: &Emulator, domain: &str, request: Value) -> String {
    let (status, body) = emulator.put_integration(domain, request.clone()).await;
    assert_eq!(
        status, 200,
        "case {request:?}: expected PutIntegration 200, got {status} {body:?}"
    );
    body.get("Uri")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {request:?}: no Uri in {body:?}"))
        .to_string()
}

/// RULE 1: the listing of a source reports every integration of the account reading it,
/// with the domain holding it, projected exactly as the per-domain listing projects it.
#[tokio::test]
async fn an_account_listing_reports_every_integration_of_the_source() {
    let emulator = Emulator::new();
    for domain in ["acctdom", "secondacctdom", "thirdacctdom"] {
        emulator.create_domain(domain).await;
    }

    // The rows differ along what the rule generalises over: the form of the source, the
    // mapping it ingests through, what else the put states, which domain holds it, and how
    // many of the account's domains do.
    let rows: Vec<(&str, Vec<&str>, Value)> = vec![
        (
            "an Amazon S3 source of one domain",
            vec!["acctdom"],
            json!({ "Uri": "s3://account-orders/inbound/", "ObjectTypeName": "Shopify_Order" }),
        ),
        (
            "an Amazon Connect instance, mapped through CTR",
            vec!["secondacctdom"],
            json!({
                "Uri": "arn:aws:connect:us-east-1:000000000000:instance/6e2d8f30-7a1c-4b9e-8d35-2c6f0e9b4a18",
                "ObjectTypeName": "CTR",
            }),
        ),
        (
            "a webhook with per-event mappings, a role, triggers and tags",
            vec!["thirdacctdom"],
            json!({
                "Uri": "https://shopify.example.invalid/webhook",
                "ObjectTypeNames": { "ShopifyCreateOrders": "Shopify_Order" },
                "Scope": "DOMAIN",
                "RoleArn": "arn:aws:iam::000000000000:role/sim-ingest",
                "EventTriggerNames": ["order-placed"],
                "Tags": { "team": "retail" },
            }),
        ),
        (
            // `_unstructured` is the template AWS ingests unstructured data through.
            "an unstructured source two domains both read",
            vec!["acctdom", "secondacctdom"],
            json!({ "Uri": "s3://voice-recordings/transcripts/", "ObjectTypeName": "_unstructured" }),
        ),
    ];

    let mut attached: Vec<(&str, Vec<&str>, String)> = Vec::new();
    for (case, domains, request) in &rows {
        let mut uri = String::new();
        for domain in domains {
            uri = attach(&emulator, domain, request.clone()).await;
        }
        attached.push((*case, domains.clone(), uri));
    }

    // A source read through an Amazon AppFlow flow is addressed by that flow's ARN, which
    // is the handle the account listing finds the holding domain by.
    let flow_uri = attach(
        &emulator,
        "thirdacctdom",
        json!({
            "ObjectTypeName": "sim_orders",
            "FlowDefinition": flow_definition("sim-account-listing", "sim-account-listing"),
        }),
    )
    .await;
    assert!(
        flow_uri.starts_with("arn:aws:appflow:"),
        "case \"a source read through a flow\": expected the flow's ARN as the Uri, got \
         {flow_uri:?}"
    );
    attached.push((
        "a source read through an Amazon AppFlow flow",
        vec!["thirdacctdom"],
        flow_uri,
    ));

    for (case, domains, uri) in &attached {
        let (items, token) = page(&emulator, case, uri, Some(100), None).await;
        let mut expected: Vec<String> = domains.iter().map(|name| name.to_string()).collect();
        expected.sort();
        assert_eq!(
            listed_domains(&items),
            expected,
            "case {case:?}: expected {expected:?} to hold {uri:?}, got {:?}",
            listed_domains(&items)
        );
        assert!(
            token.is_none(),
            "case {case:?}: expected no NextToken for a complete page, got {token:?}"
        );

        for entry in &items {
            assert_eq!(
                entry.get("Uri").and_then(Value::as_str),
                Some(uri.as_str()),
                "case {case:?}: expected every entry to report {uri:?}, got {entry:?}"
            );
            let domain = entry
                .get("DomainName")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: no DomainName in {entry:?}"));
            let per_domain = domain_entry(&emulator, domain, uri).await;
            assert_eq!(
                Some(entry.clone()),
                per_domain,
                "case {case:?}: expected the entry for {domain:?} to be the one that domain's \
                 own listing reports, got {entry:?} against {per_domain:?}"
            );
        }
    }

    // A read reports, so a second listing of an unchanged account answers exactly the same,
    // and `IncludeHidden` names a set this service keeps nothing out of.
    let (_, _, uri) = &attached[0];
    let (status, once) = list_account_integrations(&emulator, uri, Some(100), None, None).await;
    for hidden in [None, Some(false), Some(true)] {
        let (status_again, again) =
            list_account_integrations(&emulator, uri, Some(100), None, hidden).await;
        assert_eq!(
            (status, &once),
            (status_again, &again),
            "case \"include-hidden={hidden:?}\": expected the same listing, got {status_again} \
             {again:?}"
        );
    }
}

/// RULE 2: a source nothing is attached to lists nothing, and a delete takes the entry out
/// of the account listing.
#[tokio::test]
async fn a_source_no_integration_reads_lists_nothing() {
    let emulator = Emulator::new();
    emulator.create_domain("heldacctdom").await;
    let held = attach(
        &emulator,
        "heldacctdom",
        json!({ "Uri": "s3://held-account-source/inbound/", "ObjectTypeName": "CTR" }),
    )
    .await;

    // The rows differ along how the source named misses what is stored: never attached at
    // all, a prefix of one that is, a suffix of one that is, and the same text in another
    // case.
    let rows = [
        ("a source never attached", "s3://no-such-account-source/"),
        ("a prefix of an attached source", "s3://held-account-source/"),
        (
            "a longer path under an attached source",
            "s3://held-account-source/inbound/2026/",
        ),
        (
            "an attached source in another case",
            "S3://HELD-ACCOUNT-SOURCE/INBOUND/",
        ),
        (
            "an ARN no flow of the account was minted for",
            "arn:aws:appflow:us-east-1:000000000000:flow/never-created",
        ),
    ];
    for (case, uri) in rows {
        let (items, token) = page(&emulator, case, uri, None, None).await;
        assert!(
            items.is_empty() && token.is_none(),
            "case {case:?}: expected no entry and no NextToken, got {items:?} {token:?}"
        );
    }

    // The attached source is still reported: the listings above changed nothing.
    let (items, _) = page(&emulator, "the attached source", &held, Some(100), None).await;
    assert_eq!(
        listed_domains(&items),
        vec!["heldacctdom".to_string()],
        "case \"the attached source\": expected its domain, got {:?}",
        listed_domains(&items)
    );

    // Deleting the integration takes it out of the account listing too.
    let (status, deleted) = emulator.delete_integration("heldacctdom", &held).await;
    assert_eq!(
        status, 200,
        "case \"the deleted integration\": expected DeleteIntegration 200, got {status} \
         {deleted:?}"
    );
    let (items, token) = page(&emulator, "after the delete", &held, Some(100), None).await;
    assert!(
        items.is_empty() && token.is_none(),
        "case \"after the delete\": expected no entry and no NextToken, got {items:?} {token:?}"
    );
}

/// RULE 3: the listing is paged, and a walk over every page reports each holder of the
/// source exactly once.
///
/// The page sizes span the published 1..100 range of `MaxResults`: both bounds, a size
/// dividing the set, one that does not, and the request that states no size at all.
#[tokio::test]
async fn paging_an_account_listing_reports_every_holder_once() {
    let emulator = Emulator::new();
    let holders = ["pagedacct1", "pagedacct2", "pagedacct3", "pagedacct4"];
    for domain in holders {
        emulator.create_domain(domain).await;
    }
    // One domain of the account reads another source, so paging is over the holders of the
    // source asked for rather than over every integration of the account.
    emulator.create_domain("unpagedacct").await;
    attach(
        &emulator,
        "unpagedacct",
        json!({ "Uri": "s3://another-account-source/", "ObjectTypeName": "CTR" }),
    )
    .await;

    let mut uri = String::new();
    for domain in holders {
        uri = attach(
            &emulator,
            domain,
            json!({ "Uri": "s3://paged-account-source/inbound/", "ObjectTypeName": "CTR" }),
        )
        .await;
    }
    let mut expected: Vec<String> = holders.iter().map(|name| name.to_string()).collect();
    expected.sort();

    for page_size in [None, Some(1), Some(2), Some(3), Some(100)] {
        let case = format!("max-results={page_size:?}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One request per holder plus the last page at worst, so a walk that does not
        // terminate is caught rather than looping.
        for _ in 0..=expected.len() {
            let (items, next) = page(&emulator, &case, &uri, page_size, token.as_deref()).await;
            if let Some(limit) = page_size {
                assert!(
                    items.len() <= limit as usize,
                    "case {case:?}: a page may not exceed its size, got {} entries",
                    items.len()
                );
            }
            walked.extend(listed_domains(&items));
            token = next;
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: expected the walk to end, got {token:?} still outstanding"
        );
        assert_eq!(
            walked, expected,
            "case {case:?}: expected every holder once in domain order, got {walked:?}"
        );
    }
}
