// SPDX-License-Identifier: CC0-1.0

//! WHAT a custom domain name publishes for the endpoint that serves it, as a DNS name.
//!
//! RULE: `DomainNameConfiguration$ApiGatewayDomainName` is "the domain name associated with the
//! regional endpoint for this custom domain name", the value a caller points its own DNS record
//! at — and the `CNAME` or Route 53 ALIAS it writes may carry neither a port nor an address
//! literal. So the published value is a DNS HOST NAME: a PORTLESS, MULTI-LABEL name — the
//! record's own minted id behind `d-`, the `execute-api` label and the Region the record was
//! created in, written over the zone this emulator announces its own names in — whose PARENT ZONE
//! can be asked for name servers and whose name servers answer it. An `<address>:<port>`
//! authority is no value of the member at all: it carries a port, its leading labels are numeric
//! and it lies in no zone, so a caller that does exactly what the member documents can neither
//! write the record nor find a server to ask. The ADDRESS the published name stands for is this
//! emulator's own — the socket the create opened for the record, whose port a client of this
//! machine reads from the control plane — and the name is recorded as a plane this emulator
//! answers at, which is where a resolver of this emulator reads what a record pointed at the
//! value resolves to, and is withdrawn when the domain name is deleted.
//!
//! The rows differ along what the rule generalises over: the Region the create is signed for
//! (which the name carries a label of, including one whose name carries a digit and one spelled
//! in capitals), the address the creating request reached this emulator at (a loopback literal,
//! the loopback name, a bracketed IPv6 literal, one of AWS's own hosts), the form of the domain
//! name (a plain name, a wildcard record, a single label), and the reader the value is taken
//! from (the create's own answer and `GetDomainName`).
//!
//! The same rule holds for API Gateway's own `DomainName$regionalDomainName`, which is composed
//! by the same shared seam (`service_common::regional_custom_domain_host`) and pinned by
//! `service-com-amazonaws-apigateway-backplanecontrolservice`'s own
//! `regional_endpoint_host_publication` suite.

use serde_json::{json, Value};

use crate::api_lifecycle::{
    call_at_host, emulator_with_engine, publishes_an_endpoint_host_name,
    served_domain_name_authority, ENDPOINT_LABEL,
};
use crate::domain_name_lifecycle::certificate_arn;

/// The zone an emulator reached at an ADDRESS announces its own names in: every request of this
/// suite reaches the router in process, so there is no endpoint host of this emulator's own to
/// read a zone off (`service_common::data_plane_addressing::LOOPBACK_ZONE`).
const ANNOUNCED_ZONE: &str = service_common::data_plane_addressing::LOOPBACK_ZONE;

/// The service recorded as answering at the published name: this service's own data-plane
/// signing name (`state::EXECUTE_API_LABEL`).
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// The status `DeleteDomainName` answers (`state::ACCEPTED_TEARDOWN_STATUS`).
const TEARDOWN_ACCEPTED: u16 =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::ACCEPTED_TEARDOWN_STATUS;

/// One row: the Region the create is signed for, the address it reached this emulator at, and the
/// domain name created.
struct Row {
    case: &'static str,
    region: &'static str,
    reached: &'static str,
    domain: &'static str,
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "a record created through a loopback address",
        region: "us-west-2",
        reached: "127.0.0.1:9297",
        domain: "shop.dnsname.example.com",
    },
    Row {
        case: "a record created through the loopback name, in another Region",
        region: "us-east-1",
        reached: "localhost:9297",
        domain: "api.dnsname.example.net",
    },
    Row {
        case: "a wildcard record created through a bracketed IPv6 literal",
        region: "eu-west-3",
        reached: "[::1]:9297",
        domain: "*.stores.dnsname.example.com",
    },
    Row {
        case: "a single-label record in a Region whose name carries a digit",
        region: "ap-southeast-4",
        reached: "127.0.0.1:9297",
        domain: "internal-dnsname",
    },
    Row {
        case: "a record created by a client that resolves AWS's own hosts",
        region: "us-west-2",
        reached: "apigatewayv2.us-west-2.amazonaws.com",
        domain: "aws.dnsname.example.org",
    },
];

/// Create the row's record and answer the whole resource the create reported.
async fn created(
    emulator: &::smithy_server_runtime::MultiServiceRouter,
    row: &Row,
) -> Value {
    let (status, created) = call_at_host(
        emulator,
        row.reached,
        row.region,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": row.domain,
            "domainNameConfigurations": [{
                "certificateArn": certificate_arn("dns-name"),
                "endpointType": "REGIONAL",
            }],
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {:?}: expected 201 from CreateDomainName, got {status} {created}",
        row.case
    );
    created
}

/// The one `apiGatewayDomainName` every configuration of `record` reports.
fn published_host(case: &str, record: &Value) -> String {
    let entries = record
        .get("domainNameConfigurations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !entries.is_empty(),
        "case {case:?}: expected the record's configurations, got {record}"
    );
    let hosts: Vec<String> = entries
        .iter()
        .map(|entry| {
            entry
                .get("apiGatewayDomainName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert!(
        hosts.iter().all(|host| *host == hosts[0]),
        "case {case:?}: expected one endpoint host per record, got {hosts:?}"
    );
    hosts[0].clone()
}

/// Assert `published` is the DNS host name of the endpoint serving a record created in `region`:
/// the labels the rule states, carrying no port and no address literal, with a parent zone a
/// resolver can be asked for name servers.
fn assert_endpoint_host_name(case: &str, published: &str, region: &str) {
    assert!(
        !published.contains(':'),
        "case {case:?}: a published endpoint host carries no port, got {published:?}"
    );
    assert!(
        published.parse::<std::net::IpAddr>().is_err(),
        "case {case:?}: a published endpoint host is no address literal, got {published:?}"
    );
    assert!(
        publishes_an_endpoint_host_name(published),
        "case {case:?}: expected the host name of this record's own endpoint, got {published:?}"
    );
    let labels: Vec<&str> = published.split('.').collect();
    assert!(
        labels[0].starts_with("d-") && labels[0].len() > "d-".len(),
        "case {case:?}: expected the endpoint's own id behind `d-`, got {published:?}"
    );
    assert_eq!(
        labels[1], ENDPOINT_LABEL,
        "case {case:?}: expected the {ENDPOINT_LABEL} label, got {published:?}"
    );
    assert_eq!(
        labels[2],
        region.to_ascii_lowercase(),
        "case {case:?}: expected the Region the record was created in, got {published:?}"
    );
    assert_eq!(
        labels[3..].join("."),
        ANNOUNCED_ZONE,
        "case {case:?}: expected the zone this emulator announces its own names in, got \
         {published:?}"
    );
    // The leg that was unreachable while an authority was published: the zone HOLDING the name,
    // which is what a caller asks for name servers before pointing a record of its own at it.
    let parent = published
        .split_once('.')
        .map(|(_label, parent)| parent.to_string())
        .unwrap_or_default();
    assert!(
        parent.split('.').count() >= 2 && !parent.contains(':'),
        "case {case:?}: expected a parent zone that can be asked for its name servers, got \
         {parent:?}"
    );
}

/// The signing name recorded as answering at `authority`, read out of the register a resolver of
/// this emulator reads an announced name by (`service_common::published_data_planes`).
fn answering_service(engine: &engine::InMemoryEngine, authority: &str) -> Option<String> {
    service_common::published_data_planes::PublishedPlanes::of(engine)
        .expect("the engine vends the register of announced addresses")
        .answering_service(authority)
}

/// RULE: every regional custom domain name publishes the DNS host name of its own endpoint —
/// portless, multi-label, in the zone this emulator announces in — every reader reports that one
/// name, the name is announced as one this emulator answers at, and it stands for the address the
/// record is served at.
#[tokio::test]
async fn a_custom_domain_name_publishes_the_dns_host_name_of_its_endpoint() {
    let (emulator, engine) = emulator_with_engine();
    let mut published_hosts: Vec<String> = Vec::new();

    for row in ROWS {
        let case = row.case;
        let created = created(&emulator, row).await;
        let published = published_host(case, &created);
        assert_endpoint_host_name(case, &published, row.region);

        // Every reader reports the one name the create assigned: it is stored, not minted per
        // read, and a reader that reached this emulator at another address reports the same one.
        let (status, read) = call_at_host(
            &emulator,
            "127.0.0.1:9297",
            row.region,
            "GET",
            &format!("/v2/domainnames/{}", row.domain),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetDomainName, got {status} {read}"
        );
        assert_eq!(
            published_host(case, &read),
            published,
            "case {case:?}: expected GetDomainName to report {published:?}, got {read}"
        );

        // The name is announced as one this emulator answers at, which is how a Route 53 record
        // pointed at it resolves here.
        assert_eq!(
            answering_service(&engine, &published).as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected the published name to be announced as this emulator's, got \
             nothing for {published:?}"
        );

        // And it STANDS FOR an address of this emulator's own: the socket the create opened for
        // the record, on the interface the core binds its listeners on, whose port a client of
        // this machine reads from the control plane rather than from the name.
        let served_at = served_domain_name_authority(&engine, row.domain);
        let address: std::net::SocketAddr = served_at.parse().unwrap_or_else(|error| {
            panic!("case {case:?}: the address {served_at:?} is no address: {error}")
        });
        assert!(
            address.ip().is_loopback() && address.port() != 0,
            "case {case:?}: expected an address of this machine a client can dial, got \
             {served_at:?}"
        );
        assert_eq!(
            answering_service(&engine, &served_at).as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected the address the name stands for to answer for this service \
             too, got nothing for {served_at:?}"
        );
        published_hosts.push(published);
    }

    // One endpoint host per record: two records of one account are reached at two names.
    let mut unique = published_hosts.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        published_hosts.len(),
        "expected one published endpoint host per record, got {published_hosts:?}"
    );

    // The delete takes the record's socket and its announced name with it: nothing of this
    // emulator answers for a name whose record is gone.
    let (status, deleted) = call_at_host(
        &emulator,
        "127.0.0.1:9297",
        ROWS[0].region,
        "DELETE",
        &format!("/v2/domainnames/{}", ROWS[0].domain),
        None,
    )
    .await;
    assert_eq!(
        status, TEARDOWN_ACCEPTED,
        "expected {TEARDOWN_ACCEPTED} from DeleteDomainName, got {status} {deleted}"
    );
    assert_eq!(
        answering_service(&engine, &published_hosts[0]),
        None,
        "expected the deleted record's name to be withdrawn, got a plane still answering for \
         {:?}",
        published_hosts[0]
    );
    assert_eq!(
        answering_service(&engine, &published_hosts[1]).as_deref(),
        Some(SERVED_BY),
        "expected the records that remain to keep answering for their own names"
    );
}
