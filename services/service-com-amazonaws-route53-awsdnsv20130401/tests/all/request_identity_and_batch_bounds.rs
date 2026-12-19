// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of three rules of the CHANGE path, each read off the HTTP/restXml
//! answer a Route 53 client sees:
//!
//! * every response NAMES THE REQUEST it answers — the `x-amzn-RequestId` header an SDK
//!   surfaces as `ResponseMetadata.RequestId` — and the batch a change submitted is recorded
//!   under that same id, which is what `ChangeBatchSummary$RequestId` ("the request ID of the
//!   call that submitted the change batch. CloudTrail records the same value in `requestID`")
//!   is the join key for;
//! * one change batch carries at most a bounded number of `Value` CHARACTERS together, with
//!   an `UPSERT`'s counted twice, and a batch over the bound changes nothing;
//! * an operation is reachable at the API versions Route 53 published BEFORE the modelled
//!   one, serving the same operation with the same path labels.
//!
//! One response, one batch and one request path are each ONE row of their class, so the
//! tables span them: the id is read off a create, a read, a change and a refusal; the
//! character bound is driven at the bound and one character past it, under both the action
//! that writes once and the one that counts twice; and the earlier-version path is driven for
//! a listing and for a change.

use bytes::Bytes;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::HOSTED_ZONE_TIER_ADVANCED;

use crate::hosted_zone_change_history::update_tier;
use crate::hosted_zone_records::{
    call, change_batch_body, create_zone_body, create_zone_ok, router, Reply, ENDPOINT,
};
use crate::vpc_associations::{bare_zone_id, get_zone};

/// The apex the suites' zones stand at.
const APEX: &str = "identity.example.com";

/// The header every Route 53 response names the request it answers in, which an SDK surfaces
/// as `ResponseMetadata.RequestId`.
///
/// Written out here rather than taken from the service's own constant, so this suite pins the
/// HEADER instead of agreeing with whatever the service emits.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The most characters the `Value` elements of one change batch may carry together.
///
/// Source: Route 53's documented limit on this request, "Maximum number of characters in all
/// `Value` elements in a request" — written out here rather than read off the service, so the
/// table below pins the bound.
const MAX_VALUE_CHARACTERS: usize = 32_000;

/// What one `Value` character of an `UPSERT` counts for against [`MAX_VALUE_CHARACTERS`]: an
/// `UPSERT` removes what is there and writes what the change carries, so each counts twice.
const UPSERT_WEIGHT: usize = 2;

/// One HTTP exchange, with the response HEADERS beside the document.
///
/// The sibling harness reads the document alone, and the id this suite is about is a property
/// of the response rather than of any document, so the exchange is made here.
struct Answered {
    status: u16,
    request_id: Option<String>,
}

/// Send one request to `uri` and read its status and the request id it names.
async fn answered(router: &MultiServiceRouter, method: &str, uri: &str, body: &str) -> Answered {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(http::header::HOST, ENDPOINT)
        .header(http::header::CONTENT_TYPE, "application/xml")
        .body(Bytes::from(body.to_owned()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    Answered {
        status: response.status().as_u16(),
        request_id: response
            .headers()
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
    }
}

/// A `<Change>` element writing `values` at one name and type.
fn change_of(action: &str, name: &str, rr_type: &str, values: &[String]) -> String {
    let records: String = values
        .iter()
        .map(|value| format!("<ResourceRecord><Value>{value}</Value></ResourceRecord>"))
        .collect();
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{name}</Name>\
         <Type>{rr_type}</Type><TTL>300</TTL><ResourceRecords>{records}</ResourceRecords>\
         </ResourceRecordSet></Change>"
    )
}

/// `ChangeResourceRecordSets` for one already-rendered change.
async fn submit(router: &MultiServiceRouter, zone_id: &str, change: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(change, None),
    )
    .await
}

/// `TXT` record data values carrying `characters` characters in total.
///
/// A DNS character string is a quoted run of at most 255 octets, so the total is spread over
/// as many values as it takes: whole values of `WIDTH` characters, and a last one carrying
/// whatever is left over.
fn values_of(characters: usize) -> Vec<String> {
    /// How many characters one whole value carries, quotes included — inside the 255-octet
    /// ceiling one character string is held to.
    const WIDTH: usize = 200;
    let quoted = |width: usize| format!("\"{}\"", "a".repeat(width - 2));
    let mut values: Vec<String> = (0..characters / WIDTH).map(|_| quoted(WIDTH)).collect();
    let remainder = characters % WIDTH;
    if remainder > 0 {
        // A character string carries at least the two quotes, so a remainder is folded into
        // one wider value rather than written as a value of its own.
        let last = values.pop().map_or(remainder, |value| value.len() + remainder);
        values.push(quoted(last));
    }
    values
}

// ---------------------------------------------------------------------------
// Every response names the request it answers
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_response_names_the_request_it_answers_and_a_change_batch_is_recorded_under_it() {
    // The rule: every response carries the id of the request it answers, and the batch a
    // change submitted is recorded under THAT id — so a caller can join a change, its history
    // summary and its audit record. The rows span the kinds of response: a create, a read, a
    // mutating change and a refusal.
    let router = router();
    let zone = create_zone_ok(&router, APEX, "identity-zone").await;
    let moved = update_tier(&router, &zone, HOSTED_ZONE_TIER_ADVANCED, false).await;
    assert_eq!(
        moved.status, 200,
        "expected 200 from UpdateHostedZoneTier, got {} with body {}",
        moved.status, moved.body
    );

    let change = change_of("CREATE", &format!("one.{APEX}"), "A", &["192.0.2.1".to_string()]);
    let rows = [
        (
            "a create",
            "POST",
            "/2013-04-01/hostedzone".to_string(),
            create_zone_body("named.example.net", "identity-named", ""),
            201,
        ),
        (
            "a read",
            "GET",
            format!("/2013-04-01/hostedzone/{zone}"),
            String::new(),
            200,
        ),
        (
            "a change",
            "POST",
            format!("/2013-04-01/hostedzone/{zone}/rrset"),
            change_batch_body(&change, None),
            200,
        ),
        (
            "a refusal",
            "GET",
            "/2013-04-01/hostedzone/ZZZZZZZZZZZZZZ".to_string(),
            String::new(),
            404,
        ),
    ];
    let mut named: Vec<String> = Vec::new();
    for (case, method, uri, body, expected_status) in rows {
        let reply = answered(&router, method, &uri, &body).await;
        assert_eq!(
            reply.status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {}",
            reply.status
        );
        let id = reply.request_id.unwrap_or_default();
        assert!(
            !id.is_empty(),
            "case {case:?}: every response names the request it answers, got no \
             {REQUEST_ID_HEADER}"
        );
        assert!(
            !named.contains(&id),
            "case {case:?}: two responses must name two requests, got {id:?} again"
        );
        named.push(id);
    }

    // The id the CHANGE response named is the id its batch is recorded under.
    let submitted = answered(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone}/rrset"),
        &change_batch_body(
            &change_of("CREATE", &format!("two.{APEX}"), "A", &["192.0.2.2".to_string()]),
            None,
        ),
    )
    .await;
    assert_eq!(
        submitted.status, 200,
        "expected 200 from ChangeResourceRecordSets, got {}",
        submitted.status
    );
    let submitting_request = submitted
        .request_id
        .unwrap_or_else(|| panic!("the change response must name the request it answers"));
    let listed = call(
        &router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone}/changebatches"),
        "",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListHostedZoneChangeBatches, got {} with body {}",
        listed.status, listed.body
    );
    assert_eq!(
        listed.first("ChangeBatchSummary/RequestId"),
        Some(submitting_request.as_str()),
        "the newest batch names the request that submitted it; body {}",
        listed.body
    );
}

// ---------------------------------------------------------------------------
// The value-character bound on one change batch
// ---------------------------------------------------------------------------

#[tokio::test]
async fn one_change_batch_carries_a_bounded_number_of_value_characters() {
    // The rule: the `Value` characters of one batch are bounded together, an `UPSERT`'s
    // counted twice, and a batch over the bound is refused with nothing written. The rows
    // span the bound itself and one character past it, under both the action that spends one
    // character per character and the one that spends two.
    let router = router();

    // (case, action, the characters the batch carries, whether it must be served)
    let rows: [(&str, &str, usize, bool); 4] = [
        ("a CREATE at the bound", "CREATE", MAX_VALUE_CHARACTERS, true),
        (
            "a CREATE one character past the bound",
            "CREATE",
            MAX_VALUE_CHARACTERS + 1,
            false,
        ),
        (
            "an UPSERT at the bound, its characters counted twice",
            "UPSERT",
            MAX_VALUE_CHARACTERS / UPSERT_WEIGHT,
            true,
        ),
        (
            "an UPSERT one character past it, its characters counted twice",
            "UPSERT",
            MAX_VALUE_CHARACTERS / UPSERT_WEIGHT + 1,
            false,
        ),
    ];
    for (index, (case, action, characters, served)) in rows.into_iter().enumerate() {
        let zone = create_zone_ok(
            &router,
            &format!("bound-{index}.example.com"),
            &format!("value-bound-{index}"),
        )
        .await;
        let before = record_set_count(&router, &zone).await;
        let values = values_of(characters);
        assert_eq!(
            values.iter().map(String::len).sum::<usize>(),
            characters,
            "case {case:?}: the fixture must carry exactly {characters} characters"
        );
        let name = format!("bulk.bound-{index}.example.com");
        let reply = submit(&router, &zone, &change_of(action, &name, "TXT", &values)).await;
        if served {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: a batch at the bound is served, got {} with body {}",
                reply.status, reply.body
            );
            assert_eq!(
                record_set_count(&router, &zone).await,
                before + 1,
                "case {case:?}: a served batch writes its record set"
            );
            continue;
        }
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, "InvalidChangeBatch"),
            "case {case:?}: a batch past the bound is refused, got {} with body {}",
            reply.status,
            reply.body
        );
        assert_eq!(
            reply.first("Error/Message"),
            Some(format!("[RDATA character limit of {MAX_VALUE_CHARACTERS} exceeded.]").as_str()),
            "case {case:?}: the refusal names the bound; body {}",
            reply.body
        );
        assert_eq!(
            record_set_count(&router, &zone).await,
            before,
            "case {case:?}: a refused batch writes nothing"
        );
    }
}

/// The `ResourceRecordSetCount` a hosted-zone read reports.
async fn record_set_count(router: &MultiServiceRouter, zone_id: &str) -> i64 {
    let reply = get_zone(router, zone_id).await;
    reply
        .first("ResourceRecordSetCount")
        .unwrap_or_else(|| {
            panic!(
                "a hosted-zone read reports ResourceRecordSetCount, got body {}",
                reply.body
            )
        })
        .parse()
        .expect("ResourceRecordSetCount is an integer")
}

// ---------------------------------------------------------------------------
// The API versions published before the modelled one
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_operation_is_served_at_the_api_versions_published_before_the_modelled_one() {
    // The rule: Route 53 serves its earlier published API versions beside the modelled one, so
    // the same operation answers a request addressed at either — the version prefix changes
    // which version the request was sent at, never which operation runs or how its path labels
    // are read. The rows span the versions and both a create and a change.
    let router = router();
    for (index, version) in ["2012-12-12", "2012-02-29", "2011-05-05", "2010-10-01"]
        .into_iter()
        .enumerate()
    {
        let created = call(
            &router,
            "POST",
            &format!("/{version}/hostedzone"),
            &create_zone_body(
                &format!("earlier-{index}.example.com"),
                &format!("earlier-version-{index}"),
                "",
            ),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {version:?}: a create at an earlier API version is served, got {} with body {}",
            created.status, created.body
        );
        let zone = bare_zone_id(&created);

        let change = change_of(
            "CREATE",
            &format!("host.earlier-{index}.example.com"),
            "A",
            &["192.0.2.7".to_string()],
        );
        let applied = call(
            &router,
            "POST",
            &format!("/{version}/hostedzone/{zone}/rrset/"),
            &change_batch_body(&change, None),
        )
        .await;
        assert_eq!(
            applied.status, 200,
            "case {version:?}: a change at an earlier API version is applied, got {} with body {}",
            applied.status, applied.body
        );
        assert_eq!(
            applied.first("ChangeInfo/Status"),
            Some("PENDING"),
            "case {version:?}: the change is answered as the modelled version answers it; body {}",
            applied.body
        );
        assert_eq!(
            record_set_count(&router, &zone).await,
            3,
            "case {version:?}: the applied change wrote its record set beside the zone's own \
             apex records"
        );

        // A member published AFTER that version is no element of its request schema, so a
        // document carrying one is not a document that version can read.
        let failover = format!(
            "<Change><Action>CREATE</Action><ResourceRecordSet>\
             <Name>svc.earlier-{index}.example.com</Name><Type>A</Type>\
             <SetIdentifier>standby</SetIdentifier><Failover>SECONDARY</Failover><TTL>60</TTL>\
             <ResourceRecords><ResourceRecord><Value>192.0.2.8</Value></ResourceRecord>\
             </ResourceRecords></ResourceRecordSet></Change>"
        );
        let refused = call(
            &router,
            "POST",
            &format!("/{version}/hostedzone/{zone}/rrset/"),
            &change_batch_body(&failover, None),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, "InvalidInput"),
            "case {version:?}: a member the version does not define is refused as invalid XML, \
             got {} with body {}",
            refused.status,
            refused.body
        );
        let message = refused.first("Error/Message").unwrap_or_default();
        assert!(
            message.starts_with("Invalid XML") && message.contains("Failover"),
            "case {version:?}: the refusal names the element that is not defined, got \
             {message:?}"
        );
        assert_eq!(
            record_set_count(&router, &zone).await,
            3,
            "case {version:?}: a refused batch writes nothing"
        );
    }
}
