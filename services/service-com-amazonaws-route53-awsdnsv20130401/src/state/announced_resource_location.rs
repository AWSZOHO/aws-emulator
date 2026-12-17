// SPDX-License-Identifier: CC0-1.0

//! The absolute URL a create answers with in its `Location` header.
//!
//! # The rule this module implements
//!
//! Every resource-creating operation of this API carries a required `Location` -> `ResourceURI`
//! bound with `@httpHeader("Location")` ("The unique URL representing the new hosted zone",
//! `smithy_query(query="operation",operation="CreateHostedZone")`), and a client FOLLOWS it:
//! it is the address the thing just created is read back and managed at. So the URL is rooted
//! at the endpoint the request was ADDRESSED to, the address the client is already talking to,
//! and its path is the created resource's own path, the one the operation that reads it back is
//! bound to.
//!
//! Which address that is, is read in this order:
//!
//! 1. the address a forwarding FRONT END states the client dialled IT at
//!    ([`addressing::forwarded_emulator_endpoint`]): a hop that re-addresses a request to this
//!    process replaces the endpoint the client stated with its own upstream, so that statement
//!    is the only surviving account of where the client is talking;
//! 2. else the endpoint the REQUEST itself stated, when it names something of this process
//!    ([`answers_on`]) — this service's own endpoint host, or an address of the interface this
//!    process's listeners are bound on, the port it names included — so a client configured
//!    with one endpoint is handed back the very address it is already talking to. That port is
//!    the CLIENT's own account of where it dialled: this process cannot read the socket a
//!    request arrived on, and the account of the one party that can is better evidence than a
//!    base naming only the data port, because a process answers on every socket it has opened
//!    and a hop that moves the bytes of a TLS connection cannot rewrite it;
//! 3. else the address this process is SERVED at
//!    ([`::smithy_server_runtime::OperationContext::endpoint`], the data port's own published
//!    base): the one address a client of this machine can reach it at, which is the answer for
//!    a caller whose stated endpoint names nothing of this process (another service's
//!    endpoint, or a hostname of some other server) and for an in-process call that dialled
//!    nothing at all.
//!
//! An endpoint naming ANOTHER service, or naming no address of this process at all, is never
//! announced: such a host is somebody else's, and a client that followed a URL rooted at it
//! would reach the wrong server — or nothing — even though the create succeeded.
//!
//! One module for every create of this service, so no two of them can word the URL of the
//! resource they minted differently.

use ::service_common::data_plane_addressing as addressing;

/// The API version every path of this service's REST surface begins with: `CreateHostedZone`
/// is bound to `POST /2013-04-01/hostedzone` and `GetHostedZone` to
/// `GET /2013-04-01/hostedzone/{Id}`
/// (`smithy_query(query="operation",operation="CreateHostedZone,GetHostedZone")`), so the URL
/// a create announces carries it too.
const API_VERSION: &str = "2013-04-01";

/// This service's own name in an endpoint host: its `endpointPrefix`, which is also its
/// `sigv4Name` (`smithy_query(query="service_info")`), and so the label the front door
/// resolves this service from when a request addresses it by endpoint host.
const ENDPOINT_PREFIX: &str = "route53";

/// The absolute URL of a resource a create answers with, as its `Location` carries it.
///
/// `path` is the resource's path BELOW the API version prefix (`hostedzone/<id>`,
/// `keysigningkey/<zone id>/<name>`) — the same path the operation that reads the resource
/// back is bound to.
#[must_use]
pub fn resource_location(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    path: &str,
) -> String {
    let served = ctx.endpoint();
    format!(
        "{}/{API_VERSION}/{path}",
        announced_base(ctx.parts(), served.as_str())
    )
}

/// The base URL — `scheme://host[:port]`, no path — the announced URL names, for the request
/// `parts` on a process served at `served_base`: the module's own rule, over the readings it
/// composes.
fn announced_base(parts: &::http::request::Parts, served_base: &str) -> String {
    if let Some(forwarded) = addressing::forwarded_emulator_endpoint(&parts.headers) {
        // The client dialled the front end, so the scheme that front end presents is the one
        // the announced address is dialled over; a front end that states none leaves this
        // process's own scheme standing.
        let scheme =
            addressing::forwarded_scheme(&parts.headers).unwrap_or(addressing::ANNOUNCED_SCHEME);
        return format!("{scheme}://{forwarded}");
    }
    let served = addressing::served_endpoint_authority(served_base);
    let stated = stated_endpoint(parts).filter(|stated| answers_on(stated, served.as_deref()));
    if let Some(stated) = stated {
        return format!("{}://{stated}", addressing::ANNOUNCED_SCHEME);
    }
    match served {
        Some(served) => format!("{}://{served}", addressing::ANNOUNCED_SCHEME),
        // An emulator served on no port at all reports the base it has
        // ([`::smithy_server_runtime::UNSERVED_URL_BASE`]), a host nothing resolves — the
        // truth about such a deployment, rather than a name of AWS's own that would send a
        // client to the real service.
        None => served_base.trim_end_matches('/').to_string(),
    }
}

/// The endpoint the request STATED: its `Host` field, else the authority of an absolute-form
/// request target ([`addressing::addressed_host`], the tree's one reading of the host a client
/// stated), and `None` for a request stating none or stating a value that is not shaped like a
/// host at all.
fn stated_endpoint(parts: &::http::request::Parts) -> Option<String> {
    let host_header = parts
        .headers
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok());
    addressing::addressed_host(&parts.uri.to_string(), host_header)
        .filter(|stated| addressing::is_host_shaped(stated))
}

/// Whether the endpoint `stated` names something of THIS PROCESS, for a process served at
/// `served`.
///
/// Two endpoints of this emulator are reached by a client that states them:
///
/// * a host naming THIS service ([`addressing::service_named_by_host`], the front door's own
///   reading of which service a host resolves to) — the request stating it was answered at it,
///   so the next request to the same host is answered the same way. A host naming ANOTHER
///   service is a host this service does not answer on, and so is a hostname that names no
///   service and no address of this process either;
/// * an address of this process's own listening interface: a host naming the interface its
///   listeners are bound on ([`addressing::host_names_the_bound_interface`]), whatever PORT it
///   names. The HOST is what this process can judge; the port is the client's own account of
///   where it dialled, and it is taken as stated — this process cannot read the socket a
///   request arrived on, a process answers on every socket it has opened rather than only on
///   the one base it publishes for itself, and a hop that moves the bytes of a TLS connection
///   cannot rewrite the account the client wrote. So a client is handed back the address it
///   says it is talking to, which is the address the next request of its own goes to.
///
/// A process served nowhere has opened no listener, so no address of its interface is an
/// address of it at all.
fn answers_on(stated: &str, served: Option<&str>) -> bool {
    if addressing::service_named_by_host(stated).as_deref() == Some(ENDPOINT_PREFIX) {
        return true;
    }
    served.is_some() && addressing::host_names_the_bound_interface(stated)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The base an emulator served on no port reports for itself.
    const UNSERVED: &str = ::smithy_server_runtime::UNSERVED_URL_BASE;

    /// A served base naming a loopback address and a port, as the core publishes one for its
    /// data port.
    const SERVED: &str = "https://127.0.0.1:37443";

    /// The request `parts` of a `CreateHostedZone` call carrying `headers`.
    fn parts(headers: &[(&str, &str)]) -> ::http::request::Parts {
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri("/2013-04-01/hostedzone");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request
            .body(())
            .expect("the request must build")
            .into_parts()
            .0
    }

    /// One row: the endpoint the request states, the base the process reports for itself, and
    /// the base the announced URL has to be rooted at.
    struct Row {
        case: &'static str,
        headers: &'static [(&'static str, &'static str)],
        served_base: &'static str,
        expected: &'static str,
    }

    /// RULE: the announced base is the endpoint the request was ADDRESSED to where that names
    /// something of this process — the one a front end states the client dialled, else the one
    /// the request stated, else the address this process is served at.
    #[test]
    fn the_announced_base_is_an_endpoint_this_process_answers_on() {
        // The rows span what the rule generalises over: which of the three legs answers, the
        // form of the stated endpoint (a service host, a loopback address on the served port,
        // the same interface on another port, a host this process does not answer on, an
        // absolute-form target, no statement at all), the scheme and port a front end states,
        // and whether this process is served at all.
        let rows: &[Row] = &[
            Row {
                case: "a request stating this process's own served address",
                headers: &[("host", "127.0.0.1:37443")],
                served_base: SERVED,
                expected: "https://127.0.0.1:37443",
            },
            Row {
                case: "a request stating the served interface on another port",
                headers: &[("host", "127.0.0.1:37417")],
                served_base: SERVED,
                expected: "https://127.0.0.1:37417",
            },
            Row {
                case: "a request stating the loopback interface by name and another port",
                headers: &[("host", "localhost:42387")],
                served_base: SERVED,
                expected: "https://localhost:42387",
            },
            Row {
                case: "a request stating the loopback interface with no port",
                headers: &[("host", "127.0.0.1")],
                served_base: SERVED,
                expected: "https://127.0.0.1",
            },
            Row {
                case: "a request stating a host this process does not answer on",
                headers: &[("host", "zone-reader.example.com:8443")],
                served_base: SERVED,
                expected: "https://127.0.0.1:37443",
            },
            Row {
                case: "a request stating this service's own endpoint",
                headers: &[("host", "route53.amazonaws.com")],
                served_base: SERVED,
                expected: "https://route53.amazonaws.com",
            },
            Row {
                case: "a request stating another service's endpoint",
                headers: &[("host", "kms.us-east-1.amazonaws.com")],
                served_base: SERVED,
                expected: "https://127.0.0.1:37443",
            },
            Row {
                case: "a request stating no endpoint at all",
                headers: &[],
                served_base: SERVED,
                expected: "https://127.0.0.1:37443",
            },
            Row {
                case: "a front end stating where the client dialled it",
                headers: &[
                    ("host", "127.0.0.1:37443"),
                    ("x-forwarded-host", "127.0.0.1"),
                    ("x-forwarded-port", "8443"),
                ],
                served_base: SERVED,
                expected: "https://127.0.0.1:8443",
            },
            Row {
                case: "a front end stating a plaintext hop",
                headers: &[
                    ("host", "127.0.0.1:37443"),
                    ("x-forwarded-host", "localhost:8080"),
                    ("x-forwarded-proto", "http"),
                ],
                served_base: SERVED,
                expected: "http://localhost:8080",
            },
            Row {
                case: "a chain of front ends, the client's own hop at its head",
                headers: &[("x-forwarded-host", "localhost:9443, 10.0.0.5")],
                served_base: SERVED,
                expected: "https://localhost:9443",
            },
            Row {
                case: "an emulator served on no port, reached in process",
                headers: &[],
                served_base: UNSERVED,
                expected: UNSERVED,
            },
            Row {
                case: "an emulator served on no port, with an endpoint stated",
                headers: &[("host", "127.0.0.1:37417")],
                served_base: UNSERVED,
                expected: UNSERVED,
            },
        ];
        for row in rows {
            let announced = announced_base(&parts(row.headers), row.served_base);
            assert_eq!(
                announced, row.expected,
                "case {:?}: expected the base {:?}, got {announced:?}",
                row.case, row.expected
            );
        }
    }

    /// RULE: the endpoint a request STATED is the `Host` field the client wrote — the client's
    /// own account of where it is talking, which is what a URL announced to it has to lead
    /// back to ([`addressing::addressed_host`]) — and the authority of an absolute-form request
    /// target is that statement for a request carrying no `Host` field at all.
    #[test]
    fn the_stated_endpoint_is_the_address_the_client_wrote() {
        // Both forms at once, each naming a different authority: a request another service
        // RELAYED addresses the next hop in its target and passes the client's own `Host`
        // along, and the announced URL is dialled by that client.
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri("https://127.0.0.1:37443/2013-04-01/hostedzone")
            .header("host", "127.0.0.1:37417")
            .body(())
            .expect("the request must build")
            .into_parts()
            .0;
        let announced = announced_base(&request, SERVED);
        assert_eq!(
            announced, "https://127.0.0.1:37417",
            "the client's own `Host` is the endpoint it stated, got {announced:?}"
        );
        // With no `Host` field, the target's own authority is the only statement there is.
        request.headers.remove(::http::header::HOST);
        let announced = announced_base(&request, SERVED);
        assert_eq!(
            announced, "https://127.0.0.1:37443",
            "an absolute-form target states the endpoint it names, got {announced:?}"
        );
    }

    /// RULE: the port a request was ADDRESSED at is the port announced, whatever port the base
    /// this process publishes for itself names — a process answers on every socket it opened
    /// rather than only on the one base it publishes, and the port is the client's own account
    /// of where it dialled.
    #[test]
    fn the_port_the_request_was_addressed_at_outranks_the_published_one() {
        // Each row states a port of the loopback interface other than the published base's,
        // spanning the ends of the port range and the ephemeral ports a data port bound at
        // zero lands on.
        for stated in [
            "127.0.0.1:1",
            "127.0.0.1:8443",
            "127.0.0.1:42387",
            "127.0.0.1:65535",
            "[::1]:42387",
            "localhost:42387",
        ] {
            let announced = announced_base(&parts(&[("host", stated)]), SERVED);
            let expected = format!("https://{stated}");
            assert_eq!(
                announced, expected,
                "case {stated:?}: expected the base {expected:?}, got {announced:?}"
            );
        }
    }
}
