// SPDX-License-Identifier: CC0-1.0

//! The api mapping a CloudFormation stack declares, EXERCISED at the address the custom domain
//! name of that same stack publishes.
//!
//! RULE: **`DomainNameConfigurations[].ApiGatewayDomainName` is the endpoint a caller points its
//! own DNS record at and then DIALS, so every reader of a custom domain name publishes an address
//! THIS emulator accepts connections on — whoever created the record, a direct `CreateDomainName`
//! or the `AWS::ApiGatewayV2::DomainName` a stack declares — and a request made at that address
//! carrying the domain name as its `Host` is served by the `{ApiId, Stage}` of the api mapping
//! whose `ApiMappingKey` its path begins with. So the routing effect of a mapping is observable at
//! the address the control plane published, and a request the record answers nothing for, or one
//! naming a host no record of the account stands for, is refused there rather than served by
//! another api.**
//!
//! Two crates have to agree for that to hold — CloudFormation declares the domain name, the apis
//! and the mappings and makes the calls, API Gateway v2 settles the address, opens the socket and
//! serves the requests — so the suite lives here rather than in either of them. What the owning
//! crate's own suites pin and this one does not restate: the form of the value a DIRECT create
//! publishes, the hosted-zone id beside it, and the whole mapping-key table
//! (`services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/custom_domain_published_host_is_served.rs`
//! and `.../tests/all/custom_domain_mapping_invoke.rs`).
//!
//! The rows span what the rule generalises over: which of the stack's two mappings answers (the one
//! at the domain's root and the one under a key), which api — and so which upstream — that mapping
//! names, the path left under the matched base path (the domain's root, the key itself, a path the
//! mapped stage has no route for, a path under the key that stage has no route for), and the `Host`
//! the client sends (the declared domain name, and a name of the caller's own that no record of the
//! account stands for). The recorded case is ONE row: the root mapping answering the domain's root.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::cloudformation_apigatewayv2_resources::{
    apigatewayv2, build_router, create_stack, describe_stack, every_output_has_a_value, member,
    REGION,
};
use crate::cloudformation_provisions_stack_resources::xml_text;

/// The account id every ARN this emulator mints carries, and the certificate the declared endpoint
/// presents: a literal ARN, because what is under test is the address the record publishes and the
/// mapping that answers there, and API Gateway takes the certificate ARN as configuration it
/// reports back.
const ACCOUNT_ID: &str = "000000000000";

/// The stack every row below is deployed from, and the custom domain name it declares.
const STACK: &str = "cfn-apigwv2-mapping-served";
const DOMAIN: &str = "cfn-apigwv2-mapping-served.example.com";

/// A host of the CALLER's own that names no custom domain name of the account — what a client that
/// dialled this address for another name sends.
const ANOTHER_NAME: &str = "elsewhere.example.net";

/// The quick-create route every api of the stack carries (`Api$RouteKey`, "This property is part of
/// quick create"), and the stage quick create deploys it to, which is the stage both mappings name.
const ROUTE_KEY: &str = "ANY /";
const ROOT_STAGE: &str = "$default";

/// The base path the second mapping is written under, and the path a client asks the domain name
/// for to reach it.
const MAPPING_KEY: &str = "orders";

/// The upstream each api fronts — one per api, so a served answer names WHICH api the matched
/// mapping selected. An `HTTP_PROXY` target over the network this emulator opens no connection to:
/// the caller is sent there with the redirect that preserves its method and body, and reaching that
/// redirect is what proves the request resolved to the route's own integration.
const ROOT_UPSTREAM: &str = "https://root-upstream.example.test/orders";
const KEYED_UPSTREAM: &str = "https://keyed-upstream.example.test/orders";

/// The status a request that reached a route's `HTTP_PROXY` integration is answered with.
const SENT_TO_THE_UPSTREAM: u16 = 307;

/// The gateway's own answer for a path the stage the mapping named holds no route for.
const NOT_FOUND: u16 = 404;
const NOT_FOUND_MESSAGE: &str = "Not Found";

/// The status the address answers a request whose `Host` is not the name it was published for — the
/// status for a server unwilling to answer for the authority a request named (RFC 9110 §15.5.22).
const MISDIRECTED_REQUEST: u16 = 421;

/// The stack status a completed create reaches.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// How long this suite keeps asking whether a clock-owed transition has come due, and how long it
/// waits between looks: the wait is on the CONDITION, and the deadline is only the point past which
/// the suite stops looking. Generous on purpose, so a loaded host never decides the outcome;
/// nothing here asserts on elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// How long ONE dial and ONE exchange on the published address may take. All of it is in this
/// process; a case that cannot finish inside it has found a defect, not a slow machine.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(30);

/// The zone RFC 6761 reserves for the loopback interface. A NAME under it is no address a client
/// can dial: nothing on the machine a client runs on resolves one, so a record publishing it hands
/// its caller a value that reaches nothing at all.
const RESERVED_ZONE_SUFFIX: &str = ".localhost";

/// The name RFC 6761 reserves for the loopback interface itself, which a published authority may
/// name its host by — a client on this machine resolves it, unlike a name UNDER that zone.
const LOOPBACK_NAME: &str = "localhost";

/// The certificate ARN the declared endpoint names.
fn certificate_arn() -> String {
    format!("arn:aws:acm:{REGION}:{ACCOUNT_ID}:certificate/3b9f0e2c-7a41-4c08-9d6e-5f2a1b3c4d5e")
}

/// The template the stack deploys: the custom domain name, two quick-created HTTP apis with an
/// upstream apiece, and the two api mappings that bind them to the domain — one at its root and one
/// under a key — with an output per identifier a client reads the resources back by.
fn template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Domain": {
                "Type": "AWS::ApiGatewayV2::DomainName",
                "Properties": {
                    "DomainName": DOMAIN,
                    "DomainNameConfigurations": [{
                        "EndpointType": "REGIONAL",
                        "CertificateArn": certificate_arn(),
                        "SecurityPolicy": "TLS_1_2"
                    }]
                }
            },
            "RootApi": {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": {
                    "Name": format!("{STACK}-root"),
                    "ProtocolType": "HTTP",
                    "RouteKey": ROUTE_KEY,
                    "Target": ROOT_UPSTREAM
                }
            },
            "KeyedApi": {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": {
                    "Name": format!("{STACK}-keyed"),
                    "ProtocolType": "HTTP",
                    "RouteKey": ROUTE_KEY,
                    "Target": KEYED_UPSTREAM
                }
            },
            "RootMapping": {
                "Type": "AWS::ApiGatewayV2::ApiMapping",
                "Properties": {
                    "ApiId": { "Ref": "RootApi" },
                    "DomainName": { "Ref": "Domain" },
                    "Stage": ROOT_STAGE
                }
            },
            "KeyedMapping": {
                "Type": "AWS::ApiGatewayV2::ApiMapping",
                "Properties": {
                    "ApiId": { "Ref": "KeyedApi" },
                    "DomainName": { "Ref": "Domain" },
                    "Stage": ROOT_STAGE,
                    "ApiMappingKey": MAPPING_KEY
                }
            }
        },
        "Outputs": {
            "DomainName": { "Value": { "Ref": "Domain" } },
            "RegionalDomainName": {
                "Value": { "Fn::GetAtt": ["Domain", "RegionalDomainName"] }
            },
            "RootApiId": { "Value": { "Ref": "RootApi" } },
            "KeyedApiId": { "Value": { "Ref": "KeyedApi" } },
            "RootMappingId": { "Value": { "Fn::GetAtt": ["RootMapping", "ApiMappingId"] } },
            "KeyedMappingId": { "Value": { "Fn::GetAtt": ["KeyedMapping", "ApiMappingId"] } }
        }
    })
    .to_string()
}

/// What a row expects the published address to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The request reached the route of the api the matched mapping names, and is sent to that
    /// api's own upstream.
    SentTo(&'static str),
    /// The request reached the stage the matched mapping names, which holds no route for the path
    /// left under the base path.
    NoRoute,
    /// The address answers for one record, and this request named another host.
    NotThisDomainName,
}

/// One request made at the published address.
struct Row {
    case: &'static str,
    /// The `Host` the client sends: `None` for the custom domain name the stack declared, which is
    /// what a client that pointed its own DNS record at the published address sends.
    host: Option<&'static str>,
    path: &'static str,
    expected: Expected,
}

const ROWS: &[Row] = &[
    Row {
        case: "the recorded case: the mapping at the domain's root serves the domain's root",
        host: None,
        path: "/",
        expected: Expected::SentTo(ROOT_UPSTREAM),
    },
    Row {
        case: "the mapping under a key serves the path its ApiMappingKey claims, from the OTHER \
               api",
        host: None,
        path: "/orders",
        expected: Expected::SentTo(KEYED_UPSTREAM),
    },
    Row {
        case: "a path the stage the root mapping names holds no route for",
        host: None,
        path: "/items",
        expected: Expected::NoRoute,
    },
    Row {
        case: "a path under the key the keyed api's stage holds no route for",
        host: None,
        path: "/orders/42",
        expected: Expected::NoRoute,
    },
    Row {
        case: "a Host naming no custom domain name of the account",
        host: Some(ANOTHER_NAME),
        path: "/",
        expected: Expected::NotThisDomainName,
    },
];

/// What one request to the published address was answered with.
#[derive(Debug)]
struct Answered {
    status: u16,
    /// The `Location` an answer that sent the caller to an upstream carries.
    location: Option<String>,
    body: String,
}

impl Answered {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

/// Send one `GET path` to `authority` with `host` as the `Host` header, over a real connection, and
/// read the whole answer. The address is published for `https` callers and reads the first byte of
/// the connection itself, so a plaintext request is the client that holds the published value and
/// nothing else.
///
/// The connection is made to the LOOPBACK interface the core binds its listeners on, on the `port`
/// the published authority names ([`dialable_port`]) — the only address this suite dials.
async fn exchange(case: &str, authority: &str, port: u16, host: &str, path: &str) -> Answered {
    let connecting = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port));
    let mut stream = tokio::time::timeout(EXCHANGE_TIMEOUT, connecting)
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: {authority} did not accept a connection in time"))
        .unwrap_or_else(|error| {
            panic!("case {case:?}: {authority} refused a connection: {error}")
        });
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    tokio::time::timeout(EXCHANGE_TIMEOUT, stream.write_all(request.as_bytes()))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: the request was not written in time"))
        .unwrap_or_else(|error| panic!("case {case:?}: the request was not written: {error}"));
    let mut raw = Vec::new();
    tokio::time::timeout(EXCHANGE_TIMEOUT, stream.read_to_end(&mut raw))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: {authority} did not answer in time"))
        .unwrap_or_else(|error| panic!("case {case:?}: the answer was not read: {error}"));
    let answered = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = answered
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("case {case:?}: expected an HTTP answer, got {answered:?}"));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: expected a status line, got {head:?}"));
    let location = head
        .lines()
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _value)| name.trim().eq_ignore_ascii_case("location"))
        .map(|(_name, value)| value.trim().to_string());
    Answered {
        status,
        location,
        body: body.to_string(),
    }
}

/// Deploy the stack and answer its outputs, having waited for the CONDITION a completed create is.
async fn deployed(router: &MultiServiceRouter, case: &str) -> BTreeMap<String, String> {
    create_stack(router, case, STACK, &template()).await;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = describe_stack(router, case, STACK).await;
        let reported = xml_text(&described, "StackStatus").unwrap_or_default();
        if reported == CREATE_COMPLETE {
            return every_output_has_a_value(case, &described);
        }
        assert!(
            !(reported.ends_with("_FAILED") || reported.contains("ROLLBACK")),
            "case {case:?}: the stack must reach {CREATE_COMPLETE}, got {reported:?} with \
             {described}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never reached {CREATE_COMPLETE}, last answer {described}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The first `DomainNameConfigurations` entry of the declared record, once its
/// `DomainNameStatus` has reached `AVAILABLE` — the CONDITION a caller polls for before it points
/// its own DNS record at the published value.
async fn available_endpoint(router: &MultiServiceRouter, case: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, read) =
            apigatewayv2(router, "GET", &format!("/v2/domainnames/{DOMAIN}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetDomainName({DOMAIN:?}) must answer 200, got {status} with {read}"
        );
        let endpoint = read["domainNameConfigurations"]
            .as_array()
            .and_then(|entries| entries.first())
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the record must report the declared endpoint, got {read}")
            });
        if endpoint.get("domainNameStatus").and_then(Value::as_str) == Some("AVAILABLE") {
            return endpoint;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the record never reported DomainNameStatus AVAILABLE, last answer \
             {read}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Assert `published` is an address a client that was handed it can DIAL as given, and answer the
/// PORT it names: an address of THIS process carrying the port the core assigned the socket the
/// record is served on — never a name this emulator minted, which no resolver on this machine
/// answers for.
///
/// The host is held to naming the interface the core binds its listeners on, which it may do as an
/// address literal or as the name RFC 6761 reserves for that interface — both of which a client
/// resolves on the machine this emulator runs on.
fn dialable_port(case: &str, published: &str) -> u16 {
    assert!(
        !published.to_ascii_lowercase().ends_with(RESERVED_ZONE_SUFFIX),
        "case {case:?}: a published endpoint may not be a name this emulator minted under the zone \
         reserved for the loopback interface, which nothing on this machine resolves, got \
         {published:?}"
    );
    let (host, port) = published
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: expected a published host:port, got {published:?}"));
    let port: u16 = port
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected a port a client can dial, got {published:?}"));
    assert!(
        port > 0,
        "case {case:?}: expected a port a client can dial, got {published:?}"
    );
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let names_this_machine = host
        .parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback())
        || host.eq_ignore_ascii_case(LOOPBACK_NAME);
    assert!(
        names_this_machine,
        "case {case:?}: expected the interface the core binds its listeners on, named as an \
         address or as {LOOPBACK_NAME:?}, got {published:?}"
    );
    port
}

/// The mapping `id` of the declared record, read back through `GetApiMapping`.
async fn read_mapping(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, read) = apigatewayv2(
        router,
        "GET",
        &format!("/v2/domainnames/{DOMAIN}/apimappings/{id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetApiMapping({id:?}) must answer 200, got {status} with {read}"
    );
    read
}

/// The value the stack published under `name`.
fn output(outputs: &BTreeMap<String, String>, case: &str, name: &str) -> String {
    outputs
        .get(name)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack must output {name:?}, got {outputs:?}"))
}

/// RULE: a stack-deployed custom domain name publishes an address this emulator accepts connections
/// on, and the api mappings the same stack declared decide which api and which stage answer a
/// request made there under the domain name's own `Host`.
#[tokio::test(flavor = "multi_thread")]
async fn a_stack_deployed_api_mapping_routes_at_the_address_its_domain_publishes() {
    let case = "a stack declaring a domain name, two quick-created apis and two mappings";
    let router = build_router();
    let outputs = deployed(&router, case).await;
    assert_eq!(
        output(&outputs, case, "DomainName"),
        DOMAIN,
        "case {case:?}: the Ref of the domain is the name the template declared, got {outputs:?}"
    );

    // The control plane first: each mapping reads back with the api the template bound it to and
    // the stage it names, which is what a client checks before it sends the domain any traffic.
    for (output_name, api_output, key) in [
        ("RootMappingId", "RootApiId", None),
        ("KeyedMappingId", "KeyedApiId", Some(MAPPING_KEY)),
    ] {
        let id = output(&outputs, case, output_name);
        let mapping = read_mapping(&router, case, &id).await;
        assert_eq!(
            member(case, &mapping, "apiId"),
            output(&outputs, case, api_output),
            "case {case:?}: {output_name} must name the api the template bound it to, got {mapping}"
        );
        assert_eq!(
            member(case, &mapping, "stage"),
            ROOT_STAGE,
            "case {case:?}: {output_name} must name the declared stage, got {mapping}"
        );
        assert_eq!(
            mapping.get("apiMappingKey").and_then(Value::as_str),
            key,
            "case {case:?}: {output_name} must carry the declared ApiMappingKey, got {mapping}"
        );
    }

    // The published endpoint: the value an AVAILABLE record reports is the address this emulator
    // answers it at, and it is what the stack published for the resource as well — so a client
    // holding either dials the same socket.
    let endpoint = available_endpoint(&router, case).await;
    let published = member(case, &endpoint, "apiGatewayDomainName");
    let port = dialable_port(case, &published);
    assert_eq!(
        output(&outputs, case, "RegionalDomainName"),
        published,
        "case {case:?}: the stack must publish the endpoint API Gateway v2 reports for the record, \
         got {outputs:?}"
    );

    // And the mappings' own effect, at that address, over a real connection.
    for row in ROWS {
        let case = row.case;
        let host = row.host.unwrap_or(DOMAIN);
        let answered = exchange(case, &published, port, host, row.path).await;
        match row.expected {
            Expected::SentTo(upstream) => {
                assert_eq!(
                    answered.status, SENT_TO_THE_UPSTREAM,
                    "case {case:?}: expected HTTP {SENT_TO_THE_UPSTREAM} from the mapped stage's \
                     integration, got {answered:?}"
                );
                assert_eq!(
                    answered.location.as_deref(),
                    Some(upstream),
                    "case {case:?}: expected the upstream of the api the matched mapping names, \
                     got {answered:?}"
                );
            }
            Expected::NoRoute => {
                assert_eq!(
                    answered.status, NOT_FOUND,
                    "case {case:?}: expected HTTP {NOT_FOUND} from the mapped stage, got \
                     {answered:?}"
                );
                assert_eq!(
                    answered.json(),
                    json!({ "message": NOT_FOUND_MESSAGE }),
                    "case {case:?}: expected the gateway's own body for a path no route matches, \
                     got {answered:?}"
                );
                assert_eq!(
                    answered.location, None,
                    "case {case:?}: a path no route matches reaches no integration, got \
                     {answered:?}"
                );
            }
            Expected::NotThisDomainName => {
                assert_eq!(
                    answered.status, MISDIRECTED_REQUEST,
                    "case {case:?}: expected HTTP {MISDIRECTED_REQUEST} for a Host this address \
                     answers for no record of, got {answered:?}"
                );
                assert_eq!(
                    answered.location, None,
                    "case {case:?}: a misdirected request reaches no integration, got {answered:?}"
                );
            }
        }
    }
}
