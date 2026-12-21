// SPDX-License-Identifier: CC0-1.0

//! The ingestion endpoint a pipeline PUBLISHES, and the addressings that endpoint is served
//! at.
//!
//! `Pipeline$IngestEndpointUrls` is "The ingestion endpoints for the pipeline, which you can
//! send data to": not a label a caller reads back, but an ingestion endpoint a client then
//! POSTS its records to, with the path its own Data Prepper `http` source declares appended.
//!
//! RULE: an entry is an address a client can OPEN A CONNECTION TO as it stands, carrying the
//! pipeline's own source paths at the root of it — because that is what a client composes its
//! request target from: it appends the source's own path to the entry
//! (`https://<entry>/events`), writes the entry as the `Host` of the request, and dials it.
//!
//! So what a pipeline publishes is the `host:port` of the SOCKET this emulator opened for that
//! pipeline ([`crate::state::ingest_socket`], read through this tree's one reading of such an
//! address — `service_common::data_plane_addressing::published_listener_authority`). ONE socket
//! per pipeline, so the PORT is what says which pipeline a request is for and the whole path
//! stays the client's. The two values a pipeline could otherwise be published at are reachable
//! by nobody:
//!
//! * a NAME of this emulator's own, whether in the zone the real service publishes its
//!   endpoints in — which resolves nowhere near this process or, worse, at genuine AWS
//!   infrastructure — or in the zone a resolver inside this emulator answers with the
//!   interface the core binds ([`ingest_endpoint_host`]): nothing on the machine a client
//!   outside this process runs on resolves either, so a client handed one reaches nothing at
//!   all;
//! * ONE host of this emulator's own with no port of the pipeline's — the address its API is
//!   served at — which would be the published address of EVERY pipeline at once, leaving
//!   nothing in a request addressed there to say which pipeline's source path was asked for.
//!
//! The NAME the real service's own form gives a pipeline is not lost: it is kept beside the
//! address ([`IngestEndpoint::host`], [`ingest_endpoint_host`]) and a request carrying it as its
//! host is answered by that pipeline's plane ([`addresses_endpoint`]), for a client that
//! resolved it here. What it is not is the value a client is handed to DIAL.
//!
//! A pipeline this emulator could open NO socket for has no address of its own to hand out
//! (an engine that vends no listeners, a runtime with no IO, an exhausted port range), and
//! publishes that name instead, on the port this process is served on ([`dialable_endpoint`]):
//! a value of the modelled shape, naming the pipeline and nothing of AWS's own zone, for an
//! emulator that can hand out no dialable address of any kind.
//!
//! The list is resolved ONCE, by the create that mints the pipeline, and stored: the member is
//! an address a client keeps, so every later reporter answers the one address rather than
//! re-deriving a different one per request.
//!
//! Three addressings reach the surface served there ([`crate::service::ingest_plane`]), and all
//! three answer out of the same records:
//!
//! * the SOCKET's own address, which is the one PUBLISHED: the pipeline's source paths at the
//!   root of it, resolved by [`addresses_published_socket`] — the address exactly as it was
//!   published, since it is a socket of this pipeline's own that answers there;
//! * HOST-style: the pipeline-named host above, resolved by [`addresses_endpoint`] whatever
//!   port the request reached this emulator on, since the host is what names the pipeline;
//! * PATH-style, which is served but published in no modelled member: the addressing of this
//!   tree's shared reading (`service_common::data_plane_addressing`, "a client on the machine
//!   this emulator runs on … reaches the emulator's own endpoint and carries in the PATH what
//!   it cannot carry in the host") — `https://<emulator endpoint>/_aws/osis/<pipeline-name>`
//!   ([`published_endpoint`]), resolved by [`addressed_pipeline`]. It is kept for reachability
//!   alone: a client that resolves no name but the endpoint it is already configured with
//!   still reaches the pipeline's sources under it.
//!
//! And the published value is recorded as an address THIS service answers at
//! ([`announced_endpoint`]), so a client INSIDE this emulator that is handed the member
//! resolves it to this service and reaches the pipeline by it — nothing about the host says
//! which service answers for it.

use ::service_common::data_plane_addressing::{
    addressed_port, announced_zone_of_authority, dns_label, first_segment, host_only,
    host_port_authority, reached_emulator_endpoint, served_endpoint_authority,
    EMULATOR_PATH_NAMESPACE, LOOPBACK_ZONE,
};

use super::ARN_SERVICE;

/// The segment that names THIS service's ingest plane behind
/// [`EMULATOR_PATH_NAMESPACE`]: the service's own name, so a path under the reserved
/// namespace that names another plane is that plane's and never this one's.
pub const DATA_PLANE_SEGMENT: &str = ARN_SERVICE;

/// How many labels an ingestion endpoint host carries before its zone:
/// `<pipeline-name>-<id>`, the Region, and this service's own name.
const LABELS_BEFORE_ZONE: usize = 3;

/// The scheme a published ingestion endpoint carries. This emulator serves its whole
/// surface over TLS, and the records a client sends to an ingestion endpoint go over TLS.
const PUBLISHED_SCHEME: &str = "https";

/// One pipeline's ingestion endpoint: the value it PUBLISHES, and the host that value names
/// (see the module docs).
#[derive(Debug, Clone)]
pub struct IngestEndpoint {
    /// `Pipeline$IngestEndpointUrls`: ONE ingestion endpoint a client sends data to, which is
    /// what the real service publishes for a pipeline with a public (non-VPC) source — the
    /// `host:port` of the socket this emulator opened for the pipeline, and the host below on
    /// the port this process is served on where it could open none ([`dialable_endpoint`]).
    pub published: Vec<String>,
    /// The endpoint's own host, as the plane resolves a request addressed to it — the
    /// published value without the port, since the host is what names the pipeline.
    pub host: String,
}

/// The ingestion endpoint of the pipeline a create has just minted: the address it publishes
/// and the host this emulator also answers it at, resolved once and stored.
///
/// `socket` is the `host:port` of the socket opened for this pipeline
/// ([`crate::state::open_ingest_socket`]), which is what it publishes; `None` is an emulator
/// that could open none, which publishes the endpoint host on the port this process is served
/// on (see the module docs).
pub fn ingest_endpoint(
    parts: &::http::request::Parts,
    served_base: &str,
    region: &str,
    pipeline_name: &str,
    pipeline_arn: &str,
    socket: Option<&str>,
) -> IngestEndpoint {
    let authority = emulator_authority(parts, served_base);
    // The zone this emulator may announce a name of its own in, read off the address the
    // request reached it at — never a zone AWS serves.
    let zone = authority
        .as_deref()
        .map_or_else(|| LOOPBACK_ZONE.to_string(), announced_zone_of_authority);
    let host = ingest_endpoint_host(region, pipeline_name, pipeline_arn, &zone);
    // The address a client DIALS: the socket this pipeline's own endpoint is served on, and
    // the endpoint host on the port this process is served on for an emulator that has no
    // socket to name.
    let published = socket.map_or_else(
        || dialable_endpoint(&host, authority.as_deref()),
        ::std::string::ToString::to_string,
    );
    IngestEndpoint {
        published: vec![published],
        host,
    }
}

/// The value `Pipeline$IngestEndpointUrls` carries for an endpoint served at `host` by an
/// emulator the request reached at `authority`: that host, on the port the authority names,
/// and the host alone where it names none (see the module docs).
///
/// The port is read through this tree's one reading of a port in an authority
/// (`service_common::data_plane_addressing::addressed_port`) and written through its one
/// reading of a `host:port` (`host_port_authority`), so an IPv6 zone or a bracketed literal
/// is not re-parsed here.
#[must_use]
pub fn dialable_endpoint(host: &str, authority: Option<&str>) -> String {
    match addressed_port(authority).and_then(|port| u16::try_from(port).ok()) {
        Some(port) => host_port_authority(host, port),
        None => host.to_string(),
    }
}

/// `https://<authority>/_aws/osis/<pipeline name>` — one pipeline's ingest base on an
/// address this emulator answers on, in the path-style addressing [`addressed_pipeline`]
/// resolves, so appending the source path the pipeline's configuration declares addresses
/// that source.
///
/// It is SERVED and published in no modelled member (see the module docs): it is a URL and
/// not a host, so it is no ingestion endpoint of this service's shape, and it stands for the
/// reachability of a client that resolves no name but the endpoint it is configured with.
///
/// The pipeline's own NAME is the segment, so the plane resolves the very pipeline whose
/// record published the value: `PipelineName` is `^[a-z][a-z0-9\-]+$` (smithy_query: shape
/// PipelineName), which carries no authority or path delimiter, so a name cannot make the
/// published address name an authority or a path the caller chose.
pub fn published_endpoint(authority: &str, pipeline_name: &str) -> String {
    format!(
        "{PUBLISHED_SCHEME}://{authority}/{EMULATOR_PATH_NAMESPACE}/{DATA_PLANE_SEGMENT}/\
         {pipeline_name}"
    )
}

/// The address this emulator answers on for the client that made this request: the
/// emulator's own endpoint the request reached, else the port this process is served on, and
/// `None` for a request that addressed one of AWS's own hosts on an emulator served on no
/// port at all — which has no own address to publish.
pub fn emulator_authority(parts: &::http::request::Parts, served_base: &str) -> Option<String> {
    reached_emulator_endpoint(
        &parts.uri.to_string(),
        parts
            .headers
            .get(::http::header::HOST)
            .and_then(|value| value.to_str().ok()),
    )
    .or_else(|| served_endpoint_authority(served_base))
}

/// The ingestion endpoint HOST a pipeline PUBLISHES and this emulator answers it at, shaped
/// `<pipeline-name>-<id>.<region>.osis.<zone>` — the form the real service publishes an
/// ingestion endpoint at, with the zone AWS serves its own endpoints in replaced by `zone`,
/// the zone this emulator may announce a name of its own in.
///
/// It is what `IngestEndpointUrls` carries, on the port this emulator answers it on
/// ([`dialable_endpoint`]), and what the plane resolves a request addressed to it by
/// ([`addresses_endpoint`]) — so the value a client is handed, the `Host` it then writes and
/// the record that answers it are one host.
///
/// The fixed text is this service's own name and the separating dots; the variable parts are
/// the pipeline's name, the id minted for it, the Region the pipeline lives in and that zone.
///
/// The pipeline's name is written as ONE DNS label
/// (`service_common::data_plane_addressing::dns_label`), so a name carrying a host or path
/// delimiter cannot make the published value name an authority the caller chose. The id
/// segment is content-derived (a digest of the pipeline's own ARN, so it is stable across
/// reads, differs between two pipelines, and never leaks a clock or a request id) and uses
/// the same alphabet AWS's does.
pub fn ingest_endpoint_host(
    region: &str,
    pipeline_name: &str,
    pipeline_arn: &str,
    zone: &str,
) -> String {
    format!(
        "{}-{}.{region}.{ARN_SERVICE}.{zone}",
        dns_label(pipeline_name),
        endpoint_id(pipeline_arn)
    )
}

/// The generated id label of a pipeline's ingestion endpoint host: a digest of the
/// pipeline's own ARN, in the alphabet AWS's own id is written in.
fn endpoint_id(pipeline_arn: &str) -> String {
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(pipeline_arn.as_bytes());
    ::hex::encode(&digest[..5])
}

/// Record the endpoint a pipeline PUBLISHED as one THIS service answers at, for a client
/// INSIDE this emulator that is handed that value and sends its records there
/// (`service_common::published_data_planes`).
///
/// Nothing about the published host says which service answers for it — its first label is the
/// pipeline's name, not a service's — so the service that published it is the one that records
/// it, exactly as every other emulated service records an address it announced.
///
/// The record is HELD: dropping it withdraws the address, so a pipeline that has been deleted
/// leaves no address recorded as answering. `None` on an engine that vends no register, where
/// the published endpoint is answered at the front door alone
/// ([`crate::service::ingest_plane`]).
pub fn announced_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    published: &str,
) -> Option<::service_common::published_data_planes::AnnouncedPlane> {
    let planes = ::service_common::published_data_planes::PublishedPlanes::of(engine)?;
    Some(planes.announcing(published, ARN_SERVICE))
}

/// Whether `authority` addresses the socket a pipeline PUBLISHED its ingestion endpoint on:
/// that address exactly as it was published, host for host and port for port.
///
/// A published socket address is dialled AS GIVEN — a client takes the entry, appends its
/// source's path and opens a connection — and it is the PORT that says which pipeline answers
/// there, since this emulator opens one socket per pipeline on one interface. So the port is
/// part of the question here, which is what tells two pipelines' published addresses apart;
/// the host is compared the way every host is ([`addresses_endpoint`]), ignoring case and a
/// written root dot.
#[must_use]
pub fn addresses_published_socket(published: &str, authority: &str) -> bool {
    let published = published.trim_end_matches('.');
    let addressed = authority.trim_end_matches('.');
    !published.is_empty()
        && host_only(published).eq_ignore_ascii_case(host_only(addressed))
        && addressed_port(Some(published)) == addressed_port(Some(addressed))
}

/// Whether `authority` addresses the endpoint host `served`: the same host, whatever port
/// either names.
///
/// The HOST is what identifies the pipeline — it is the pipeline's own name that is in it —
/// and the port is only where this emulator is reached, which a front end re-addressing the
/// request may have changed. So a client that dials the host as the pipeline's record holds
/// it, and one that reaches this emulator's endpoint on another of its ports carrying that
/// host, both reach the pipeline it belongs to.
#[must_use]
pub fn addresses_endpoint(served: &str, authority: &str) -> bool {
    let published = host_only(served).trim_end_matches('.');
    let addressed = host_only(authority).trim_end_matches('.');
    !published.is_empty() && published.eq_ignore_ascii_case(addressed)
}

/// Whether `authority` is SHAPED like an ingestion endpoint of this service: a host whose
/// third label is this service's own name, followed by a zone — the shape
/// [`ingest_endpoint_host`] mints.
///
/// The reading for an address that names NO pipeline this service holds: a request to such a
/// host reached an ingestion endpoint of this service's, and the honest answer is that
/// nothing is served at that one ([`crate::service::ingest_plane::serve_unclaimed`]), rather
/// than that the path named an operation this service does not implement.
#[must_use]
pub fn ingest_address_shaped(authority: &str) -> bool {
    let host = host_only(authority).trim_end_matches('.');
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() > LABELS_BEFORE_ZONE
        && labels
            .get(LABELS_BEFORE_ZONE - 1)
            .is_some_and(|label| label.eq_ignore_ascii_case(ARN_SERVICE))
}

/// The pipeline a PATH-style ingest address NAMES and the path WITHIN that pipeline's
/// endpoint — the path the pipeline's own Data Prepper source is read against — or `None`
/// when the path does not address this plane at all.
///
/// The addressing is the published one the module docs describe: `/_aws/osis/<pipeline-name>`
/// and then the source's own path, so `/_aws/osis/my-pipeline/ingest` addresses `/ingest` of
/// `my-pipeline`.
pub fn addressed_pipeline(path: &str) -> Option<(&str, &str)> {
    let (namespace, rest) = first_segment(path)?;
    if namespace != EMULATOR_PATH_NAMESPACE {
        return None;
    }
    let (plane, rest) = first_segment(rest)?;
    if plane != DATA_PLANE_SEGMENT {
        return None;
    }
    let (pipeline_name, source_path) = first_segment(rest)?;
    (!pipeline_name.is_empty()).then_some((pipeline_name, source_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request parts of a call that addressed `host`.
    fn addressed(host: &str) -> ::http::request::Parts {
        ::http::Request::builder()
            .uri("/2022-01-01/osis/createPipeline")
            .header(::http::header::HOST, host)
            .body(())
            .expect("a well-formed request")
            .into_parts()
            .0
    }

    /// RULE: a pipeline publishes ONE ingestion endpoint, and where this emulator opened a
    /// socket for that pipeline it is that socket's `host:port`, dialled exactly as it stands —
    /// carrying no URI scheme and no path, naming no zone AWS serves, and addressing the one
    /// pipeline it was opened for.
    #[test]
    fn a_pipeline_publishes_the_address_of_its_own_ingest_socket() {
        // The rows span what the rule generalises over: the form of the socket's address (an
        // IPv4 literal, a bracketed IPv6 one, a loopback name an operator bound) and the port
        // the core assigned it, over callers that reached this emulator at different addresses.
        let name = "orders-pipeline";
        let region = "us-west-2";
        let arn = super::super::pipeline_arn(region, name);
        let served = "https://127.0.0.1:39355";
        // (case, the host the create addressed, where this emulator is served, the socket's
        // address, the zone the endpoint host beside it sits in)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "a socket on the loopback interface",
                "127.0.0.1:9297",
                served,
                "127.0.0.1:41657",
                LOOPBACK_ZONE,
            ),
            (
                "a socket on the IPv6 loopback interface",
                "[::1]:9297",
                served,
                "[::1]:52811",
                LOOPBACK_ZONE,
            ),
            (
                "a caller that resolves AWS's own hosts",
                "osis.us-west-2.amazonaws.com",
                served,
                "127.0.0.1:38001",
                LOOPBACK_ZONE,
            ),
            (
                "this emulator served under a name of an operator's own",
                "emulator.internal:8443",
                "https://emulator.internal:8443",
                "10.0.0.7:44403",
                "emulator.internal",
            ),
        ];
        for (case, host, served_base, socket, zone) in rows {
            let endpoint =
                ingest_endpoint(&addressed(host), served_base, region, name, &arn, Some(socket));
            assert_eq!(
                endpoint.published,
                vec![(*socket).to_string()],
                "case {case:?}: expected the socket's own address {socket:?}, got {:?}",
                endpoint.published
            );
            let only = &endpoint.published[0];
            // An ADDRESS and nothing else: a client appends the path its own source declares to
            // the entry and dials it, so a scheme or a path in it composes no address at all.
            assert!(
                !only.contains("://") && !only.contains('/'),
                "case {case:?}: the published endpoint is an address, not a URL, got {only:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(host_only(
                    only
                )),
                "case {case:?}: a zone AWS serves is never published, got {only:?}"
            );
            // The plane reads a request addressed at the published value as this pipeline's,
            // and one addressed at another port as another pipeline's.
            assert!(
                addresses_published_socket(only, only),
                "case {case:?}: the published value addresses the socket it names, got {only:?}"
            );
            // The name the service's own form gives the pipeline is kept beside the address,
            // over the zone this emulator may announce a name of its own in, and the plane
            // answers a request carrying it too.
            let endpoint_host = ingest_endpoint_host(region, name, &arn, zone);
            assert_eq!(
                endpoint.host, endpoint_host,
                "case {case:?}: expected the endpoint host {endpoint_host:?} beside the \
                 address, got {:?}",
                endpoint.host
            );
            assert!(
                ingest_address_shaped(&endpoint.host)
                    && addresses_endpoint(&endpoint.host, &endpoint_host),
                "case {case:?}: the endpoint host beside the address is addressed as this \
                 pipeline's, got {:?}",
                endpoint.host
            );
        }
    }

    /// RULE: a pipeline this emulator could open no socket for has no address of its own to
    /// hand out, and publishes the ingestion-endpoint HOST this service's form gives it —
    /// `<pipeline-name>-<id>.<region>.osis.<zone>` over the zone this emulator may announce a
    /// name of its own in — on the port this process is served on where it is served on one.
    #[test]
    fn a_pipeline_with_no_socket_publishes_the_host_of_its_ingestion_endpoint() {
        /// One case: who called, where this emulator is served, the zone the published host
        /// sits in and the port it carries.
        struct Row {
            case: &'static str,
            host: &'static str,
            served_base: &'static str,
            zone: &'static str,
            port: Option<u16>,
        }
        let name = "orders-pipeline";
        let region = "us-west-2";
        let arn = super::super::pipeline_arn(region, name);
        let served = "https://127.0.0.1:39355";
        // The rows span what the rule generalises over: the form of the address this emulator
        // was reached at (an IPv4 literal with a port and without one, a loopback name, a name
        // an operator serves it under, a host of AWS's own), the zone that address puts the
        // published host in, and whether there is a port of this process to publish at all.
        let rows: &[Row] = &[
            Row {
                case: "a client on the emulator's own loopback endpoint",
                host: "127.0.0.1:9297",
                served_base: served,
                zone: LOOPBACK_ZONE,
                port: Some(9297),
            },
            Row {
                case: "a client on a loopback name, this emulator served on no port",
                host: "localhost:41657",
                served_base: ::smithy_server_runtime::UNSERVED_URL_BASE,
                zone: LOOPBACK_ZONE,
                port: Some(41657),
            },
            Row {
                case: "this emulator served under a name of an operator's own",
                host: "osis.us-west-2.amazonaws.com",
                served_base: "https://emulator.internal:8443",
                zone: "emulator.internal",
                port: Some(8443),
            },
            Row {
                case: "a client on an endpoint naming no port",
                host: "127.0.0.1",
                served_base: ::smithy_server_runtime::UNSERVED_URL_BASE,
                zone: LOOPBACK_ZONE,
                port: None,
            },
            Row {
                case: "a client that resolves AWS's own hosts, this emulator served",
                host: "osis.us-west-2.amazonaws.com",
                served_base: served,
                zone: LOOPBACK_ZONE,
                port: Some(39355),
            },
            Row {
                case: "a client that resolves AWS's own hosts, served on no port at all",
                host: "osis.us-west-2.amazonaws.com",
                served_base: ::smithy_server_runtime::UNSERVED_URL_BASE,
                zone: LOOPBACK_ZONE,
                port: None,
            },
        ];
        for Row {
            case,
            host,
            served_base,
            zone,
            port,
        } in rows
        {
            let endpoint =
                ingest_endpoint(&addressed(host), served_base, region, name, &arn, None);
            let endpoint_host = ingest_endpoint_host(region, name, &arn, zone);
            let expected = match port {
                Some(port) => format!("{endpoint_host}:{port}"),
                None => endpoint_host.clone(),
            };
            assert_eq!(
                endpoint.published,
                vec![expected.clone()],
                "case {case:?}: expected the one published endpoint {expected:?}, got {:?}",
                endpoint.published
            );
            let only = &endpoint.published[0];
            // A HOST and nothing else: a client appends the path its own source declares to
            // the entry, so a scheme or a path in it makes no address at all.
            assert!(
                !only.contains("://") && !only.contains('/'),
                "case {case:?}: the published endpoint is a host, not a URL, got {only:?}"
            );
            // The published value names the pipeline in its first label, so a client that
            // reads it back addresses this pipeline and no other.
            assert!(
                only.starts_with(&format!("{name}-")),
                "case {case:?}: the published endpoint names the pipeline, got {only:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(host_only(
                    only
                )),
                "case {case:?}: a zone AWS serves is never published, got {only:?}"
            );
            // The plane reads a request addressed at the published value as this pipeline's:
            // the value is shaped like an ingestion endpoint of this service, and its host is
            // the one the record holds whatever port it carries.
            assert!(
                ingest_address_shaped(only),
                "case {case:?}: the published value is shaped like an ingestion endpoint, got \
                 {only:?}"
            );
            assert_eq!(
                endpoint.host, endpoint_host,
                "case {case:?}: expected the endpoint host {endpoint_host:?}, got {:?}",
                endpoint.host
            );
            assert!(
                addresses_endpoint(&endpoint.host, only),
                "case {case:?}: the published value addresses the endpoint the record holds, \
                 got {only:?} against {:?}",
                endpoint.host
            );
        }
    }

    /// RULE: the host a published endpoint names identifies the pipeline whatever port either
    /// side names, and a host that is not that one addresses it not at all.
    #[test]
    fn a_published_host_is_addressed_whatever_port_it_carries() {
        let region = "eu-west-2";
        let arn = super::super::pipeline_arn(region, "orders");
        let published = format!(
            "{}:9297",
            ingest_endpoint_host(region, "orders", &arn, LOOPBACK_ZONE)
        );
        let other = ingest_endpoint_host(region, "payments", &arn, LOOPBACK_ZONE);
        let rows: Vec<(&str, String, bool)> = vec![
            ("the published value itself", published.clone(), true),
            (
                "the same host on another port",
                format!("{}:41657", host_only(&published)),
                true,
            ),
            ("the same host with no port", host_only(&published).to_string(), true),
            (
                "the same host in another case",
                host_only(&published).to_ascii_uppercase(),
                true,
            ),
            (
                "the same host with the root dot written",
                format!("{}.:9297", host_only(&published)),
                true,
            ),
            ("another pipeline's host", other, false),
            ("the emulator's own endpoint", "127.0.0.1:9297".to_string(), false),
            ("no host at all", String::new(), false),
        ];
        for (case, authority, expected) in &rows {
            let addresses = addresses_endpoint(&published, authority);
            assert_eq!(
                addresses, *expected,
                "case {case:?}: expected {expected:?} for {authority:?}, got {addresses:?}"
            );
        }
    }

    /// RULE: a published SOCKET address is addressed by that address alone — the port is part
    /// of it, because the port is what says which pipeline answers there.
    #[test]
    fn a_published_socket_is_addressed_by_its_own_port() {
        let published = "127.0.0.1:41657";
        // (case, the authority a request carried, whether it addresses the published socket)
        let rows: &[(&str, &str, bool)] = &[
            ("the published value itself", "127.0.0.1:41657", true),
            ("another pipeline's socket on the same interface", "127.0.0.1:44403", false),
            ("the emulator's own front door", "127.0.0.1:9297", false),
            ("the same port on another interface", "10.0.0.7:41657", false),
            ("the address with no port at all", "127.0.0.1", false),
            ("a pipeline-named host", "orders-1a2b3c4d5e.us-west-2.osis.localhost:41657", false),
            ("no host at all", "", false),
        ];
        for (case, authority, expected) in rows {
            let addresses = addresses_published_socket(published, authority);
            assert_eq!(
                addresses, *expected,
                "case {case:?}: expected {expected:?} for {authority:?}, got {addresses:?}"
            );
        }
        // A bracketed IPv6 socket keeps its own colons out of the port, so it is addressed by
        // the address it published and by no other port on the same interface.
        assert!(
            addresses_published_socket("[::1]:52811", "[::1]:52811"),
            "case \"an IPv6 socket\": expected its own address to address it"
        );
        assert!(
            !addresses_published_socket("[::1]:52811", "[::1]:9297"),
            "case \"an IPv6 socket on another port\": expected no match"
        );
        // A socket an operator bound under a NAME is addressed however a client spells its
        // case, which is the one reading every host of this module is compared by.
        assert!(
            addresses_published_socket("localhost:41657", "LOCALHOST:41657"),
            "case \"a named bind in another case\": expected its own address to address it"
        );
    }

    /// RULE: a host is shaped like an ingestion endpoint of this service when its third label
    /// is this service's name and a zone follows it.
    #[test]
    fn an_ingestion_endpoint_shape_is_read_off_the_host() {
        let rows: &[(&str, &str, bool)] = &[
            (
                "a pipeline's published host",
                "orders-1a2b3c4d5e.us-west-2.osis.localhost:9297",
                true,
            ),
            (
                "the host AWS publishes",
                "orders-1a2b3c4d5e.us-west-2.osis.amazonaws.com",
                true,
            ),
            (
                "a multi-label zone of this emulator's own",
                "orders-1a2b3c4d5e.us-west-2.osis.emulator.internal",
                true,
            ),
            ("the service's own endpoint host", "osis.us-west-2.amazonaws.com", false),
            ("the emulator's own address", "127.0.0.1:9297", false),
            ("another service's resource host", "orders-1a2b.us-west-2.es.localhost", false),
            ("a host with no zone after the service label", "orders-1a2b.us-west-2.osis", false),
            ("no host at all", "", false),
        ];
        for (case, authority, expected) in rows {
            let shaped = ingest_address_shaped(authority);
            assert_eq!(
                shaped, *expected,
                "case {case:?}: expected {expected:?} for {authority:?}, got {shaped:?}"
            );
        }
    }

    /// RULE: a path-style ingest address resolves to the pipeline it names and the source
    /// path within its endpoint; anything else addresses this plane not at all.
    #[test]
    fn a_path_style_address_resolves_the_pipeline_and_the_source_path() {
        /// One case: the path addressed, and the pipeline and source path it resolves to.
        struct Row {
            case: &'static str,
            path: &'static str,
            resolved: Option<(&'static str, &'static str)>,
        }
        let rows: &[Row] = &[
            Row {
                case: "the published base itself",
                path: "/_aws/osis/orders",
                resolved: Some(("orders", "/")),
            },
            Row {
                case: "the configured source path below it",
                path: "/_aws/osis/orders/ingest",
                resolved: Some(("orders", "/ingest")),
            },
            Row {
                case: "a deeper source path",
                path: "/_aws/osis/orders/log/ingest",
                resolved: Some(("orders", "/log/ingest")),
            },
            Row {
                case: "another plane under the same namespace",
                path: "/_aws/aoss/orders/ingest",
                resolved: None,
            },
            Row {
                case: "a control-plane path",
                path: "/2022-01-01/osis/getPipeline/orders",
                resolved: None,
            },
            Row {
                case: "the namespace with no pipeline named",
                path: "/_aws/osis",
                resolved: None,
            },
            Row {
                case: "a path that is not absolute",
                path: "orders/ingest",
                resolved: None,
            },
        ];
        for Row {
            case,
            path,
            resolved: expected,
        } in rows
        {
            let resolved = addressed_pipeline(path);
            assert_eq!(
                resolved, *expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }
}
