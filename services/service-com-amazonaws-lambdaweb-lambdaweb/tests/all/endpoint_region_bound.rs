// SPDX-License-Identifier: CC0-1.0

//! The size of the Region set an endpoint serves.
//!
//! The Regions an endpoint serves are the ones the request names TOGETHER with the home
//! Region, which the service adds automatically, and every request and response reports
//! them in the one list shape the model bounds at
//! [`MAX_ENDPOINT_REGIONS`](service_com_amazonaws_lambdaweb_lambdaweb::state::MAX_ENDPOINT_REGIONS)
//! entries. So the bound is a rule about the SERVED set, not about the member a request
//! carried: a create whose served set would be larger is refused and stores nothing, and
//! one at the bound is accepted and serves exactly that many Regions.
//!
//! The rows span the count the request names either side of the bound, whether the home
//! Region is among them, and the endpoint types that take Regions; the assertions go over
//! the wire through the same harness the sibling endpoint suites use, on BOTH paths that
//! create an endpoint.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_lambdaweb_lambdaweb::state::MAX_ENDPOINT_REGIONS;

use super::web_function_endpoint::{
    create_endpoint, function_with_a_revision, get_endpoint, initial_revision, member,
};
use super::web_function_lifecycle::{Emulator, Reply};

/// The Region every call is signed for: the home Region of the functions created below.
const REGION: &str = "us-east-1";

/// A Region label distinct from every other this helper makes and from [`REGION`], in the
/// shape the model's `Region` member requires (`@pattern ^([a-z]{2,}-){2,}[0-9]$`, source:
/// `smithy_query(query="shape", shape="RegionList")`).
fn other_region(index: usize) -> String {
    let first = char::from(b'a' + u8::try_from(index / 26).expect("a small index"));
    let second = char::from(b'a' + u8::try_from(index % 26).expect("index modulo 26"));
    format!("ap-{first}{second}-1")
}

/// `count` Region labels, none of them the home Region.
fn other_regions(count: usize) -> Vec<String> {
    (0..count).map(other_region).collect()
}

/// One row: the Regions a request names, and what the service must answer.
struct RegionBoundCase {
    case: &'static str,
    endpoint_type: &'static str,
    /// The `regions` member the request carries.
    named: Vec<String>,
    /// How many Regions the stored endpoint must serve, or `None` when the create is
    /// refused.
    expected_served: Option<usize>,
}

/// The table: either side of the bound for each endpoint type that takes Regions, with
/// the home Region named and left to the service to add. A request naming exactly
/// [`MAX_ENDPOINT_REGIONS`] Regions other than the home Region is the one the request
/// member's own bound admits and the served set cannot hold.
fn region_bound_cases() -> Vec<RegionBoundCase> {
    vec![
        RegionBoundCase {
            case: "per-region-two-regions",
            endpoint_type: "PerRegion",
            named: other_regions(1),
            expected_served: Some(2),
        },
        RegionBoundCase {
            case: "per-region-one-short-of-the-bound",
            endpoint_type: "PerRegion",
            named: other_regions(MAX_ENDPOINT_REGIONS - 2),
            expected_served: Some(MAX_ENDPOINT_REGIONS - 1),
        },
        RegionBoundCase {
            case: "per-region-at-the-bound-home-added",
            endpoint_type: "PerRegion",
            named: other_regions(MAX_ENDPOINT_REGIONS - 1),
            expected_served: Some(MAX_ENDPOINT_REGIONS),
        },
        RegionBoundCase {
            case: "per-region-at-the-bound-home-named",
            endpoint_type: "PerRegion",
            named: other_regions(MAX_ENDPOINT_REGIONS - 1)
                .into_iter()
                .chain([REGION.to_string()])
                .collect(),
            expected_served: Some(MAX_ENDPOINT_REGIONS),
        },
        RegionBoundCase {
            case: "per-region-one-past-the-bound",
            endpoint_type: "PerRegion",
            named: other_regions(MAX_ENDPOINT_REGIONS),
            expected_served: None,
        },
        RegionBoundCase {
            case: "multi-region-at-the-bound-home-added",
            endpoint_type: "MultiRegion",
            named: other_regions(MAX_ENDPOINT_REGIONS - 1),
            expected_served: Some(MAX_ENDPOINT_REGIONS),
        },
        RegionBoundCase {
            case: "multi-region-one-past-the-bound",
            endpoint_type: "MultiRegion",
            named: other_regions(MAX_ENDPOINT_REGIONS),
            expected_served: None,
        },
    ]
}

/// The `regions` list of an endpoint object, as a set.
fn region_set(object: &Value) -> BTreeSet<String> {
    member(object, "regions")
        .as_array()
        .map(|regions| {
            regions
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// How many entries the `regionalEndpoints` map of an endpoint object carries.
fn regional_endpoint_count(object: &Value) -> usize {
    member(object, "regionalEndpoints")
        .as_object()
        .map(serde_json::Map::len)
        .unwrap_or_default()
}

/// What an accepted create must have stored: `expected` Regions, the home Region among
/// them, each reported once — and the reader of the same endpoint reporting the same set.
/// (`regionalEndpoints` is a member of the endpoint creates' own output rather than of the
/// summary shape both paths report, so the caller asserts it where it exists.)
async fn assert_serves(
    emulator: &Emulator,
    case: &str,
    function_name: &str,
    endpoint_name: &str,
    endpoint: &Value,
    expected: usize,
) {
    let regions = member(endpoint, "regions");
    let listed = regions.as_array().cloned().unwrap_or_default();
    assert_eq!(
        listed.len(),
        expected,
        "case {case:?}: expected {expected} Regions, got {} in {regions:?}",
        listed.len()
    );
    let served = region_set(endpoint);
    assert_eq!(
        served.len(),
        expected,
        "case {case:?}: expected {expected} distinct Regions, got {served:?}"
    );
    assert!(
        served.contains(REGION),
        "case {case:?}: the home Region is added automatically, got {served:?}"
    );
    let fetched = get_endpoint(emulator, function_name, endpoint_name).await;
    assert_eq!(
        fetched.status, 200,
        "case {case:?}: GetWebFunctionEndpoint expected 200, got {} with {:?}",
        fetched.status, fetched.body
    );
    assert_eq!(
        region_set(&fetched.body),
        served,
        "case {case:?}: the reader reports a different Region set than the create did, got \
         {:?}",
        fetched.body
    );
}

/// What a refused create must have answered: the modelled validation error, naming the
/// bound and the home Region the service would have added.
fn assert_refused(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected 400, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?}",
        reply.body
    );
    let message = reply.string("message").unwrap_or_default();
    assert!(
        message.contains(&MAX_ENDPOINT_REGIONS.to_string()) && message.contains(REGION),
        "case {case:?}: expected a message naming the bound {MAX_ENDPOINT_REGIONS} and the home \
         Region {REGION}, got {message:?}"
    );
}

/// RULE: `CreateWebFunctionEndpoint` serves the Regions it is given plus the home Region,
/// and that set stays within the bound the model puts on the list every reader reports it
/// in — so a request whose served set would be larger is refused with a
/// `ValidationException` and stores nothing.
#[tokio::test]
async fn an_endpoint_create_keeps_the_served_region_set_within_the_modelled_bound() {
    for row in region_bound_cases() {
        let case = row.case;
        let emulator = Emulator::new();
        let function_name = format!("fn-{case}");
        function_with_a_revision(&emulator, &function_name).await;
        let endpoint_name = "ep";
        let reply = create_endpoint(
            &emulator,
            &function_name,
            json!({
                "endpointName": endpoint_name,
                "endpointType": row.endpoint_type,
                "authType": "IamAuth",
                "regions": row.named,
            }),
        )
        .await;
        match row.expected_served {
            Some(expected) => {
                assert_eq!(
                    reply.status, 202,
                    "case {case:?}: expected 202, got {} with {:?}",
                    reply.status, reply.body
                );
                assert_serves(
                    &emulator,
                    case,
                    &function_name,
                    endpoint_name,
                    &reply.body,
                    expected,
                )
                .await;
                // This output reports one regional entry per served Region, so the bound
                // holds of that map too.
                assert_eq!(
                    regional_endpoint_count(&reply.body),
                    expected,
                    "case {case:?}: expected one regional entry per Region, got {:?}",
                    member(&reply.body, "regionalEndpoints")
                );
            }
            None => {
                assert_refused(case, &reply);
                let fetched = get_endpoint(&emulator, &function_name, endpoint_name).await;
                assert_eq!(
                    fetched.status, 404,
                    "case {case:?}: a refused create stores nothing, got {} with {:?}",
                    fetched.status, fetched.body
                );
            }
        }
    }
}

/// RULE: the same bound holds of the endpoint `CreateWebFunction` creates from its
/// `endpointConfig`, which is configured by the same member and reported in the same list
/// shape — so the rule is a property of the endpoint, not of one route.
#[tokio::test]
async fn the_served_region_bound_holds_on_the_function_create_path_too() {
    for row in region_bound_cases() {
        let case = row.case;
        let emulator = Emulator::new();
        let function_name = format!("initial-{case}");
        let endpoint_name = "ep";
        let reply = emulator
            .send(
                "PUT",
                "/web-functions",
                REGION,
                Some(json!({
                    "functionName": function_name,
                    "revisionConfig": initial_revision(&function_name),
                    "endpointConfig": {
                        "endpointName": endpoint_name,
                        "endpointType": row.endpoint_type,
                        "authType": "IamAuth",
                        "regions": row.named,
                    },
                })),
            )
            .await;
        match row.expected_served {
            Some(expected) => {
                assert_eq!(
                    reply.status, 202,
                    "case {case:?}: expected 202, got {} with {:?}",
                    reply.status, reply.body
                );
                let endpoint = reply.field("endpoint").cloned().unwrap_or_else(|| {
                    panic!("case {case:?}: the create reports its endpoint, got {:?}", reply.body)
                });
                assert_serves(
                    &emulator,
                    case,
                    &function_name,
                    endpoint_name,
                    &endpoint,
                    expected,
                )
                .await;
            }
            None => {
                assert_refused(case, &reply);
                // A refused create stores neither the endpoint nor the function it would
                // have belonged to.
                let fetched = get_endpoint(&emulator, &function_name, endpoint_name).await;
                assert_eq!(
                    fetched.status, 404,
                    "case {case:?}: a refused create stores nothing, got {} with {:?}",
                    fetched.status, fetched.body
                );
            }
        }
    }
}
