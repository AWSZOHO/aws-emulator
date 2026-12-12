// SPDX-License-Identifier: CC0-1.0

//! `DescribeClientVpnAuthorizationRules` as a REPORT COMPUTED FROM THE STORE.
//!
//! Driven over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: the operation "describes the authorization rules for a specified
//! Client VPN endpoint" — it reports, from the store, exactly the ingress rules held for the
//! endpoint the request names and nothing else, it REPORTS rather than mutates (so repeating
//! it, or probing it, leaves what a later caller sees untouched), an endpoint that holds no
//! rule is answered an empty set at HTTP 200 while an endpoint the account does not hold is
//! refused, and a request whose `DryRun` flag is set, or whose filtering is larger than the
//! ceilings this service publishes, is refused instead of served.
//!
//! The rules themselves, the filters, the paging and the revoke live in
//! `client_vpn_authorization_rules.rs`; this suite is the report's own reading contract:
//! which endpoint's rules it carries, that reading is a read, and what it refuses.

use ec2::ops::types::ClientVpnEndpoint;
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, DRY_RUN_OPERATION, DRY_RUN_OPERATION_MESSAGE,
    DRY_RUN_OPERATION_STATUS, INVALID_CLIENT_VPN_ENDPOINT_ID_NOT_FOUND, INVALID_PARAMETER_VALUE,
    MAX_FILTERS, MAX_FILTER_VALUE_BYTES, MAX_FILTER_VALUES,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, error_message, filters};

/// The Region every call here is signed for: the Client VPN stores are per account rather than
/// per Region, so it only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// The actions this suite drives.
const AUTHORIZE: &str = "AuthorizeClientVpnIngress";
const DESCRIBE: &str = "DescribeClientVpnAuthorizationRules";

/// A well-formed Client VPN endpoint id this account holds no endpoint for.
const ABSENT_ENDPOINT: &str = "cvpn-endpoint-00000000000000abc";

/// The code EC2 answers a filter carrying more values than it evaluates on one call with —
/// a class of its own, the one a caller splits its call on, rather than a bad parameter value
/// (`crate::scaffolded::Scaffolded::filter_limit_exceeded`).
const FILTER_LIMIT_EXCEEDED: &str = "FilterLimitExceeded";

/// One form field.
type Param = (String, String);

/// One row of the table a request is SERVED on: what the case is, and the extra form fields
/// it carries beside the endpoint.
type ServedRow = (String, Vec<Param>);

/// One row of the table a request is REFUSED on: the same, plus the code it is refused with.
type RefusedRow = (String, Vec<Param>, &'static str);

/// One form field.
fn p(name: &str, value: &str) -> Param {
    (name.to_string(), value.to_string())
}

/// One call of `action` carrying `params`, as `(status, body)`.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// Write one Client VPN endpoint the way `CreateClientVpnEndpoint` would, and answer the id it
/// was minted with.
fn seed_endpoint(engine: &engine::InMemoryEngine, description: &str) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_client_vpn_endpoint(ClientVpnEndpoint {
            description: Some(description.to_string()),
            client_cidr_block: Some("10.200.0.0/22".to_string()),
            vpc_id: Some("vpc-00000000000000001".to_string()),
            ..Default::default()
        })
        .expect("the store must take the Client VPN endpoint")
}

/// Grant `network` on `endpoint_id` to every client, through the operation that writes the
/// rule — so what the report below reads back is a real write rather than a seeded view.
async fn authorize(router: &MultiServiceRouter, case: &str, endpoint_id: &str, network: &str) {
    let (status, body) = call(
        router,
        AUTHORIZE,
        &[
            p("ClientVpnEndpointId", endpoint_id),
            p("TargetNetworkCidr", network),
            p("AuthorizeAllGroups", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: seeding the rule {network} must succeed, got {status} with body {body}"
    );
}

/// The networks the report carries for `endpoint_id`, sorted so the SET is compared rather
/// than the order, beside the endpoint id every reported rule names itself with.
async fn report(
    router: &MultiServiceRouter,
    case: &str,
    endpoint_id: &str,
) -> (Vec<String>, Vec<String>) {
    let (status, body) = call(
        router,
        DESCRIBE,
        &[p("ClientVpnEndpointId", endpoint_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {DESCRIBE}, got {status} with body {body}"
    );
    let mut networks = elements(&body, "destinationCidr");
    networks.sort();
    let mut endpoints = elements(&body, "clientVpnEndpointId");
    endpoints.sort();
    endpoints.dedup();
    (networks, endpoints)
}

/// One endpoint of the table: how many rules it is given, so the report is asserted over a
/// count of none, one and several rather than over one recorded shape.
struct EndpointRow {
    case: &'static str,
    networks: &'static [&'static str],
}

/// The endpoints the report is read on. They differ along what the rule generalises over: the
/// NUMBER of rules the endpoint holds (none, one, several) — with every endpoint live at the
/// same time, so a report that reached past the endpoint it names would carry another's rules.
const ENDPOINTS: [EndpointRow; 3] = [
    EndpointRow {
        case: "an endpoint with no authorization rule",
        networks: &[],
    },
    EndpointRow {
        case: "an endpoint with one authorization rule",
        networks: &["10.1.0.0/16"],
    },
    EndpointRow {
        case: "an endpoint with several authorization rules",
        networks: &["10.2.0.0/16", "172.16.0.0/12", "203.0.113.9/32"],
    },
];

/// The report carries the rules of the endpoint it names and nothing else — an endpoint with
/// none is an empty set at HTTP 200, not a refusal — and reading it twice reports the same
/// set, for every endpoint, so the read changes nothing a later caller sees.
#[tokio::test]
async fn the_report_carries_the_rules_of_the_endpoint_it_names_and_nothing_else() {
    let (router, engine) = super::ec2_query::emulator();

    let mut endpoints: Vec<(&EndpointRow, String)> = Vec::new();
    for row in &ENDPOINTS {
        let endpoint = seed_endpoint(&engine, row.case);
        for network in row.networks {
            authorize(&router, row.case, &endpoint, network).await;
        }
        endpoints.push((row, endpoint));
    }

    for (row, endpoint) in &endpoints {
        let case = row.case;
        let mut expected: Vec<String> = row.networks.iter().map(|n| (*n).to_string()).collect();
        expected.sort();

        let (networks, reported_endpoints) = report(&router, case, endpoint).await;
        assert_eq!(
            networks, expected,
            "case {case:?}: expected the endpoint's own rules, got {networks:?}"
        );
        let own: Vec<String> = if row.networks.is_empty() {
            Vec::new()
        } else {
            vec![endpoint.clone()]
        };
        assert_eq!(
            reported_endpoints, own,
            "case {case:?}: every reported rule names the endpoint the report is of, got \
             {reported_endpoints:?}"
        );

        // Reading is a read: the second report of the same endpoint carries the same set.
        let (again, _) = report(&router, case, endpoint).await;
        assert_eq!(
            again, expected,
            "case {case:?}: reading the report again reports the same rules, got {again:?}"
        );
    }

    // And no endpoint's report was changed by reading any other's.
    for (row, endpoint) in &endpoints {
        let case = row.case;
        let mut expected: Vec<String> = row.networks.iter().map(|n| (*n).to_string()).collect();
        expected.sort();
        let (networks, _) = report(&router, case, endpoint).await;
        assert_eq!(
            networks, expected,
            "case {case:?}: reading every endpoint's report leaves this one's rules as they \
             were, got {networks:?}"
        );
    }

    // An endpoint the account does not hold is REFUSED, which is what tells "this endpoint has
    // no rule" apart from "there is no such endpoint".
    let (status, body) = call(&router, DESCRIBE, &[p("ClientVpnEndpointId", ABSENT_ENDPOINT)]).await;
    assert_eq!(
        status, 400,
        "an endpoint the account does not hold is refused: got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_CLIENT_VPN_ENDPOINT_ID_NOT_FOUND,
        "that refusal is the one this service answers for an unknown endpoint, got {body}"
    );
}

/// `DryRun` "checks whether you have the required permissions for the action, without actually
/// making the request … If you have the required permissions, the error response is
/// DryRunOperation": the probe answers that verdict and reads nothing — not even the endpoint
/// the request names — while `DryRun=false` is an ordinary report.
#[tokio::test]
async fn a_dry_run_probe_answers_the_permitted_verdict_and_reads_nothing() {
    let (router, engine) = super::ec2_query::emulator();
    let endpoint = seed_endpoint(&engine, "the probed endpoint");
    let network = "10.3.0.0/16";
    authorize(&router, "the probed endpoint", &endpoint, network).await;

    // Both an endpoint this account holds and one it does not: the flag is a question about
    // the CALLER, so neither is answered about the endpoint.
    for (case, named) in [
        ("a probe of an endpoint this account holds", endpoint.as_str()),
        ("a probe of an endpoint it does not hold", ABSENT_ENDPOINT),
    ] {
        let (status, body) = call(
            &router,
            DESCRIBE,
            &[p("ClientVpnEndpointId", named), p("DryRun", "true")],
        )
        .await;
        assert_eq!(
            status, DRY_RUN_OPERATION_STATUS,
            "case {case:?}: expected HTTP {DRY_RUN_OPERATION_STATUS}, got {status} with body \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            DRY_RUN_OPERATION,
            "case {case:?}: expected the permitted verdict, got {body}"
        );
        assert_eq!(
            error_message(&body),
            DRY_RUN_OPERATION_MESSAGE,
            "case {case:?}: expected the sentence EC2 words that verdict with, got {body}"
        );
    }

    // `DryRun=false` is not a probe: it is the ordinary report.
    let (status, body) = call(
        &router,
        DESCRIBE,
        &[
            p("ClientVpnEndpointId", &endpoint),
            p("DryRun", "false"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "DryRun=false is an ordinary call: got {status} with body {body}"
    );
    assert_eq!(
        elements(&body, "destinationCidr"),
        vec![network.to_string()],
        "DryRun=false reports the endpoint's rule, got {body}"
    );
    assert_eq!(
        element(&body, "nextToken"),
        None,
        "a single-rule report is complete, so it mints no token, got {body}"
    );

    // The probes consumed nothing: the rule is still reported afterwards.
    let (networks, _) = report(&router, "after the probes", &endpoint).await;
    assert_eq!(
        networks,
        vec![network.to_string()],
        "the probes left the endpoint's rules as they were, got {networks:?}"
    );
}

/// `count` documented filter entries, each naming a value no rule carries: a request whose
/// FILTER COUNT is the only thing under test.
fn filter_count(count: usize) -> Vec<Param> {
    let entry: (&str, &[&str]) = ("description", &["no rule carries this description"]);
    let entries: Vec<(&str, &[&str])> = vec![entry; count];
    filters(&entries)
}

/// One documented filter carrying `count` values.
fn filter_with_values(count: usize) -> Vec<Param> {
    let values: Vec<String> = (0..count)
        .map(|index| format!("10.{}.{}.0/24", index / 256, index % 256))
        .collect();
    let borrowed: Vec<&str> = values.iter().map(String::as_str).collect();
    filters(&[("destination-cidr", &borrowed)])
}

/// One documented filter carrying one value of `bytes` bytes.
fn filter_value_of_bytes(bytes: usize) -> Vec<Param> {
    let value = "a".repeat(bytes);
    filters(&[("description", &[value.as_str()])])
}

/// The matching this report does costs filters x values x value length x stored rules, and the
/// model bounds none of them, so the service publishes a ceiling for each: a request AT a
/// ceiling is served, and one PAST it is refused with the code for that class rather than
/// answered a silently narrowed report.
#[tokio::test]
async fn a_request_at_the_filter_ceilings_is_served_and_one_past_them_is_refused() {
    let (router, engine) = super::ec2_query::emulator();
    let endpoint = seed_endpoint(&engine, "the endpoint the ceilings are read on");
    authorize(&router, "the ceilings", &endpoint, "10.4.0.0/16").await;

    let served: Vec<ServedRow> = vec![
        (
            format!("{MAX_FILTERS} filters, the ceiling itself"),
            filter_count(MAX_FILTERS),
        ),
        (
            format!("{MAX_FILTER_VALUES} values of one filter, the ceiling itself"),
            filter_with_values(MAX_FILTER_VALUES),
        ),
        (
            format!("a {MAX_FILTER_VALUE_BYTES}-byte filter value, the ceiling itself"),
            filter_value_of_bytes(MAX_FILTER_VALUE_BYTES),
        ),
    ];
    for (case, extra) in served {
        let mut params = vec![p("ClientVpnEndpointId", &endpoint)];
        params.extend(extra);
        let (status, body) = call(&router, DESCRIBE, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {DESCRIBE}, got {status} with body {body}"
        );
    }

    let refused: Vec<RefusedRow> = vec![
        (
            format!("one filter past {MAX_FILTERS}"),
            filter_count(MAX_FILTERS + 1),
            INVALID_PARAMETER_VALUE,
        ),
        (
            format!("one value past {MAX_FILTER_VALUES}"),
            filter_with_values(MAX_FILTER_VALUES + 1),
            FILTER_LIMIT_EXCEEDED,
        ),
        (
            format!("one byte past {MAX_FILTER_VALUE_BYTES}"),
            filter_value_of_bytes(MAX_FILTER_VALUE_BYTES + 1),
            INVALID_PARAMETER_VALUE,
        ),
    ];
    for (case, extra, expected) in refused {
        let mut params = vec![p("ClientVpnEndpointId", &endpoint)];
        params.extend(extra);
        let (status, body) = call(&router, DESCRIBE, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from {DESCRIBE}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            expected,
            "case {case:?}: expected the code {expected}, got {body}"
        );
        assert!(
            !error_message(&body).is_empty(),
            "case {case:?}: a refusal carries the sentence that says what was wrong, got {body}"
        );
    }

    // Every refusal above is about the REQUEST, so the endpoint's rule is still reported.
    let (networks, _) = report(&router, "after the refusals", &endpoint).await;
    assert_eq!(
        networks,
        vec!["10.4.0.0/16".to_string()],
        "the refused requests left the endpoint's rules as they were, got {networks:?}"
    );
}
