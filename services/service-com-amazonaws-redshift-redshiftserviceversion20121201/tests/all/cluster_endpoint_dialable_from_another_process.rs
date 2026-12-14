// SPDX-License-Identifier: CC0-1.0

//! A cluster's database dialled the way a client in ANOTHER PROCESS dials it: a
//! plain TCP connection to the socket this emulator serves that cluster on, with
//! nothing but the protocol's own bytes over it.
//!
//! The rule under test: **a serving cluster's database answers a PostgreSQL
//! session over a real socket this emulator serves that cluster's data plane on —
//! with the cluster's admin credential and with a `GetClusterCredentials` mint —
//! while the endpoint it publishes names the host of that socket and the port the
//! cluster is CONFIGURED on, an address that answers for a client of this
//! emulator; a cluster that is not serving publishes no endpoint at all, and the
//! socket of a deleted cluster stops answering.** `Endpoint$Address` is "The DNS
//! address of the Cluster" and `Endpoint$Port` "The port that the database
//! engine is listening on" (`smithy_query(query="shape", shape="Endpoint")`) —
//! the pair a client DIALS — and the core owns the interface and the port range
//! the listeners it binds live in, so the published HOST is the listener's own.
//! The port the cluster is CONFIGURED on (`CreateCluster$Port`, "Default: 5439")
//! is a property of its configuration, whose whole rule
//! [`crate::cluster_configured_port`] owns.
//!
//! Where the sibling suite [`crate::cluster_engine_endpoint`] is about WHAT the
//! session answers, this one is about the engine being reachable over a socket
//! at all — which is what every driver (psql, libpq, psycopg, JDBC) opens.
//!
//! The rows differ along what the rule generalises over: the cluster's shape
//! (single-node and multi-node), the port its configuration names (none, each
//! published band), the database it was created with, and whether the session is
//! opened in the clear or negotiates TLS in band on the same socket.

use std::time::{Duration, Instant};

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;
use tokio::net::TcpStream;

use crate::cluster_engine_endpoint::{
    available_cluster, endpoint_of, postgres_login_over_socket, served_endpoint, Transport,
    MASTER_PASSWORD, MASTER_USER,
};
use crate::cluster_lifecycle::{Emulator, POLL_INTERVAL};

/// How long a case waits for a condition it cannot make happen itself — a closed
/// port refusing a connection. Generous next to the spans this service owes, so
/// a loaded runner cannot fail a case, and the wait is on the CONDITION rather
/// than on a clock.
const WAIT_DEADLINE: Duration = Duration::from_secs(120);

/// One row: the cluster the case creates, how its session is opened, the
/// database that session asks for, and the port the cluster is configured on.
struct Row {
    case: &'static str,
    identifier: &'static str,
    /// The create members beyond the four the harness always sends.
    params: Vec<(&'static str, &'static str)>,
    transport: Transport,
    database: &'static str,
    /// The port the row's create configures, which the cluster keeps as its own
    /// configuration while it publishes the socket it is served on.
    port: u16,
}

/// The rows: a cluster on the documented default port and one on each published
/// band, single-node and multi-node, on the default database and on one the
/// create named, dialled in the clear and with the in-band TLS upgrade.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a single-node cluster on the documented default port, dialled in the clear",
            identifier: "dialable-default",
            params: vec![("ClusterType", "single-node")],
            transport: Transport::Plaintext,
            database: state::DEFAULT_DB_NAME,
            port: u16::try_from(state::DEFAULT_PORT).expect("the documented default fits"),
        },
        Row {
            case: "a single-node cluster on the first published band, TLS negotiated in band",
            identifier: "dialable-band-one",
            params: vec![("ClusterType", "single-node"), ("Port", "5431")],
            transport: Transport::Tls,
            database: state::DEFAULT_DB_NAME,
            port: 5431,
        },
        Row {
            case: "a multi-node cluster on the second published band, dialled in the clear",
            identifier: "dialable-band-two",
            params: vec![
                ("ClusterType", "multi-node"),
                ("NumberOfNodes", "2"),
                ("Port", "8215"),
            ],
            transport: Transport::Plaintext,
            database: state::DEFAULT_DB_NAME,
            port: 8215,
        },
        Row {
            case: "a cluster created with a database of its own, TLS negotiated in band",
            identifier: "dialable-named-db",
            params: vec![("ClusterType", "single-node"), ("DBName", "warehouse")],
            transport: Transport::Tls,
            database: "warehouse",
            port: u16::try_from(state::DEFAULT_PORT).expect("the documented default fits"),
        },
    ]
}

/// RULE: a serving cluster publishes the socket this emulator serves it at, and
/// its database answers a plain TCP session on exactly that pair —
/// round-tripping SQL under the cluster's admin credential.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_cluster_database_accepts_a_tcp_session_on_the_host_the_control_plane_published() {
    let emulator = Emulator::new();
    for row in rows() {
        let case = row.case;
        let described = available_cluster(&emulator, row.identifier, &row.params).await;
        // What the control plane answered with: the pair a client dials.
        let (address, port) = endpoint_of(case, &described);

        // Where the core bound this cluster's listener: the socket a client
        // outside this process opens, whose HOST the control plane published.
        let (served_address, served_port) = served_endpoint(&emulator, row.identifier);
        assert_eq!(
            (address.as_str(), port),
            (served_address.as_str(), row.port),
            "case {case}: expected the cluster to publish the host it is served on \
             ({served_address}) and the port it is configured on ({}), got {address}:{port}",
            row.port
        );
        // The pair the control plane published answers for a client of this emulator.
        assert!(
            crate::cluster_engine_endpoint::published_plane(&emulator, &address, port)
                .is_some(),
            "case {case}: expected the published {address}:{port} to be an address that answers"
        );

        // A bare TCP connect completes — the step every one of these clients
        // takes first.
        let probe = TcpStream::connect(("127.0.0.1", served_port)).await;
        assert!(
            probe.is_ok(),
            "case {case}: expected a TCP connection to {served_address}:{served_port} to be \
             accepted, got {:?}",
            probe.err()
        );
        drop(probe);

        // And the wire behind it is the cluster's own database.
        let mut session = postgres_login_over_socket(
            case,
            &served_address,
            served_port,
            row.transport,
            MASTER_USER,
            MASTER_PASSWORD,
            Some(row.database),
        )
        .await
        .unwrap_or_else(|refusal| {
            panic!(
                "case {case}: the admin credential must be admitted at \
                 {served_address}:{served_port}, got {refusal:?}"
            )
        });
        for statement in [
            "CREATE TABLE dialled_here (id INT PRIMARY KEY, val VARCHAR(32))",
            "INSERT INTO dialled_here VALUES (1, 'over-the-socket')",
        ] {
            session.query(statement).await.unwrap_or_else(|refusal| {
                panic!("case {case}: {statement} must run, got {refusal:?}")
            });
        }
        let read = session
            .query("SELECT val FROM dialled_here WHERE id = 1")
            .await
            .unwrap_or_else(|refusal| panic!("case {case}: the SELECT must run, got {refusal:?}"));
        assert_eq!(
            read.only(),
            Some("over-the-socket"),
            "case {case}: expected the row the session wrote, got {read:?}"
        );
        let named = session
            .query("SELECT current_database()")
            .await
            .unwrap_or_else(|refusal| {
                panic!("case {case}: current_database() must run, got {refusal:?}")
            });
        assert_eq!(
            named.only(),
            Some(row.database),
            "case {case}: expected the database the create named, got {named:?}"
        );
    }
}

/// RULE: a credential `GetClusterCredentials` minted for the cluster logs on
/// over a socket to the cluster's database, while the same credential's password
/// presented for ANOTHER minted user is refused as an IAM authentication —
/// `invalid_authorization_specification` (28000), naming the user that was
/// presented.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_minted_credential_logs_on_over_the_socket_and_a_cross_wired_one_does_not() {
    let emulator = Emulator::new();
    available_cluster(
        &emulator,
        "dialable-credentials",
        &[("ClusterType", "single-node")],
    )
    .await;
    let (address, port) = served_endpoint(&emulator, "dialable-credentials");

    // Two mints of the same cluster's database, for two different database
    // users, so each is a credential the cluster itself issued and neither is
    // the other's.
    let mut minted: Vec<(&str, String, String)> = Vec::new();
    for (case, db_user) in [
        ("the first minted user", "scopeduser"),
        ("the second minted user", "otheruser"),
    ] {
        let answer = emulator
            .call(
                "GetClusterCredentials",
                &[
                    ("ClusterIdentifier", "dialable-credentials"),
                    ("DbUser", db_user),
                    ("DbName", state::DEFAULT_DB_NAME),
                    ("AutoCreate", "true"),
                    ("DurationSeconds", "900"),
                ],
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected the mint to be served, got {} with body {}",
            answer.status, answer.body
        );
        let user = answer
            .text("DbUser")
            .unwrap_or_else(|| panic!("case {case}: expected a DbUser, got body {}", answer.body));
        let password = answer.text("DbPassword").unwrap_or_else(|| {
            panic!("case {case}: expected a DbPassword, got body {}", answer.body)
        });
        minted.push((case, user, password));
    }

    // Each mint logs on over the socket and is the database user it stands for.
    for (case, user, password) in &minted {
        let mut session = postgres_login_over_socket(
            case,
            &address,
            port,
            Transport::Tls,
            user,
            password,
            Some(state::DEFAULT_DB_NAME),
        )
        .await
        .unwrap_or_else(|refusal| {
            panic!("case {case}: the minted credential must be admitted, got {refusal:?}")
        });
        let whoami = session
            .query("SELECT current_user")
            .await
            .unwrap_or_else(|refusal| {
                panic!("case {case}: current_user must run, got {refusal:?}")
            });
        // The credential is reported under the `IAMA:` prefix because the user
        // is created on the way in; the database user it stands for is that
        // identity's own, under the plain `IAM:` prefix.
        let runs_as = user.replace(
            state::AUTO_CREATED_DB_USER_PREFIX,
            ::service_common::redshift_database_users::IAM_IDENTITY_DB_USER_PREFIX,
        );
        assert_eq!(
            whoami.only(),
            Some(runs_as.as_str()),
            "case {case}: expected the session to run as {runs_as}, got {whoami:?}"
        );
    }

    // CROSS-WIRED: one mint's user with the other mint's password. Both halves
    // are credentials this cluster issued, and the pair is still not one of
    // them.
    let (_, first_user, first_password) = &minted[0];
    let (_, second_user, second_password) = &minted[1];
    for (case, user, password) in [
        ("the first user with the second's password", first_user, second_password),
        ("the second user with the first's password", second_user, first_password),
    ] {
        let refusal = postgres_login_over_socket(
            case,
            &address,
            port,
            Transport::Tls,
            user,
            password,
            Some(state::DEFAULT_DB_NAME),
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("case {case}: expected the login to be refused"));
        assert_eq!(
            refusal.code, "28000",
            "case {case}: expected the IAM authentication refusal, got {refusal:?}"
        );
        assert_eq!(
            refusal.message,
            format!("IAM authentication failed for user \"{user}\""),
            "case {case}: expected the refusal to name the user it was presented for, got \
             {refusal:?}"
        );
    }
}

/// RULE: a cluster publishes an endpoint only while it has one — a cluster that
/// is still being provisioned publishes none, and the socket a deleted cluster
/// was served on stops accepting connections.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_endpoint_is_published_that_is_not_served() {
    let emulator = Emulator::new();
    let created = emulator
        .call(
            "CreateCluster",
            &[
                ("ClusterIdentifier", "dialable-lifecycle"),
                ("NodeType", "ra3.xlplus"),
                ("MasterUsername", MASTER_USER),
                ("MasterUserPassword", MASTER_PASSWORD),
                ("ClusterType", "single-node"),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case creating: expected the create to be served, got {} with body {}",
        created.status, created.body
    );
    assert_eq!(
        (created.text("Address"), created.text("Port")),
        (None, None),
        "case creating: a cluster that is not serving publishes no endpoint, got {:?}:{:?}",
        created.text("Address"),
        created.text("Port")
    );

    emulator
        .poll_until(
            "dialable-lifecycle",
            "DescribeClusters",
            &[("ClusterIdentifier", "dialable-lifecycle")],
            |answer| answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;
    let described = emulator
        .call(
            "DescribeClusters",
            &[("ClusterIdentifier", "dialable-lifecycle")],
        )
        .await;
    let (address, port) = endpoint_of("available", &described);
    let (served_address, served_port) = served_endpoint(&emulator, "dialable-lifecycle");
    assert_eq!(
        (address.as_str(), port),
        (
            served_address.as_str(),
            u16::try_from(state::DEFAULT_PORT).expect("the documented default fits")
        ),
        "case available: expected the published pair to be the host it is served on \
         ({served_address}) and the port it is configured on, got {address}:{port}"
    );
    let probe = TcpStream::connect(("127.0.0.1", served_port)).await;
    assert!(
        probe.is_ok(),
        "case available: expected {served_address}:{served_port} to be accepted, got {:?}",
        probe.err()
    );
    drop(probe);

    let deleted = emulator
        .call(
            "DeleteCluster",
            &[
                ("ClusterIdentifier", "dialable-lifecycle"),
                ("SkipFinalClusterSnapshot", "true"),
            ],
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case delete: expected the delete to be served, got {} with body {}",
        deleted.status, deleted.body
    );
    // The socket closes with the cluster. Waited for as a CONDITION — the socket
    // refusing a connection — rather than for a fixed time.
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        if TcpStream::connect(("127.0.0.1", served_port)).await.is_err() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case delete: expected the socket {served_address}:{served_port} the deleted cluster \
             was served on to stop accepting connections"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
