// SPDX-License-Identifier: CC0-1.0

//! The endpoint host a custom domain name PUBLISHES, and the address it stands for, which serves
//! the stage its api mapping names.
//!
//! The rule these cases assert, one level above the recorded case (one regional custom domain
//! name whose published endpoint a client was then asked to connect to):
//!
//! > A member that hands a caller an endpoint to point a DNS record at —
//! > `DomainNameConfiguration$ApiGatewayDomainName`, the endpoint a caller points its own DNS
//! > record at and then connects to — carries a DNS HOST NAME, portless and multi-label, in a
//! > zone a resolver of this emulator answers with the interface the core binds its listeners on;
//! > the PORT a client on this machine dials is read from the same record's own plane, because
//! > this emulator's sockets land on ports the core assigns and nothing of it answers on the port
//! > a scheme implies. So a client that resolves the published name and opens a connection to the
//! > address it stands for, carrying the custom domain name as its `Host`, is served by the
//! > `{ApiId, Stage}` of the api mapping whose key its path begins with.
//!
//! Nothing here reads a NAME out of this emulator's internals: every row asserts the string a
//! READER of the record published, and every served row is answered by a FUNCTION that ran and
//! reports which api, which stage and which path it was given — so a row proves the published
//! endpoint reaches the mapped stage rather than merely that something answered.
//!
//! The rows span what the rule generalises over: the form of the domain name (a plain name, a
//! wildcard record, a single label), the api mapping that selects the stage (none, a
//! one-segment key, a two-segment key), the `Host` a client of the address sends (the custom
//! domain name a caller pointed at it, a label a wildcard record stands for, and the served
//! address itself), and the path under the key. Each record is answered at an address of its
//! own, so the rows also pin that two records publish two distinct endpoint hosts.

use serde_json::{json, Value};

use crate::api_lifecycle::{publishes_an_endpoint_host_name, served_domain_name_authority};
use crate::custom_domain_mapping_invoke::{control, given_mapping, request_as, ECHO};
use crate::http_api_backend_dispatch::{
    emulator_with_lambda, given_api, given_function, lambda_integration,
};

/// The status a request the mapped stage served is answered with: the function's own.
const SERVED: u16 = 200;

/// The stage the one api of this suite is deployed on, which every served row must report —
/// a NAMED stage, so a row proves the mapping chose the stage and not merely the api.
const STAGE: &str = "prod";

/// The route every row's path matches, and the path under each mapping key that matches it.
const ROUTE_KEY: &str = "ANY /items";
const ROUTE_PATH: &str = "/items";

/// The certificate every record names — the endpoint a custom domain name presents one on. No
/// material is held for it, which is what makes this suite's connections plaintext ones the
/// published address negotiates in band.
const CERTIFICATE_ARN: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/11111111-2222-3333-4444-555555555555";

/// Where the `Host` of a row's request comes from.
#[derive(Clone, Copy, Debug)]
enum SentHost {
    /// The custom domain name the record was created for — what a client that resolved the
    /// caller's own DNS record sends.
    DomainName,
    /// A name the record merely STANDS FOR, which is what a wildcard record is created for.
    Covered(&'static str),
    /// The address this emulator serves the record at, which is what a client handed the
    /// published name and nothing else resolves it to.
    ServedAddress,
}

/// One row: the record created, the mapping over it, the request made to the published address,
/// and the path the stage must report it was asked for.
struct Row {
    case: &'static str,
    /// The custom domain name created, which is also the record's own key.
    domain: &'static str,
    /// The `ApiMappingKey` the stage is mapped under, or `None` for the mapping that answers
    /// every path no other claims.
    key: Option<&'static str>,
    /// The path the client asks the published address for.
    path: &'static str,
    /// The `Host` it carries.
    host: SentHost,
    /// The path the stage must report it was addressed at: the path the CLIENT wrote, base path
    /// and all, since nothing of the selection is consumed out of it.
    reported: &'static str,
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "a plain name, the mapping carrying no key",
        domain: "shop.dialled.example.com",
        key: None,
        path: ROUTE_PATH,
        host: SentHost::DomainName,
        reported: ROUTE_PATH,
    },
    Row {
        case: "a plain name dialled with the served address as the Host",
        domain: "api.dialled.example.net",
        key: None,
        path: ROUTE_PATH,
        host: SentHost::ServedAddress,
        reported: ROUTE_PATH,
    },
    Row {
        case: "a wildcard record and a one-segment mapping key",
        domain: "*.stores.dialled.example.com",
        key: Some("shop"),
        path: "/shop/items",
        host: SentHost::Covered("eu.stores.dialled.example.com"),
        reported: "/shop/items",
    },
    Row {
        case: "a single-label record and a two-segment mapping key",
        domain: "internal-dialled",
        key: Some("orders/v1"),
        path: "/orders/v1/items",
        host: SentHost::DomainName,
        reported: "/orders/v1/items",
    },
];

/// Create the row's custom domain name and answer the endpoint host its create PUBLISHED.
async fn created(emulator: &::smithy_server_runtime::MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let (status, created) = control(
        emulator,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": row.domain,
            "domainNameConfigurations": [{
                "certificateArn": CERTIFICATE_ARN,
                "endpointType": "REGIONAL",
            }],
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateDomainName answered {status} {created}"
    );
    published_address(case, &created)
}

/// The one `apiGatewayDomainName` every configuration entry of `record` reports.
fn published_address(case: &str, record: &Value) -> String {
    let entries = record
        .get("domainNameConfigurations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !entries.is_empty(),
        "case {case:?}: expected the record's configurations, got {record}"
    );
    let published: Vec<String> = entries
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
        published.iter().all(|value| *value == published[0]),
        "case {case:?}: expected one address per record, got {published:?}"
    );
    published[0].clone()
}

/// The endpoint host `GetDomainName` reports for `domain` — the reader a client of the member
/// goes through.
async fn read_address(
    emulator: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    domain: &str,
) -> String {
    let (status, read) = control(
        emulator,
        "GET",
        &format!("/v2/domainnames/{domain}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetDomainName answered {status} {read}"
    );
    published_address(case, &read)
}

/// RULE: the published endpoint host is a name, and the address it stands for serves the mapped
/// stage.
#[tokio::test(flavor = "multi_thread")]
async fn the_published_endpoint_host_stands_for_an_address_that_serves_the_mapped_stage() {
    let suite = "a custom domain name dialled at the address its published name stands for";
    let (emulator, engine) = emulator_with_lambda();
    let function = given_function(&emulator, &engine, suite, "domain-dial-echo", ECHO).await;
    let (api, _endpoint) = given_api(
        &emulator,
        suite,
        lambda_integration(&function, "2.0"),
        ROUTE_KEY,
        json!({ "stageName": STAGE, "autoDeploy": true }),
    )
    .await;

    let mut published_hosts: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.case;
        let published = created(&emulator, row).await;
        // The member is the host NAME a client points its own DNS record at, so it carries no
        // port at all.
        assert!(
            publishes_an_endpoint_host_name(&published),
            "case {case:?}: expected the host name of the endpoint serving the record, got \
             {published:?}"
        );
        // And every READER of the record publishes that same name: a client of the member
        // goes through the read.
        let read = read_address(&emulator, case, row.domain).await;
        assert_eq!(
            read, published,
            "case {case:?}: expected GetDomainName to report the host the create did, got \
             {read:?}"
        );
        // The ADDRESS that name stands for, which is what a client on this machine connects to:
        // the socket this emulator serves the record on, whose port the control plane holds.
        let served_at = served_domain_name_authority(&engine, row.domain);

        given_mapping(&emulator, case, row.domain, &api, STAGE, row.key).await;

        let host = match row.host {
            SentHost::DomainName => row.domain.to_string(),
            SentHost::Covered(name) => name.to_string(),
            SentHost::ServedAddress => served_at.clone(),
        };
        let answer = request_as(case, &served_at, row.path, &host).await;
        assert_eq!(
            answer.status, SERVED,
            "case {case:?}: expected {SERVED} from the mapped stage at the address {served_at:?} \
             published as {read:?}, got {} with {:?}",
            answer.status, answer.body
        );
        let served = answer.json();
        for (member, expected) in [
            ("api", api.as_str()),
            ("stage", STAGE),
            ("path", row.reported),
        ] {
            let reported = served.get(member).and_then(Value::as_str).unwrap_or_default();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the stage to report {member}={expected:?}, got \
                 {served}"
            );
        }
        published_hosts.push(read);
    }

    // Each record is answered at an endpoint of its own, so no two of them published the same
    // host — which is what makes the value the record's own endpoint rather than one label every
    // record of the account shares.
    for (index, host) in published_hosts.iter().enumerate() {
        for (other, another) in published_hosts.iter().enumerate() {
            assert!(
                index == other || host != another,
                "case {:?}: expected every record to publish its own endpoint host, got \
                 {published_hosts:?}",
                ROWS[index].case
            );
        }
    }
}
