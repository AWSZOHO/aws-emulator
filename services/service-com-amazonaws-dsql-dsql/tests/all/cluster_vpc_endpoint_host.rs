// SPDX-License-Identifier: CC0-1.0

//! The `clusterVpcEndpoint` of `GetVpcEndpointServiceName`, end to end over the wire.
//!
//! The RULE under test: the VPC connection endpoint a read reports is a host THIS emulator
//! answers on — the host of the one endpoint it is served at, which is the very address the
//! cluster's own data-plane `endpoint` carries — and nothing prepended to it. The member is
//! an address a client resolves and then DIALS, and nothing in this process answers for a
//! sub-name of the host it is reached at: a resolver answers the single name RFC 6761 reserves
//! for the loopback interface and not labels prepended to it, and a zone an operator serves
//! this emulator under answers for that host and not for sub-names of it. WHICH cluster a
//! reply is about travels in the request's own `identifier` and in the endpoint service named
//! beside this member.
//!
//! The sibling suite `tests/all/vpc_endpoint_service_name.rs` asserts the operation's whole
//! contract at the one base the harness serves by default. What these cases add is twofold:
//! the reported host is the address this emulator answers at, at every base it can be served
//! at, and a client takes the reported host, dials it and runs SQL on the cluster it asked
//! about — the end-to-end proof that the announced address leads to the plane this emulator
//! serves that cluster at. The crate's own unit table in `src/state/cluster_addressing.rs`
//! asserts the reading directly; what these rows add is the same reading driven THROUGH the
//! operation — route, label binding, handler and serializer.
//!
//! `ClusterVpcEndpoint` admits a HOSTNAME and nothing else (`^[a-zA-Z0-9.-]+$`), so the
//! member carries no port: the cases below take the cluster's port from the store, which is
//! the only place this emulator can report the port the core assigned, exactly as
//! `cluster_data_plane_session` does.
//!
//! Every control-plane call goes the whole way round — `MultiServiceRouter::dispatch` with a
//! signed-looking restJson1 request — through the `Dsql` harness in `tests/all/harness.rs`,
//! so the route, the `@httpLabel` binding, the boundary constraint check and the handler all
//! run the way a client runs them.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;
use service_common::data_plane_addressing::{
    names_the_loopback_interface, AWS_ENDPOINT_DNS_SUFFIXES, LOOPBACK_ZONE,
};

use crate::cluster_data_plane_session::{
    auth_token, login, login_at, Cluster, Transport, ADMIN_USER, CLUSTER_DATABASE, POLL_INTERVAL,
    SETTLE_DEADLINE,
};
use crate::harness::{is_cluster_id, is_cluster_vpc_endpoint, Answer, Dsql};

/// The bases this emulator can be served at and the host it announces a cluster's connection
/// endpoints at when it is served there ([`crate::harness::Dsql::served_at`]). Hand-written
/// from `service_common::data_plane_addressing::announced_dns_host`'s published rule: the host
/// of the served authority without its port, and the zone RFC 6761 reserves for the loopback
/// interface (`service_common::data_plane_addressing::LOOPBACK_ZONE`) wherever that authority
/// names no host a client can dial a name at — a bracketed IPv6 literal, a wildcard bind, a
/// host Amazon Web Services publishes its own endpoints at, or no endpoint at all.
///
/// The rows span the forms that base takes: a loopback literal with a port (the form a bind
/// address is written in), the loopback NAME with another port, a dotted name with a port, a
/// single-label name with no port, a routable address, a bracketed IPv6 literal, the base of
/// an emulator served on no port at all, and a base in a zone Amazon Web Services serves.
const SERVED_BASES: &[(&str, &str, &str)] = &[
    ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
    ("the loopback name", "https://localhost:39355", "localhost"),
    ("a dotted name", "https://emulator.test:39355", "emulator.test"),
    ("a single-label name", "https://emulator-host", "emulator-host"),
    (
        "a routable address",
        "https://198.51.100.7:8443",
        "198.51.100.7",
    ),
    ("a bracketed IPv6 literal", "https://[::1]:8443", LOOPBACK_ZONE),
    (
        "an emulator served on no port",
        ::smithy_server_runtime::UNSERVED_URL_BASE,
        LOOPBACK_ZONE,
    ),
    (
        "a base in a zone Amazon Web Services serves",
        "https://dsql.us-west-2.on.aws",
        LOOPBACK_ZONE,
    ),
];

/// The Regions the rule is exercised in: the ids differ in length, in their number of
/// hyphens and in their prefix, so no case depends on one Region.
const REGIONS: &[&str] = &["us-east-1", "eu-west-1", "ap-southeast-2", "us-gov-west-1"];

/// How long an auth token a case mints is signed for: long enough that no case depends on
/// how fast the host runs.
const TOKEN_LIFETIME: Duration = Duration::from_secs(900);

/// Where the core bound the cluster `identifier`'s own PostgreSQL listener, read out of the
/// store the control plane holds the plane on — the only place this emulator can be asked
/// where it is ACTUALLY answering a cluster.
fn listener_address(engine: &Arc<engine::InMemoryEngine>, identifier: &str) -> (String, u16) {
    let state = service_com_amazonaws_dsql_dsql::state::service_state(&**engine)
        .expect("the shared engine vends this service's store");
    let held = state.lock();
    let plane = held
        .cluster_planes
        .get(identifier)
        .unwrap_or_else(|| panic!("the cluster {identifier:?} must have an open data plane"));
    let served = plane.served_endpoint();
    (
        served.address.clone(),
        u16::try_from(served.port).expect("a listener port fits"),
    )
}

/// `GET /clusters/{identifier}/vpc-endpoint-service-name` for `identifier`, answered whole so
/// a case can read the two members of ONE reply against each other.
async fn vpc_endpoint_reply(dsql: &Dsql, case: &str, identifier: &str) -> Answer {
    let answered = dsql
        .call(
            "GET",
            &format!("/clusters/{identifier}/vpc-endpoint-service-name"),
            None,
        )
        .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: GetVpcEndpointServiceName must answer 200, got {} {:?}",
        answered.status, answered.body
    );
    answered
}

/// The `clusterVpcEndpoint` of that reply.
async fn reported_vpc_endpoint(dsql: &Dsql, case: &str, identifier: &str) -> String {
    vpc_endpoint_reply(dsql, case, identifier)
        .await
        .str("clusterVpcEndpoint")
}

/// RULE: the reported VPC connection endpoint is the host this emulator is served at — the
/// same address the cluster's own `endpoint` carries — whatever base it is served at, with no
/// label of a cluster's own in front of it, so a client that resolves the value reaches this
/// process.
#[tokio::test]
async fn the_vpc_endpoint_is_a_host_this_emulator_answers_on() {
    for &(base_case, base, announced) in SERVED_BASES {
        // Two Regions per base: where this process answers is a property of the PROCESS, so
        // the announced host follows the base and not the Region a request is signed for.
        for region in ["us-east-1", "eu-west-1"] {
            let case = format!("{base_case} ({base}) in {region}");
            let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
            let dsql = Dsql::sharing_at(&engine, region, base);

            // Two clusters per case: this process has ONE address, so both are reported at it.
            let mut announced_hosts: Vec<(String, String)> = Vec::new();
            for which in ["the first cluster", "the second cluster"] {
                let case = format!("{case} / {which}");
                let created = dsql.create(json!({"deletionProtectionEnabled": false})).await;
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: CreateCluster must answer 200, got {} {:?}",
                    created.status, created.body
                );
                let identifier = created.str("identifier");
                assert!(
                    is_cluster_id(&identifier),
                    "case {case:?}: CreateCluster must mint a ClusterId, got {identifier:?}"
                );

                let answered = vpc_endpoint_reply(&dsql, &case, &identifier).await;
                let reported = answered.str("clusterVpcEndpoint");
                assert_eq!(
                    reported, announced,
                    "case {case:?}: clusterVpcEndpoint must be the host this emulator answers \
                     on ({announced:?}), got {reported:?}"
                );
                assert!(
                    is_cluster_vpc_endpoint(&reported),
                    "case {case:?}: clusterVpcEndpoint must satisfy ^[a-zA-Z0-9.-]+$, got \
                     {reported:?}"
                );
                // No label of the cluster's own in front of the host: nothing in this process
                // answers for a sub-name of the address it is reached at.
                assert!(
                    !reported.contains(&identifier),
                    "case {case:?}: clusterVpcEndpoint must carry no cluster label \
                     ({identifier:?}), got {reported:?}"
                );
                for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
                    assert!(
                        !reported.ends_with(suffix),
                        "case {case:?}: clusterVpcEndpoint must name no endpoint of Amazon \
                         Web Services' own ({suffix}), got {reported:?}"
                    );
                }
                let (bound_host, _) = listener_address(&engine, &identifier);
                if announced == LOOPBACK_ZONE {
                    assert!(
                        names_the_loopback_interface(&reported)
                            && names_the_loopback_interface(&bound_host),
                        "case {case:?}: the announced host {reported:?} must resolve to the \
                         interface the core bound this cluster's listener on ({bound_host:?})"
                    );
                }

                // The round trip: the cluster the reply is about is the one the control
                // plane holds, and the VPC connection endpoint is the very address that
                // cluster's own data-plane endpoint is published at.
                let read_back = dsql.get(&identifier).await;
                assert_eq!(
                    read_back.str("identifier"),
                    identifier,
                    "case {case:?}: GetCluster must report the cluster the reply is about, \
                     got {:?}",
                    read_back.str("identifier")
                );
                assert_eq!(
                    read_back.str("endpoint"),
                    reported,
                    "case {case:?}: the cluster's data-plane endpoint and its VPC connection \
                     endpoint must be one address, got {:?} and {reported:?}",
                    read_back.str("endpoint")
                );
                announced_hosts.push((identifier, reported));
            }

            for (index, (identifier, host)) in announced_hosts.iter().enumerate() {
                for (other_identifier, other_host) in announced_hosts.iter().skip(index + 1) {
                    assert_eq!(
                        host, other_host,
                        "case {case:?}: the clusters {identifier:?} and {other_identifier:?} \
                         are served by one process, so both must be announced at its one \
                         address, got {host:?} and {other_host:?}"
                    );
                }
            }
        }
    }
}

/// RULE (invariant): the announced host is where this PROCESS answers, so it does not move
/// with the call — two reads of one cluster report one host, and a read signed for another
/// Region reports the same one.
#[tokio::test]
async fn two_reads_of_one_cluster_report_one_vpc_endpoint() {
    for region in REGIONS {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let at_home = Dsql::sharing(&engine, region);
        let elsewhere = Dsql::sharing(&engine, "us-west-2");
        for which in ["the first cluster", "the second cluster"] {
            let case = format!("{which} in {region}");
            let identifier = at_home.create_settled().await;
            // The harness serves this emulator on no endpoint of its own, so the host it
            // announces is the zone the loopback interface its listeners are bound on owns.
            let expected = LOOPBACK_ZONE.to_string();
            let first = reported_vpc_endpoint(&at_home, &case, &identifier).await;
            let second = reported_vpc_endpoint(&at_home, &case, &identifier).await;
            let read_elsewhere = reported_vpc_endpoint(&elsewhere, &case, &identifier).await;
            for (reading, reported) in [
                ("the first read", &first),
                ("the second read", &second),
                ("a read signed for another Region", &read_elsewhere),
            ] {
                assert_eq!(
                    reported, &expected,
                    "case {case:?}: {reading} must report the host this emulator answers on \
                     ({expected:?}), got {reported:?}"
                );
            }
        }
    }
}

/// RULE: the announced host leads to the plane this emulator serves that cluster at — a
/// client that takes `clusterVpcEndpoint`, resolves it and connects opens a PostgreSQL
/// session on that cluster and runs statements against that cluster's own storage.
///
/// The rows span how such a client opens the connection: in the clear, and with the wire's
/// own in-band TLS upgrade on the same port — the two a stock libpq client uses.
#[tokio::test]
async fn a_client_dialling_the_published_vpc_endpoint_reaches_the_cluster() {
    let cluster = Cluster::created().await;
    let endpoint = cluster.waited_for("ACTIVE").await;
    let port = cluster.served_port();
    let published = reported_vpc_endpoint(
        &cluster.dsql,
        "the published VPC endpoint",
        &cluster.identifier,
    )
    .await;
    assert!(
        is_cluster_vpc_endpoint(&published),
        "clusterVpcEndpoint must satisfy ^[a-zA-Z0-9.-]+$, got {published:?}"
    );
    assert_eq!(
        published, endpoint,
        "clusterVpcEndpoint must be the address the cluster's own endpoint names \
         ({endpoint:?}), got {published:?}"
    );

    for (case, transport) in [
        ("a session in the clear", Transport::Plaintext),
        ("TLS negotiated in band", Transport::Tls),
    ] {
        // The credential is the one a client presigns for the cluster's own announced
        // endpoint, which is what the token names.
        let token = auth_token(
            "DbConnectAdmin",
            &endpoint,
            SystemTime::now(),
            TOKEN_LIFETIME,
        );
        let mut session = login_at(
            case,
            &published,
            port,
            transport,
            ADMIN_USER,
            &token,
            Some(CLUSTER_DATABASE),
        )
        .await
        .unwrap_or_else(|refusal| {
            panic!(
                "case {case}: the published endpoint {published} must open a session, got \
                 {refusal:?}"
            )
        });

        for (statement, expected) in [
            ("SELECT current_user", ADMIN_USER),
            ("SELECT current_database()", CLUSTER_DATABASE),
            ("SELECT 1", "1"),
        ] {
            let answered = session.query(statement).await.unwrap_or_else(|refusal| {
                panic!("case {case}: {statement} must run, got {refusal:?}")
            });
            assert_eq!(
                answered.only(),
                Some(expected),
                "case {case}: {statement} must answer {expected:?}, got {:?}",
                answered.only()
            );
        }
    }
}

/// RULE: the published VPC connection endpoint and the cluster's own data-plane endpoint are
/// two readings of ONE address, so a row written over a session opened on the published VPC
/// endpoint is read back by a session opened on the cluster's own endpoint.
#[tokio::test]
async fn the_published_vpc_endpoint_and_the_clusters_endpoint_reach_one_cluster() {
    let cluster = Cluster::created().await;
    let endpoint = cluster.waited_for("ACTIVE").await;
    let port = cluster.served_port();
    let published = reported_vpc_endpoint(
        &cluster.dsql,
        "one cluster at two addresses",
        &cluster.identifier,
    )
    .await;

    let token = auth_token(
        "DbConnectAdmin",
        &endpoint,
        SystemTime::now(),
        TOKEN_LIFETIME,
    );
    let mut over_vpc = login_at(
        "the published VPC endpoint",
        &published,
        port,
        Transport::Tls,
        ADMIN_USER,
        &token,
        Some(CLUSTER_DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("the published endpoint {published} must open a session, got {refusal:?}")
    });
    for statement in [
        "CREATE TABLE vpc_arrivals (id INTEGER PRIMARY KEY, note TEXT)",
        "INSERT INTO vpc_arrivals (id, note) VALUES (1, 'over the vpc endpoint')",
    ] {
        over_vpc
            .query(statement)
            .await
            .unwrap_or_else(|refusal| panic!("{statement} must run, got {refusal:?}"));
    }

    let mut over_endpoint = login(
        "the cluster's own endpoint",
        port,
        Transport::Plaintext,
        ADMIN_USER,
        &token,
        Some(CLUSTER_DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("the cluster's own endpoint must open a session, got {refusal:?}")
    });
    let read_back = over_endpoint
        .query("SELECT note FROM vpc_arrivals WHERE id = 1")
        .await
        .unwrap_or_else(|refusal| panic!("the row must read back, got {refusal:?}"));
    assert_eq!(
        read_back.only(),
        Some("over the vpc endpoint"),
        "a row written over the published VPC endpoint must be the same cluster's row, got \
         {:?}",
        read_back.only()
    );
    over_endpoint
        .query("DROP TABLE vpc_arrivals")
        .await
        .unwrap_or_else(|refusal| panic!("DROP TABLE must run, got {refusal:?}"));
}

/// RULE: the announced host is where this process answers, so it does not depend on the status
/// the clock has the cluster in — a caller that reads it while the cluster is still coming up
/// is handed the host it is handed once the cluster is up.
#[tokio::test]
async fn the_endpoint_is_the_same_host_while_the_cluster_comes_up() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let dsql = Dsql::sharing(&engine, "us-east-1");
    let created = dsql.create(json!({"deletionProtectionEnabled": false})).await;
    assert_eq!(
        created.status, 200,
        "CreateCluster must answer 200, got {} {:?}",
        created.status, created.body
    );
    let identifier = created.str("identifier");
    let while_creating = reported_vpc_endpoint(&dsql, "CREATING", &identifier).await;

    // Wait for the CONDITION — the status the clock owes — rather than for a clock, on the
    // deadline and interval `cluster_data_plane_session` waits for a cluster's status on.
    let deadline = SystemTime::now() + SETTLE_DEADLINE;
    loop {
        let read = dsql.get(&identifier).await;
        if read.status == 200 && read.str("status") == "ACTIVE" {
            break;
        }
        assert!(
            SystemTime::now() < deadline,
            "the cluster {identifier:?} must reach ACTIVE, last read {} {:?}",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let when_active = reported_vpc_endpoint(&dsql, "ACTIVE", &identifier).await;
    let expected = LOOPBACK_ZONE;
    for (case, reported) in [("CREATING", &while_creating), ("ACTIVE", &when_active)] {
        assert_eq!(
            reported, &expected,
            "case {case:?}: clusterVpcEndpoint must be the host this emulator answers on \
             ({expected:?}), got {reported:?}"
        );
    }
}
