// SPDX-License-Identifier: CC0-1.0

//! What an API MAPPING KEY of a custom domain name does to a request made at the address that
//! domain name publishes: which path the mapped api resolves a route against, which domain the
//! event reports, and how the two refusals of that front door are worded.
//!
//! The rule these cases assert, one level above the recorded case (one two-segment key, one
//! payload-format-`2.0` api, one request):
//!
//! > An `ApiMapping` binds a base path of a custom domain name to an `{ApiId, Stage}`
//! > (`ApiMapping$ApiMappingKey`, "the API mapping key"), and clients include that key in their
//! > requests. The LONGEST key the request's path begins with selects the mapping, the key is
//! > REMOVED from the path the api resolves a route against — whatever number of segments it has
//! > — and the event reports the domain the CLIENT addressed: under payload format `2.0`
//! > `rawPath` and `requestContext.http.path` are that key-stripped path and `routeKey` and
//! > `pathParameters` are the route it matched there, while under `1.0` `path` keeps the whole
//! > path the client wrote and `resource` is the matched route's own template. The HOST the
//! > event reports is the FRONT DOOR the request arrived at: `requestContext.domainName` is the
//! > custom domain name for a request made through one and the api's OWN endpoint host for a
//! > request made there, with `requestContext.domainPrefix` the first DNS label of whichever it
//! > reports. A path NO key of
//! > the record begins reaches no api at all and is refused `403` with the body
//! > `{"message":"Forbidden"}`; a path a key does begin whose remainder matches no route of the
//! > mapped stage reaches the api and is refused `404` with the body
//! > `{"message":"Not Found"}`.
//!
//! The mapping key and the `{ApiId, Stage}` it binds are modelled
//! (`CreateApiMapping`); the payload documents and the two refusals are recorded behaviour, which
//! this service already states once (`crate::service::data_plane`'s own
//! `FORBIDDEN_MESSAGE`/`NOT_FOUND_MESSAGE`).
//!
//! The host-identity rows span what THAT half of the rule generalises over: the leading label of
//! the custom domain name, how many labels it has, the depth of the key it binds the api under,
//! and the OTHER front door of the same api — its own endpoint, whose request reports that
//! endpoint's host rather than any name of the account.
//!
//! The rows span what the rule generalises over: the depth of the mapping key (one, two and
//! three segments), the payload format the mapped integration carries (both values
//! `Integration$PayloadFormatVersion` admits), the path under the key (a path the route matches,
//! one it does not, and the key itself), and the two shapes of unmapped path — one that begins no
//! key at all, and one that CONTINUES a key's last segment, which the key's own text does begin.
//!
//! Nothing asserted here is a value this emulator filled in: every served row is answered by a
//! FUNCTION that ran and reports the event members it was handed, and every refused row is read
//! off the wire.

use serde_json::{json, Value};

use crate::custom_domain_mapping_invoke::{given_domain_name, given_mapping, request_as, Answer};
use crate::http_api_backend_dispatch::{
    emulator_with_lambda, given_api, given_function, lambda_integration,
};

/// The custom domain name every case is made against — the record whose published address the
/// rows dial.
const DOMAIN: &str = "shop.mapped.example.com";

/// The status a request the mapped stage served is answered with: the function's own.
const SERVED: u16 = 200;

/// The refusal a path no key of the record begins takes: API Gateway's front door turns a request
/// that reaches no api of the account away with this status and body.
const NO_MAPPING: (u16, &str) = (403, "Forbidden");

/// The refusal a MAPPED path whose remainder matches no route takes: the api was reached and had
/// nothing to answer the path with.
const NO_ROUTE: (u16, &str) = (404, "Not Found");

/// The route each api declares, and the template a `1.0` event reports as its `resource`.
const ROUTE_2_0: &str = "GET /items/{id}";
const ROUTE_1_0: &str = "GET /orders/{id}";

/// The handler both apis are integrated with: it reports the members each payload format carries
/// the request's path in, the domain the gateway says the request was made to, and the parameters
/// the matched route captured.
const REPORT: &str = "import json\n\
     def lambda_handler(event, context):\n\
     \x20   context_of = event.get('requestContext') or {}\n\
     \x20   http = context_of.get('http') or {}\n\
     \x20   return {\n\
     \x20       'statusCode': 200,\n\
     \x20       'headers': {'content-type': 'application/json'},\n\
     \x20       'body': json.dumps({\n\
     \x20           'version': event.get('version'),\n\
     \x20           'rawPath': event.get('rawPath'),\n\
     \x20           'httpPath': http.get('path'),\n\
     \x20           'path': event.get('path'),\n\
     \x20           'resource': event.get('resource'),\n\
     \x20           'routeKey': event.get('routeKey'),\n\
     \x20           'domainName': context_of.get('domainName'),\n\
     \x20           'domainPrefix': context_of.get('domainPrefix'),\n\
     \x20           'pathParameters': event.get('pathParameters') or {},\n\
     \x20       }),\n\
     \x20   }\n";

/// What one row must be answered with.
enum Expected {
    /// The mapped stage served it: the payload format of the event, the member that carries the
    /// path THAT format reports, the path it must carry, the member naming the matched route and
    /// its value, and the path parameter the route captured.
    Served {
        version: &'static str,
        path_members: &'static [&'static str],
        path: &'static str,
        route_member: &'static str,
        route: &'static str,
        id: &'static str,
    },
    /// The front door refused it, with this status and this `message`.
    Refused((u16, &'static str)),
}

/// One row: the path a client asks the published address for, and what it must be answered with.
struct Row {
    case: &'static str,
    path: &'static str,
    expected: Expected,
}

/// A served row of the payload-format-`2.0` api, whose event carries the key-stripped path in
/// `rawPath` and `requestContext.http.path`.
const fn served_2_0(path: &'static str, id: &'static str) -> Expected {
    Expected::Served {
        version: "2.0",
        path_members: &["rawPath", "httpPath"],
        path,
        route_member: "routeKey",
        route: ROUTE_2_0,
        id,
    }
}

/// A served row of the payload-format-`1.0` api, whose event keeps the client's own path in
/// `path` and names the matched route as `resource`.
const fn served_1_0(path: &'static str, id: &'static str) -> Expected {
    Expected::Served {
        version: "1.0",
        path_members: &["path"],
        path,
        route_member: "resource",
        route: "/orders/{id}",
        id,
    }
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "a two-segment key, whose text is stripped before the route is resolved",
        path: "/orders/v1/items/7",
        expected: served_2_0("/items/7", "7"),
    },
    Row {
        case: "a one-segment key over the same api",
        path: "/live/items/8",
        expected: served_2_0("/items/8", "8"),
    },
    Row {
        case: "a three-segment key, stripped whole",
        path: "/deep/a/b/items/12",
        expected: served_2_0("/items/12", "12"),
    },
    Row {
        case: "a two-segment key over a payload-1.0 api, whose path keeps the key",
        path: "/v1/shop/orders/9",
        expected: served_1_0("/v1/shop/orders/9", "9"),
    },
    Row {
        case: "a path that begins no key of the record",
        path: "/orders/items/7",
        expected: Expected::Refused(NO_MAPPING),
    },
    Row {
        case: "the first segment of a key alone",
        path: "/orders",
        expected: Expected::Refused(NO_MAPPING),
    },
    Row {
        case: "the domain's own root, which no mapping claims",
        path: "/",
        expected: Expected::Refused(NO_MAPPING),
    },
    Row {
        case: "a path that continues a key's last segment, whose remainder matches no route",
        path: "/orders/v1x/items/7",
        expected: Expected::Refused(NO_ROUTE),
    },
    Row {
        case: "a mapped path whose remainder matches no route",
        path: "/orders/v1/nothing",
        expected: Expected::Refused(NO_ROUTE),
    },
    Row {
        case: "the key itself, which leaves the api's root and matches no route",
        path: "/orders/v1",
        expected: Expected::Refused(NO_ROUTE),
    },
];

/// What the row's answer reports for `member`, as text — the empty string for a member the event
/// carried nothing for.
fn reported(answer: &Value, member: &str) -> String {
    answer
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: the mapping key is stripped from the path the mapped api resolves a route against, each
/// payload format reports the path its own front door is about, the event names the custom domain
/// the client addressed, and the two refusals of that front door are the gateway's own.
#[tokio::test(flavor = "multi_thread")]
async fn an_api_mapping_key_is_stripped_before_the_mapped_stage_resolves_a_route() {
    let case = "two mapped apis on one custom domain name";
    let (emulator, engine) = emulator_with_lambda();
    let function = given_function(&emulator, &engine, case, "mapping-key-report", REPORT).await;
    let (api_2_0, _endpoint) = given_api(
        &emulator,
        case,
        lambda_integration(&function, "2.0"),
        ROUTE_2_0,
        json!({ "stageName": "$default", "autoDeploy": true }),
    )
    .await;
    let (api_1_0, _endpoint) = given_api(
        &emulator,
        case,
        lambda_integration(&function, "1.0"),
        ROUTE_1_0,
        json!({ "stageName": "$default", "autoDeploy": true }),
    )
    .await;

    // The address the record publishes, which is what a client that was handed
    // `apiGatewayDomainName` dials.
    let published = given_domain_name(&emulator, &engine, case, DOMAIN).await;
    for key in ["orders/v1", "live", "deep/a/b"] {
        given_mapping(&emulator, case, DOMAIN, &api_2_0, "$default", Some(key)).await;
    }
    given_mapping(&emulator, case, DOMAIN, &api_1_0, "$default", Some("v1/shop")).await;

    for row in ROWS {
        let case = row.case;
        // The custom domain name travels as the `Host`, which is what a client that resolved the
        // caller's own DNS record sends.
        let answer: Answer = request_as(case, &published, row.path, DOMAIN).await;
        match &row.expected {
            Expected::Served {
                version,
                path_members,
                path,
                route_member,
                route,
                id,
            } => {
                assert_eq!(
                    answer.status, SERVED,
                    "case {case:?}: expected {SERVED} from the mapped stage, got {} {:?}",
                    answer.status, answer.body
                );
                let event = answer.json();
                assert_eq!(
                    reported(&event, "version"),
                    *version,
                    "case {case:?}: expected a {version} event, got {event}"
                );
                for member in *path_members {
                    assert_eq!(
                        reported(&event, member),
                        *path,
                        "case {case:?}: expected the event's {member} to be {path:?}, got {event}"
                    );
                }
                assert_eq!(
                    reported(&event, route_member),
                    *route,
                    "case {case:?}: expected the event's {route_member} to be {route:?}, got \
                     {event}"
                );
                // The domain the gateway says the request was made to is the one the client
                // addressed, never the api's own endpoint.
                assert_eq!(
                    reported(&event, "domainName"),
                    DOMAIN,
                    "case {case:?}: expected the event to report the custom domain name \
                     {DOMAIN:?}, got {event}"
                );
                // And the route's own variable was captured off the key-stripped path.
                assert_eq!(
                    event.pointer("/pathParameters/id").and_then(Value::as_str),
                    Some(*id),
                    "case {case:?}: expected the route to capture id={id:?}, got {event}"
                );
            }
            Expected::Refused((status, message)) => {
                assert_eq!(
                    answer.status, *status,
                    "case {case:?}: expected {status} from the front door, got {} {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.message(),
                    *message,
                    "case {case:?}: expected the body {:?}, got {:?}",
                    json!({ "message": message }).to_string(),
                    answer.body
                );
            }
        }
    }
}

/// One custom domain name the host-identity rows below reach ONE api through: the name the
/// client addresses, its leading DNS label — the `domainPrefix` a request made there owes — the
/// mapping key that name binds the api under, and the id the row asks for under that key.
struct Host {
    case: &'static str,
    domain: &'static str,
    prefix: &'static str,
    key: &'static str,
    id: &'static str,
}

/// The names the rows reach the api through. They differ along what the rule generalises over:
/// the leading label of the name, how many labels it has, and the depth of the key — so a row
/// cannot be answered by a value fitted to one recorded host or one key.
const HOSTS: &[Host] = &[
    Host {
        case: "a three-label name under a one-segment key",
        domain: "tenant-one.mapped.example.com",
        prefix: "tenant-one",
        key: "live",
        id: "3",
    },
    Host {
        case: "a four-label name under a two-segment key",
        domain: "tenant-two.eu.mapped.example.com",
        prefix: "tenant-two",
        key: "orders/v1",
        id: "11",
    },
    Host {
        case: "a two-label name under a three-segment key",
        domain: "edge.example.net",
        prefix: "edge",
        key: "deep/a/b",
        id: "7",
    },
];

/// RULE: the host a `2.0` event reports is the FRONT DOOR the request arrived at — the custom
/// domain name the client addressed for a request made through one, and the api's own endpoint
/// host for a request made there — with `domainPrefix` the first DNS label of whichever it
/// reports, while the path it reports has the whole mapping key of that front door removed.
///
/// One api behind every front door, so what differs between the rows is the ADDRESSING alone: a
/// gateway that reported the api's own endpoint for every request, or echoed one recorded name,
/// answers at most one row.
#[tokio::test(flavor = "multi_thread")]
async fn the_event_reports_the_front_door_the_request_arrived_at() {
    let case = "one api reached through three custom domain names and its own endpoint";
    let (emulator, engine) = emulator_with_lambda();
    let function = given_function(&emulator, &engine, case, "front-door-report", REPORT).await;
    let (api, endpoint) = given_api(
        &emulator,
        case,
        lambda_integration(&function, "2.0"),
        ROUTE_2_0,
        json!({ "stageName": "$default", "autoDeploy": true }),
    )
    .await;

    for host in HOSTS {
        let case = host.case;
        let published = given_domain_name(&emulator, &engine, case, host.domain).await;
        given_mapping(&emulator, case, host.domain, &api, "$default", Some(host.key)).await;

        let asked = format!("/{}/items/{}", host.key, host.id);
        let answer: Answer = request_as(case, &published, &asked, host.domain).await;
        assert_eq!(
            answer.status, SERVED,
            "case {case:?}: expected {SERVED} for {asked:?} through {:?}, got {} {:?}",
            host.domain, answer.status, answer.body
        );
        let event = answer.json();
        // The name the client addressed, and its first label beside it.
        assert_eq!(
            reported(&event, "domainName"),
            host.domain,
            "case {case:?}: expected the event to report the custom domain name {:?}, got \
             {event}",
            host.domain
        );
        assert_eq!(
            reported(&event, "domainPrefix"),
            host.prefix,
            "case {case:?}: expected the first label {:?} as the domainPrefix, got {event}",
            host.prefix
        );
        // And the path the api was given, with the whole key of THIS name taken out of it.
        let within = format!("/items/{}", host.id);
        for member in ["rawPath", "httpPath"] {
            assert_eq!(
                reported(&event, member),
                within,
                "case {case:?}: expected the event's {member} to be {within:?}, got {event}"
            );
        }
        assert_eq!(
            event.pointer("/pathParameters/id").and_then(Value::as_str),
            Some(host.id),
            "case {case:?}: expected the route to capture id={:?}, got {event}",
            host.id
        );
    }

    // The OTHER front door of the same api: its own endpoint, whose request reports that
    // endpoint's host — never a custom domain name of the account — and the path it was
    // addressed at, since no mapping stands in front of it.
    let case = "the api's own endpoint";
    // The HOST of the address the endpoint announces: the port belongs to the transport rather
    // than to the name the request was made to.
    let own_host = endpoint
        .split_once(':')
        .map_or(endpoint.as_str(), |(host, _port)| host);
    let answer =
        crate::websocket_handshake_data_plane::send(&emulator, &endpoint, "GET", "/items/5", &[])
            .await;
    assert_eq!(
        answer.status, SERVED,
        "case {case:?}: expected {SERVED} from the api's own endpoint, got {}",
        answer.summary()
    );
    let event: Value = serde_json::from_str(&answer.text).unwrap_or(Value::Null);
    assert_eq!(
        reported(&event, "domainName"),
        own_host,
        "case {case:?}: expected the api's own endpoint host {own_host:?}, got {event}"
    );
    assert_eq!(
        reported(&event, "domainPrefix"),
        own_host.split('.').next().unwrap_or(own_host),
        "case {case:?}: expected the first label of {own_host:?} as the domainPrefix, got {event}"
    );
    for member in ["rawPath", "httpPath"] {
        assert_eq!(
            reported(&event, member),
            "/items/5",
            "case {case:?}: expected the event's {member} to be the path the endpoint was \
             addressed at, got {event}"
        );
    }
}
