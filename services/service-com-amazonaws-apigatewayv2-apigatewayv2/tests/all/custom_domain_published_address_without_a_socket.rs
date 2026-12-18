// SPDX-License-Identifier: CC0-1.0

//! The address a custom domain name publishes when this emulator can open it NO SOCKET of its own.
//!
//! The rule these cases assert, one level above the recorded case (one record whose published
//! value a client was handed and could not resolve):
//!
//! > `DomainNameConfiguration$ApiGatewayDomainName` is the endpoint a caller points its own DNS
//! > record at and then DIALS, so EVERY value of it this emulator publishes is an address the
//! > client handed it can reach — with no exception for a record that has no socket of its own.
//! > Such a record is still answered at this emulator's own front door, for a client that states
//! > the record's name as the `Host` of a request made there, so what it publishes is that door's
//! > own address: the address the creating request reached this emulator at where this process
//! > answers there, and the address it is served at otherwise. A NAME this emulator minted in a
//! > zone of its own is no value of the member, because nothing on the machine a client runs on
//! > resolves one.
//!
//! The rows span what the reading generalises over: the address the creating request stated it
//! reached this emulator at (a loopback address, the loopback name, a bracketed IPv6 literal, a
//! host of AWS's own, a host of the CALLER's own choosing, and no address at all), whether that
//! address carried a port, and the address this process is served at (one of its own, and none).
//!
//! The SERVED path — a record this emulator opened a socket for, which is every record of an
//! assembled emulator — is pinned by `custom_domain_published_host_is_served.rs` beside this file;
//! what this suite holds is that the OTHER branch of the same rule publishes an address too.

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::api_gateway_domain_address;

/// The zone RFC 6761 reserves for the loopback interface. A NAME under it is what no record may
/// publish: a client that resolves it reaches nothing, which is the whole defect this rule is
/// about.
const RESERVED_ZONE_SUFFIX: &str = ".localhost";

/// One row: the address the creating request stated, the base this process reports for itself, and
/// the address the record then publishes.
struct Row {
    case: &'static str,
    /// The `Host` the creating request carried, or `None` for a request that stated none — an
    /// in-process call of another service, the position the CloudFormation provisioner is in.
    reached: Option<&'static str>,
    /// The base this process reports for itself, as `OperationContext::endpoint` gives it.
    served_base: &'static str,
    published: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a request that reached this emulator at a loopback address",
        reached: Some("127.0.0.1:9297"),
        served_base: "https://127.0.0.1:9297",
        published: "127.0.0.1:9297",
    },
    Row {
        case: "a request that reached it at the loopback name itself",
        reached: Some("localhost:9297"),
        served_base: "https://127.0.0.1:9297",
        published: "localhost:9297",
    },
    Row {
        case: "a request that reached it at a bracketed IPv6 loopback literal",
        reached: Some("[::1]:9297"),
        served_base: "https://127.0.0.1:9297",
        published: "[::1]:9297",
    },
    Row {
        case: "a request addressed to a host of AWS's own, which this process does not answer on",
        reached: Some("apigateway.us-west-2.amazonaws.com"),
        served_base: "https://127.0.0.1:9297",
        published: "127.0.0.1:9297",
    },
    Row {
        case: "a request stating a host of the caller's own choosing",
        reached: Some("chosen-by-the-caller.example.com"),
        served_base: "https://127.0.0.1:9297",
        published: "127.0.0.1:9297",
    },
    Row {
        case: "an in-process call that stated no address of its own",
        reached: None,
        served_base: "https://127.0.0.1:9297",
        published: "127.0.0.1:9297",
    },
    Row {
        case: "a request that stated no port, to a process served on the implicit https port",
        reached: Some("127.0.0.1"),
        served_base: "https://127.0.0.1",
        published: "127.0.0.1",
    },
];

/// The creating request's own parts, carrying `reached` as its `Host`.
fn parts(reached: Option<&str>) -> ::http::request::Parts {
    let mut request = ::http::Request::builder().method("POST").uri("/v2/domainnames");
    if let Some(host) = reached {
        request = request.header("host", host);
    }
    request
        .body(())
        .expect("a well-formed request")
        .into_parts()
        .0
}

/// RULE: a record this emulator could open no socket for publishes the address of this emulator's
/// own front door — an address a client that was handed it can dial — and never a name this
/// emulator minted in a zone of its own.
#[test]
fn a_record_with_no_socket_publishes_the_address_of_this_emulators_front_door() {
    for row in ROWS {
        let case = row.case;
        let published = api_gateway_domain_address(&parts(row.reached), row.served_base);
        assert_eq!(
            published, row.published,
            "case {case:?}: expected {:?}, got {published:?}",
            row.published
        );
        // The three properties the value has to hold whatever it was derived from: it is an
        // address of this process rather than a name this emulator minted, and the host of it is
        // one this emulator really answers on — the loopback interface, or the very address it is
        // served at.
        assert!(
            !published.to_ascii_lowercase().ends_with(RESERVED_ZONE_SUFFIX),
            "case {case:?}: a published endpoint is never a name under the zone reserved for the \
             loopback interface, which nothing on a client's machine resolves, got {published:?}"
        );
        let host = ::service_common::data_plane_addressing::host_only(&published);
        assert!(
            !host.is_empty(),
            "case {case:?}: a published endpoint names a host, got {published:?}"
        );
        let served_host = ::service_common::data_plane_addressing::host_only(
            row.served_base.trim_start_matches("https://"),
        );
        assert!(
            ::service_common::data_plane_addressing::names_the_loopback_interface(host)
                || host.eq_ignore_ascii_case(served_host),
            "case {case:?}: a published endpoint is a host this emulator answers on — the loopback \
             interface or the address it is served at ({served_host:?}) — got {published:?}"
        );
        assert!(
            !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&published),
            "case {case:?}: a published endpoint is never a host AWS publishes its own endpoints \
             at, got {published:?}"
        );
    }
}
