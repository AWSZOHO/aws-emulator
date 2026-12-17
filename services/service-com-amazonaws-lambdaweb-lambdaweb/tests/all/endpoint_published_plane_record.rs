// SPDX-License-Identifier: CC0-1.0

//! WHAT answers at the address an endpoint publishes, as the emulator-wide register of
//! published data planes reports it.
//!
//! RULE: an endpoint's `domainName` is "the domain name assigned to the endpoint" and this
//! emulator publishes it as a `host:port` of one of its own listeners — an address nothing can
//! read a service, let alone WHICH of that service's kinds of plane, off of. So the service that
//! opened the listener records both beside it, for as long as the port is open: this service's
//! signing name, and the plane KIND that separates a web function endpoint from the other
//! `lambda` plane a client may be handed, a function URL. A reader that has only an address —
//! CloudFront, whose origin access controls admit one signing behaviour on a web function origin
//! and another on a function URL — resolves the kind of origin through that record and through
//! nothing else.
//!
//! The rows differ along what the rule generalises over: the endpoint type and the auth type an
//! endpoint carries, the call that creates it (`CreateWebFunction`'s initial endpoint and
//! `CreateWebFunctionEndpoint`), several addresses alive at once, and both sides of the lifetime
//! — recorded while the port is open, withdrawn when the endpoint is deleted, with every other
//! endpoint's address untouched.
//!
//! The harness is [`crate::web_function_lifecycle`]'s, reused rather than copied; the register is
//! read off the SAME engine the service's own records live on, which is why the emulator's
//! engine handle is used here.

use serde_json::{json, Value};

use service_common::published_data_planes::{PublishedPlanes, LAMBDA_WEB_ENDPOINT_PLANE};

use super::web_function_lifecycle::{build_config, percent_encoded, role_arn, Emulator, Reply};

/// The Region every call here signs with: the function's home Region.
const REGION: &str = "us-east-1";

/// The signing name a credential presented to this service names (`sigv4Name` of `LambdaWeb`),
/// and so the name every address of this service is recorded under.
const SIGNING_NAME: &str = "lambda";

/// One endpoint under test: how it is created and what it carries.
struct EndpointCase {
    case: &'static str,
    function: &'static str,
    endpoint: &'static str,
    endpoint_type: &'static str,
    auth_type: &'static str,
    /// The `regions` the configuration names, required of an endpoint type that is not the
    /// home-Region one, and `None` where the type names its Region by itself.
    regions: Option<&'static [&'static str]>,
    /// Whether the endpoint is the one `CreateWebFunction` creates from its `endpointConfig`,
    /// rather than one `CreateWebFunctionEndpoint` adds to a stored function.
    initial: bool,
}

/// The table: both creates that open an endpoint's listener, over the endpoint and auth types.
const ENDPOINTS: [EndpointCase; 4] = [
    EndpointCase {
        case: "the initial endpoint of a function",
        function: "register-first",
        endpoint: "prod",
        endpoint_type: "HomeRegion",
        auth_type: "IamAuth",
        regions: None,
        initial: true,
    },
    EndpointCase {
        case: "an endpoint added to a stored function",
        function: "register-first",
        endpoint: "edge",
        endpoint_type: "MultiRegion",
        auth_type: "ApplicationManaged",
        regions: Some(&["eu-west-1"]),
        initial: false,
    },
    EndpointCase {
        case: "the initial endpoint of another function",
        function: "register-second",
        endpoint: "prod",
        endpoint_type: "HomeRegion",
        auth_type: "ApplicationManaged",
        regions: None,
        initial: true,
    },
    EndpointCase {
        case: "a per-Region endpoint added to a stored function",
        function: "register-second",
        endpoint: "regional",
        endpoint_type: "PerRegion",
        auth_type: "IamAuth",
        regions: Some(&["us-west-2", REGION]),
        initial: false,
    },
];

/// The `endpointConfig` body one row sends, which is also the body
/// `CreateWebFunctionEndpoint` takes.
fn endpoint_config(row: &EndpointCase) -> Value {
    let mut config = json!({
        "endpointName": row.endpoint,
        "endpointType": row.endpoint_type,
        "authType": row.auth_type,
    });
    if let Some(regions) = row.regions {
        config["regions"] = json!(regions);
    }
    config
}

/// `PUT /web-functions`, with the function's initial revision and its initial endpoint.
async fn create_function(emulator: &Emulator, row: &EndpointCase) -> Reply {
    emulator
        .send(
            "PUT",
            "/web-functions",
            REGION,
            Some(json!({
                "functionName": row.function,
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                    "serviceConfig": { "executionRoleArn": role_arn(row.function) },
                },
                "endpointConfig": endpoint_config(row),
            })),
        )
        .await
}

/// `PUT /web-functions/{functionName}/endpoints`.
async fn create_endpoint(emulator: &Emulator, row: &EndpointCase) -> Reply {
    emulator
        .send(
            "PUT",
            &format!("/web-functions/{}/endpoints", percent_encoded(row.function)),
            REGION,
            Some(endpoint_config(row)),
        )
        .await
}

/// `DELETE /web-functions/{functionName}/endpoints/{endpointName}`.
async fn delete_endpoint(emulator: &Emulator, function: &str, endpoint: &str) -> Reply {
    emulator
        .send(
            "DELETE",
            &format!(
                "/web-functions/{}/endpoints/{}",
                percent_encoded(function),
                percent_encoded(endpoint)
            ),
            REGION,
            None,
        )
        .await
}

/// The `domainName` one create published, read off the wire — from the `endpoint` member
/// `CreateWebFunction` reports its initial endpoint in, or from the answer itself, which is
/// where `CreateWebFunctionEndpoint` reports the endpoint it added.
fn published_domain_name(reply: &Reply, case: &str) -> String {
    reply
        .field("endpoint")
        .and_then(|endpoint| endpoint.get("domainName"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| reply.string("domainName"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the create reports no domainName: {:?}", reply.body)
        })
}

/// RULE: every address a web function endpoint is published at resolves, in the engine-wide
/// register, to this service AND to the web-function-endpoint kind of its planes — and only
/// while the endpoint behind it exists.
#[tokio::test]
async fn a_published_endpoint_address_resolves_to_this_services_web_endpoint_plane() {
    let emulator = Emulator::new();
    let register = PublishedPlanes::of(&**emulator.engine()).expect("the engine vends the register");

    let mut published: Vec<(&str, String)> = Vec::new();
    for row in &ENDPOINTS {
        let created = if row.initial {
            create_function(&emulator, row).await
        } else {
            create_endpoint(&emulator, row).await
        };
        assert_eq!(
            created.status, 202,
            "case {:?}: expected HTTP 202 from the create, got {} with {:?}",
            row.case, created.status, created.body
        );
        published.push((row.case, published_domain_name(&created, row.case)));
    }

    for (case, domain_name) in &published {
        let answering = register.answering_service(domain_name);
        assert_eq!(
            answering.as_deref(),
            Some(SIGNING_NAME),
            "case {case:?}: expected {domain_name:?} to resolve to {SIGNING_NAME:?}, got \
             {answering:?}"
        );
        let kind = register.answering_plane_kind(domain_name);
        assert_eq!(
            kind.as_deref(),
            Some(LAMBDA_WEB_ENDPOINT_PLANE),
            "case {case:?}: expected {domain_name:?} to resolve to the web function endpoint \
             plane, got {kind:?}"
        );
    }

    // One address per endpoint, which is what makes the ADDRESS identify the endpoint: no two
    // of the published addresses are the same.
    for (index, (case, domain_name)) in published.iter().enumerate() {
        let same = published
            .iter()
            .enumerate()
            .filter(|(other, (_case, address))| {
                *other != index && address.eq_ignore_ascii_case(domain_name)
            })
            .count();
        assert_eq!(
            same, 0,
            "case {case:?}: expected {domain_name:?} to be published for one endpoint alone, \
             got {same} others at it"
        );
    }

    // The delete closes the port, so the record goes with it — while every other endpoint's
    // address keeps resolving.
    let removed = delete_endpoint(&emulator, ENDPOINTS[1].function, ENDPOINTS[1].endpoint).await;
    assert_eq!(
        removed.status, 204,
        "case {:?}: expected HTTP 204 from DeleteWebFunctionEndpoint, got {} with {:?}",
        ENDPOINTS[1].case, removed.status, removed.body
    );
    let (gone_case, gone) = &published[1];
    let answering = register.answering_service(gone);
    assert_eq!(
        answering, None,
        "case {gone_case:?}: expected {gone:?} to resolve to nothing once its endpoint is \
         deleted, got {answering:?}"
    );
    let kind = register.answering_plane_kind(gone);
    assert_eq!(
        kind, None,
        "case {gone_case:?}: expected no plane kind for a deleted endpoint's address, got {kind:?}"
    );
    for (case, domain_name) in published.iter().enumerate().filter_map(|(index, row)| {
        (index != 1).then_some(row)
    }) {
        let answering = register.answering_service(domain_name);
        assert_eq!(
            answering.as_deref(),
            Some(SIGNING_NAME),
            "case {case:?}: expected the surviving address {domain_name:?} to still resolve to \
             {SIGNING_NAME:?}, got {answering:?}"
        );
    }

    // An address nothing published resolves to nothing at all, so the records above are the
    // addresses this service opened rather than an answer the register gives anybody.
    let answering = register.answering_service("10.255.255.1:443");
    assert_eq!(
        answering, None,
        "case \"a host nothing was published at\": expected nothing, got {answering:?}"
    );
}
