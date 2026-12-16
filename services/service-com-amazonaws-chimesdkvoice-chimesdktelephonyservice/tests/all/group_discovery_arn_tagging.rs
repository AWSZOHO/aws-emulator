// SPDX-License-Identifier: CC0-1.0

//! The ARN the group DISCOVERY route hands a client, and what a tagging call keyed on that
//! ARN answers — the two halves of "enumerate the groups, then act on each ARN", end to end
//! over the wire.
//!
//! Two rules are pinned here, over a SET of inputs rather than one recorded request:
//!
//! * A Voice Connector GROUP is not pinned to a Region — "You can include Voice Connectors
//!   from different AWS Regions in a group" (`smithy_query(query="shape",
//!   shape="VoiceConnectorGroup")`) — so every projection of a group, the paged listing
//!   included, reports the one stored ARN whose REGION field is EMPTY:
//!   `arn:<partition>:chime::<account>:vcg/<id>`, the account from the caller's account and
//!   the id from the store. The per-Region Voice Connector is the contrast: that resource is
//!   created in one Region, which its own `vc/<id>` ARN carries.
//! * A tagging call's `ResourceARN` has to ADDRESS a resource of a type this family tags, and
//!   a group is not one — its create declares no `Tags` member at all
//!   (`smithy_query(query="shape", shape="CreateVoiceConnectorGroupRequest")`) — so the ARN a
//!   client reads straight out of the discovery route is a MALFORMED request on every tagging
//!   route: HTTP 400, `BadRequestException`, `Code` `BadRequest`, the sentence
//!   `Invalid resource`, and nothing listed, stored or removed.
//!
//! The rows differ along what the rules generalise over: how much routing a group carries
//! (none, one connector, connectors of two different Regions), how the listing's pages were
//! cut when the ARN was read (no page size asked for at all, every published `MaxResults`
//! bound, and values between them), which tagging route the ARN is then passed to, and — for
//! the contrast — a connector ARN read from that service's own discovery route.
//!
//! The harness is the sibling suites' (`crate::voice_connector_lifecycle`,
//! `crate::voice_connector_group_deletion` and `crate::voice_connector_group_listing`): one
//! shared engine, the service, and the router dispatching restJson1 requests to it, so
//! routing, deserialization, the modelled constraints, the handler and the response envelope
//! are all exercised.

use serde_json::{json, Value};
use service_common::sigv4_sent_bytes::query_encoded;
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::voice_connector_group_deletion::{create_group, fetch_group, seed_connectors};
use crate::voice_connector_group_listing::walk;
use crate::voice_connector_lifecycle::{call, emulator, Reply};

/// The account every ARN this emulator mints carries.
/// Source: the shared ARN builder every service derives an ARN through (`::engine::emulator_arn`).
const ACCOUNT_ID: &str = "000000000000";

/// A second Region a Voice Connector may be created in, so one group's routing can span
/// Regions while its own ARN still names none.
/// Source: `smithy_query(query="shape", shape="VoiceConnectorAwsRegion")`.
const OTHER_REGION: &str = "eu-west-1";

/// The page sizes the discovery walk is driven at: the published `MaxResults` bounds (1 and
/// 100, per `smithy_query(query="operation", operation="ListVoiceConnectorGroups")`) and two
/// values between them, so the ARN is read from a first, a middle and a last page.
const PAGE_SIZES: [usize; 4] = [1, 2, 3, 100];

/// The error class a malformed tagging request is answered under
/// (`smithy_query(query="operation", operation="ListTagsForResource,TagResource,UntagResource")`
/// lists `BadRequestException`, `@httpError 400`).
const BAD_REQUEST_CLASS: &str = "BadRequestException";

/// The `Code` of that refusal: the `BadRequest` value of the model's `ErrorCode` enum
/// (`smithy_query(query="shape", shape="ErrorCode")`).
const BAD_REQUEST_CODE: &str = "BadRequest";

/// The whole sentence a tagging call naming an ARN that addresses no taggable resource is
/// refused with — fixed text that carries no value of the request.
const INVALID_RESOURCE: &str = "Invalid resource";

/// The ARN a group of `id` must report on every route: the namespace, an EMPTY Region field,
/// the account and the `vcg/<id>` resource.
fn expected_group_arn(id: &str) -> String {
    format!("arn:aws:chime::{ACCOUNT_ID}:vcg/{id}")
}

/// The groups the discovery route reports when the caller asks for NO page size at all — the
/// bare `GET /voice-connector-groups` a client issues before it has a token, which pages at
/// the modelled `MaxResults` maximum (`smithy_query(query="operation",
/// operation="ListVoiceConnectorGroups")`).
async fn unpaged(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let reply = call(router, "GET", "/voice-connector-groups", None).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected HTTP 200 from the unpaged discovery route, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    let body = reply.json(case);
    body["VoiceConnectorGroups"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: VoiceConnectorGroups is not a list: {body}"))
        .clone()
}

/// Create one Voice Connector in `region` and hand back its minted id.
async fn connector_in_region(router: &MultiServiceRouter, name: &str, region: &str) -> String {
    let created = call(
        router,
        "POST",
        "/voice-connectors",
        Some(json!({ "Name": name, "AwsRegion": region, "RequireEncryption": true })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {name:?}: expected HTTP 201 from the connector create, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    created.json(name)["VoiceConnector"]["VoiceConnectorId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: the created connector has no id"))
        .to_string()
}

/// The three tagging routes for `resource_arn`, as `(operation, method, path, body)`.
///
/// The listing carries the ARN in the `arn` query parameter, percent-encoded with the
/// workspace's own query encoder rather than a copy of it; the two writes carry it in the
/// request body.
fn tagging_routes(resource_arn: &str) -> [(&'static str, &'static str, String, Option<Value>); 3] {
    [
        (
            "ListTagsForResource",
            "GET",
            format!("/tags?arn={}", query_encoded(resource_arn)),
            None,
        ),
        (
            "TagResource",
            "POST",
            "/tags?operation=tag-resource".to_string(),
            Some(json!({
                "ResourceARN": resource_arn,
                "Tags": [{ "Key": "owner", "Value": "discovery" }],
            })),
        ),
        (
            "UntagResource",
            "POST",
            "/tags?operation=untag-resource".to_string(),
            Some(json!({ "ResourceARN": resource_arn, "TagKeys": ["owner"] })),
        ),
    ]
}

/// Assert that `reply` is the malformed-request refusal, naming the case and the answer.
fn assert_refused(label: &str, operation: &str, reply: &Reply) {
    let case = format!("{label} ({operation})");
    let body = reply.json(&case);
    assert_eq!(
        (
            reply.status,
            reply.error_type.as_deref(),
            body["Code"].as_str(),
            body["Message"].as_str(),
        ),
        (
            400,
            Some(BAD_REQUEST_CLASS),
            Some(BAD_REQUEST_CODE),
            Some(INVALID_RESOURCE),
        ),
        "case {case:?}: expected the malformed-request refusal, got {} {:?} {body}",
        reply.status,
        reply.error_type
    );
    assert!(
        body["RequestId"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected a RequestId member, got {body}"
    );
}

/// The tags `resource_arn` reports through `ListTagsForResource`, which must be served.
async fn served_tags(router: &MultiServiceRouter, case: &str, resource_arn: &str) -> Vec<Value> {
    let listed = call(
        router,
        "GET",
        &format!("/tags?arn={}", query_encoded(resource_arn)),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected the tag listing served with 200, got {} with body {:?}",
        listed.status,
        String::from_utf8_lossy(&listed.body)
    );
    let body = listed.json(case);
    body["Tags"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: Tags is not a list: {body}"))
        .clone()
}

/// The groups created for the rows below: a label, the routing the group carries, and the id
/// and ARN its create reported.
struct DiscoveredGroup {
    case: String,
    id: String,
    arn: String,
}

/// Create one group per routing form and hand them back with the ARN each create reported.
async fn seed_groups(router: &MultiServiceRouter) -> Vec<DiscoveredGroup> {
    let local = seed_connectors(router, 1).await;
    let remote = connector_in_region(router, "discovery-remote-connector", OTHER_REGION).await;

    let rows: Vec<(String, Value)> = vec![
        ("a group that routes to nothing".to_string(), json!([])),
        (
            "a group that routes to one connector".to_string(),
            json!([{ "VoiceConnectorId": local[0], "Priority": 1 }]),
        ),
        (
            "a group whose routing spans two Regions".to_string(),
            json!([
                { "VoiceConnectorId": local[0], "Priority": 1 },
                { "VoiceConnectorId": remote, "Priority": 2 },
            ]),
        ),
    ];

    let mut groups = Vec::new();
    for (case, routing) in rows {
        let (id, created) = create_group(
            router,
            &case,
            json!({ "Name": "discovery-group", "VoiceConnectorItems": routing }),
        )
        .await;
        let arn = created["VoiceConnectorGroupArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the created group has no ARN: {created}"))
            .to_string();
        groups.push(DiscoveredGroup { case, id, arn });
    }
    groups
}

/// RULE: however the listing's pages are cut, the ARN it reports for a group is that group's
/// one stored, Region-LESS ARN — the same value its create and its read report.
#[tokio::test]
async fn every_page_of_the_group_listing_reports_the_region_less_group_arn() {
    let router = emulator();
    let groups = seed_groups(&router).await;

    for DiscoveredGroup { case, id, arn } in &groups {
        let expected = expected_group_arn(id);
        assert_eq!(
            arn, &expected,
            "case {case:?}: expected the create to report the Region-less ARN {expected:?}, got \
             {arn:?}"
        );
        assert_eq!(
            fetch_group(&router, case, id).await["VoiceConnectorGroupArn"],
            json!(expected),
            "case {case:?}: expected the read to report {expected:?}"
        );
    }

    // Every form the discovery route is asked in: the bare call that states no page size,
    // then a walk at each published bound and at the values between them.
    let mut walks: Vec<(String, Vec<Value>)> = vec![(
        "the discovery route asked for no page size".to_string(),
        unpaged(&router, "the discovery route asked for no page size").await,
    )];
    for page_size in PAGE_SIZES {
        let case = format!("the discovery walk at a page size of {page_size}");
        let listed = walk(&router, &case, page_size).await;
        walks.push((case, listed));
    }

    for (case, listed) in &walks {
        for DiscoveredGroup { case: row, id, .. } in &groups {
            let label = format!("{row} discovered {case}");
            let reported = listed
                .iter()
                .find(|group| group["VoiceConnectorGroupId"] == json!(id))
                .unwrap_or_else(|| panic!("case {label:?}: the listing does not report {id}"));
            assert_eq!(
                reported["VoiceConnectorGroupArn"],
                json!(expected_group_arn(id)),
                "case {label:?}: expected the Region field between the namespace and the account \
                 to be empty, got {reported}"
            );
        }
    }
}

/// RULE: a group ARN is an ARN of a type this family does not tag, so the value the discovery
/// route hands a client is refused as a malformed request on every tagging route — while a
/// Voice Connector ARN read from that resource's own discovery route is served.
#[tokio::test]
async fn a_group_arn_read_from_the_listing_is_refused_by_every_tagging_route() {
    let router = emulator();
    let groups = seed_groups(&router).await;

    // The contrast resource: a connector whose ARN this service DOES tag, read from the
    // connector listing and tagged once, so a later read shows whether the refused calls
    // below wrote anything.
    let listed_connectors = call(&router, "GET", "/voice-connectors?max-results=100", None).await;
    assert_eq!(
        listed_connectors.status, 200,
        "case the connector listing: expected HTTP 200, got {} with body {:?}",
        listed_connectors.status,
        String::from_utf8_lossy(&listed_connectors.body)
    );
    let connector_body = listed_connectors.json("the connector listing");
    let connector_arn = connector_body["VoiceConnectors"]
        .as_array()
        .and_then(|connectors| connectors.first())
        .and_then(|connector| connector["VoiceConnectorArn"].as_str())
        .unwrap_or_else(|| {
            panic!("case the connector listing: expected a listed connector ARN: {connector_body}")
        })
        .to_string();
    let tagged = call(
        &router,
        "POST",
        "/tags?operation=tag-resource",
        Some(json!({
            "ResourceARN": connector_arn,
            "Tags": [{ "Key": "owner", "Value": "discovery" }],
        })),
    )
    .await;
    assert_eq!(
        tagged.status, 204,
        "case the listed connector: expected the tag write served with 204, got {} with body {:?}",
        tagged.status,
        String::from_utf8_lossy(&tagged.body)
    );

    // Every group ARN the discovery route reports, at every page size, is refused by all
    // three tagging routes.
    for page_size in PAGE_SIZES {
        let walked = format!("the discovery walk at a page size of {page_size}");
        let listed = walk(&router, &walked, page_size).await;
        for DiscoveredGroup { case, id, arn } in &groups {
            let reported = listed
                .iter()
                .find(|group| group["VoiceConnectorGroupId"] == json!(id))
                .unwrap_or_else(|| panic!("case {case:?}: the listing does not report {id}"));
            let discovered = reported["VoiceConnectorGroupArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a listed group has no ARN: {reported}"));
            assert_eq!(
                discovered, arn,
                "case {case:?}: expected {walked} to report the ARN the create did"
            );
            let label = format!("{case} [{discovered}] discovered {walked}");
            for (operation, method, path, body) in tagging_routes(discovered) {
                let reply = call(&router, method, &path, body).await;
                assert_refused(&label, operation, &reply);
            }
        }
    }

    // The refusals wrote nothing a later caller sees: the connector still reports the one tag
    // the served write left on it, and the groups' ARNs still carry no tags of their own.
    let tags = served_tags(&router, "the listed connector after the refusals", &connector_arn).await;
    assert_eq!(
        tags,
        vec![json!({ "Key": "owner", "Value": "discovery" })],
        "case the listed connector after the refusals: expected the one tag the served write \
         left, got {tags:?}"
    );
}
