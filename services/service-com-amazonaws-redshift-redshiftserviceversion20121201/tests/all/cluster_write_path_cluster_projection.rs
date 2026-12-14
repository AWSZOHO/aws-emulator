// SPDX-License-Identifier: CC0-1.0

//! What the `Cluster` a WRITE answers with reports about where the cluster's
//! database is reached and which state the write left it in, end to end over the
//! awsQuery wire.
//!
//! Two rules, over every operation that answers with a `Cluster`:
//!
//! 1. **`Cluster$Endpoint` reports the host this emulator SERVES the cluster's
//!    database on and the port the cluster is CONFIGURED on — in the
//!    answer of every write path, exactly as in the answer of a read.**
//!    `Endpoint$Port` is "The port that the database engine is listening on"
//!    (`smithy_query(query="shape", shape="Endpoint")`) and the port a cluster
//!    accepts connections on is its own configuration
//!    (`CreateCluster$Port`: "The port number on which the cluster accepts
//!    incoming connections. … Default: 5439",
//!    `smithy_query(query="doc", shape="CreateClusterMessage", member="Port")`),
//!    so a write that moves that configuration moves what every later answer
//!    publishes; the core owns the interface and the port range it binds its
//!    listeners in, so the ADDRESS half is the listener's own and the socket it
//!    assigned answers beside the published pair.
//!    [`crate::cluster_configured_port`] owns the configured value's whole rule.
//! 2. **A pause and a resume report the state that work has of its OWN —
//!    `pausing` while the suspension is being applied and `resuming` while the
//!    compute is being brought back — rather than the generic state any other
//!    change is applied in, so a client waiting for a pause or a resume can tell
//!    it from an unrelated `ModifyCluster`.** Each then settles on its terminal
//!    state at the due instant: `paused` for the pause, `available` for the
//!    resume.
//!
//! The rows span what rule 1 generalises over: a cluster whose create named no
//! port (the documented default), one on each published band
//! (`CreateCluster$Port`: "Select a port within the ranges 5431-5455 or
//! 8191-8215" for RG/RA3 nodes), one inside the widest documented range
//! (1150-65535) and outside every narrower band, and a cluster whose port a
//! `ModifyCluster` moved after it was created. Every row drives the WHOLE write
//! surface that answers with a cluster — a role change, a configuration change,
//! a restart, a pause, a resume and the delete — so the rule is asserted per
//! operation and not only where it was first observed.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{Answer, Emulator};

/// The admin user and password every cluster here is created with. A test
/// credential, and the only place in this suite it appears.
const MASTER_USER: &str = "adminuser";
const MASTER_PASSWORD: &str = "Pw9xZqWritePath1";

/// An IAM role ARN a role change names. The association is the subject, not the
/// role, so one well-formed ARN serves every row.
const PROBE_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/write-path-probe";

/// One row: the cluster a case drives, the `Port` its create names (`None` for a
/// create that names none), and the port that leaves the cluster CONFIGURED on.
struct Row {
    case: &'static str,
    identifier: &'static str,
    port: Option<&'static str>,
    configured: u16,
}

/// The rows, read off `CreateClusterMessage$Port`'s documented default and
/// ranges.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create naming no port, which takes the documented default",
            identifier: "write-path-default",
            port: None,
            configured: u16::try_from(state::DEFAULT_PORT).expect("the documented default fits"),
        },
        Row {
            case: "a create naming a port in the first published band",
            identifier: "write-path-band-one",
            port: Some("5431"),
            configured: 5431,
        },
        Row {
            case: "a create naming a port in the second published band",
            identifier: "write-path-band-two",
            port: Some("8215"),
            configured: 8215,
        },
        Row {
            case: "a create naming a port inside the widest range and outside every band",
            identifier: "write-path-wide-range",
            port: Some("1150"),
            configured: 1150,
        },
    ]
}

/// Create the cluster `identifier` and wait for it to serve.
async fn available_cluster(emulator: &Emulator, identifier: &str, port: Option<&str>) {
    let mut params: Vec<(&str, &str)> = vec![
        ("ClusterIdentifier", identifier),
        ("NodeType", "ra3.xlplus"),
        ("MasterUsername", MASTER_USER),
        ("MasterUserPassword", MASTER_PASSWORD),
        ("ClusterType", "single-node"),
    ];
    if let Some(port) = port {
        params.push(("Port", port));
    }
    let created = emulator.call("CreateCluster", &params).await;
    assert_eq!(
        created.status, 200,
        "case {identifier}: expected the create to be served, got {} with body {}",
        created.status, created.body
    );
    await_status(emulator, identifier, identifier, state::STATUS_AVAILABLE).await;
}

/// Poll the read until the cluster reports `status`, so the wait ends on the
/// CONDITION rather than after a fixed time.
async fn await_status(emulator: &Emulator, case: &str, identifier: &str, status: &str) -> Answer {
    let (answer, _polls) = emulator
        .poll_until(
            case,
            "DescribeClusters",
            &[("ClusterIdentifier", identifier)],
            |answer| answer.text("ClusterStatus").as_deref() == Some(status),
        )
        .await;
    answer
}

/// The `Endpoint.Port` one answer reports, as a client reads it.
fn published_port(case: &str, answer: &Answer) -> u16 {
    answer
        .text("Port")
        .and_then(|port| port.parse::<u16>().ok())
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected the answer to publish the cluster's endpoint port, got \
                 body {}",
                answer.body
            )
        })
}

/// Assert that `answer` was served and publishes `expected` as the cluster's
/// endpoint port.
fn assert_publishes(case: &str, answer: &Answer, expected: u16) {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the call to be served, got {} with body {}",
        answer.status, answer.body
    );
    let port = published_port(case, answer);
    assert_eq!(
        port, expected,
        "case {case}: expected the cluster's configured endpoint port {expected}, got {port}"
    );
}

/// RULE 1: every write path that answers with a `Cluster` publishes the port the
/// cluster is CONFIGURED on, whichever write answered — and a write that moves
/// that configuration moves what every later answer publishes with it.
#[tokio::test]
async fn every_write_path_publishes_the_clusters_configured_port() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;
        let identifier = row.identifier;
        available_cluster(&emulator, identifier, row.port).await;
        // The port every answer below has to publish: the cluster's own
        // configuration.
        let configured = row.configured;
        // The pair the control plane publishes answers for a client of this
        // emulator, beside the socket the core assigned the listener.
        assert!(
            crate::cluster_engine_endpoint::published_plane(&emulator, "127.0.0.1", configured)
                .is_some(),
            "case {case}: expected the configured 127.0.0.1:{configured} to be an address that \
             answers"
        );

        // A read is the baseline: the write paths below have to agree with it.
        let read = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", identifier)])
            .await;
        assert_publishes(&format!("{case}: the read"), &read, configured);

        // A ROLE change.
        let roles = emulator
            .call(
                "ModifyClusterIamRoles",
                &[
                    ("ClusterIdentifier", identifier),
                    ("AddIamRoles.IamRoleArn.1", PROBE_ROLE_ARN),
                ],
            )
            .await;
        assert_publishes(&format!("{case}: a role change"), &roles, configured);
        await_status(&emulator, case, identifier, state::STATUS_AVAILABLE).await;

        // A CONFIGURATION change.
        let modified = emulator
            .call(
                "ModifyCluster",
                &[
                    ("ClusterIdentifier", identifier),
                    ("AllowVersionUpgrade", "false"),
                ],
            )
            .await;
        assert_publishes(
            &format!("{case}: a configuration change"),
            &modified,
            configured,
        );
        await_status(&emulator, case, identifier, state::STATUS_AVAILABLE).await;

        // A RESTART.
        let rebooted = emulator
            .call("RebootCluster", &[("ClusterIdentifier", identifier)])
            .await;
        assert_publishes(&format!("{case}: a restart"), &rebooted, configured);
        await_status(&emulator, case, identifier, state::STATUS_AVAILABLE).await;

        // A PAUSE and the RESUME after it.
        let paused = emulator
            .call("PauseCluster", &[("ClusterIdentifier", identifier)])
            .await;
        assert_publishes(&format!("{case}: a pause"), &paused, configured);
        await_status(&emulator, case, identifier, state::STATUS_PAUSED).await;
        let resumed = emulator
            .call("ResumeCluster", &[("ClusterIdentifier", identifier)])
            .await;
        assert_publishes(&format!("{case}: a resume"), &resumed, configured);
        await_status(&emulator, case, identifier, state::STATUS_AVAILABLE).await;

        // A MODIFY that MOVES the configured port: the cluster goes on being
        // served on the socket it was served on — the engine's sessions do not
        // move because a configuration member did — while every answer from then
        // on publishes the port it was moved onto.
        let moved = emulator
            .call(
                "ModifyCluster",
                &[("ClusterIdentifier", identifier), ("Port", "8191")],
            )
            .await;
        assert_publishes(
            &format!("{case}: a modify that moves the port"),
            &moved,
            8191,
        );
        await_status(&emulator, case, identifier, state::STATUS_AVAILABLE).await;
        let after = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", identifier)])
            .await;
        assert_publishes(&format!("{case}: the read after the move"), &after, 8191);
        // The port the modify moved the cluster onto answers for a client of
        // this emulator from now on.
        assert!(
            crate::cluster_engine_endpoint::published_plane(&emulator, "127.0.0.1", 8191).is_some(),
            "case {case}: expected the moved configuration 127.0.0.1:8191 to answer"
        );

        // And the DELETE, the last answer this cluster's record ever gives.
        let deleted = emulator
            .call(
                "DeleteCluster",
                &[
                    ("ClusterIdentifier", identifier),
                    ("SkipFinalClusterSnapshot", "true"),
                ],
            )
            .await;
        assert_publishes(&format!("{case}: the delete"), &deleted, 8191);
        assert_eq!(
            deleted.text("ClusterStatus").as_deref(),
            Some(state::STATUS_DELETING),
            "case {case}: the delete reports the state it put the cluster in, got {:?}",
            deleted.text("ClusterStatus")
        );
    }
}

/// RULE 2: a pause reports `pausing` and settles on `paused`; a resume reports
/// `resuming` and settles on `available` — each distinguishable from the state
/// any other change to the cluster is applied in.
#[tokio::test]
async fn a_pause_and_a_resume_report_their_own_transient_state() {
    let emulator = Emulator::new();
    let identifier = "write-path-power-cycle";
    available_cluster(&emulator, identifier, None).await;

    // For CONTRAST, once: a change to the cluster's SHAPE is work the service
    // applies to a serving cluster, and it reports the generic state every such
    // change is applied in. The pause and the resume below report states of
    // their own, which is what makes a pause-specific wait possible at all.
    let resized = emulator
        .call(
            "ModifyCluster",
            &[
                ("ClusterIdentifier", identifier),
                ("NodeType", "ra3.4xlarge"),
            ],
        )
        .await;
    assert_eq!(
        resized.status, 200,
        "case the contrast: expected the shape change to be served, got {} with body {}",
        resized.status, resized.body
    );
    assert_eq!(
        resized.text("ClusterStatus").as_deref(),
        Some(state::STATUS_MODIFYING),
        "case the contrast: expected an unrelated change to report {:?}, got {:?}",
        state::STATUS_MODIFYING,
        resized.text("ClusterStatus")
    );
    await_status(&emulator, "the contrast", identifier, state::STATUS_AVAILABLE).await;

    // Two cycles, so the states hold of a cluster that has already been through
    // one — and the pause/resume states are not a once-only artefact of a
    // freshly created cluster.
    for cycle in ["the first power cycle", "the second power cycle"] {
        let paused = emulator
            .call("PauseCluster", &[("ClusterIdentifier", identifier)])
            .await;
        assert_eq!(
            paused.status, 200,
            "case {cycle}: expected the pause to be served, got {} with body {}",
            paused.status, paused.body
        );
        assert_eq!(
            paused.text("ClusterStatus").as_deref(),
            Some(state::STATUS_PAUSING),
            "case {cycle}: expected the pause to report {:?}, got {:?}",
            state::STATUS_PAUSING,
            paused.text("ClusterStatus")
        );
        assert_eq!(
            paused.text("ClusterAvailabilityStatus").as_deref(),
            Some("Modifying"),
            "case {cycle}: expected a cluster being suspended to report itself intermittently \
             available, got {:?}",
            paused.text("ClusterAvailabilityStatus")
        );
        // The state is reported by a READ too, for as long as the suspension is
        // being applied, and it settles on `paused`.
        let suspended = await_status(&emulator, cycle, identifier, state::STATUS_PAUSED).await;
        assert_eq!(
            suspended.text("ClusterAvailabilityStatus").as_deref(),
            Some("Unavailable"),
            "case {cycle}: expected a suspended cluster to be unavailable for queries, got {:?}",
            suspended.text("ClusterAvailabilityStatus")
        );

        let resumed = emulator
            .call("ResumeCluster", &[("ClusterIdentifier", identifier)])
            .await;
        assert_eq!(
            resumed.status, 200,
            "case {cycle}: expected the resume to be served, got {} with body {}",
            resumed.status, resumed.body
        );
        assert_eq!(
            resumed.text("ClusterStatus").as_deref(),
            Some(state::STATUS_RESUMING),
            "case {cycle}: expected the resume to report {:?}, got {:?}",
            state::STATUS_RESUMING,
            resumed.text("ClusterStatus")
        );
        assert_eq!(
            resumed.text("ClusterAvailabilityStatus").as_deref(),
            Some("Modifying"),
            "case {cycle}: expected a cluster being brought back to report itself \
             intermittently available, got {:?}",
            resumed.text("ClusterAvailabilityStatus")
        );
        let serving = await_status(&emulator, cycle, identifier, state::STATUS_AVAILABLE).await;
        assert_eq!(
            serving.text("ClusterAvailabilityStatus").as_deref(),
            Some(state::AVAILABILITY_STATUS_AVAILABLE),
            "case {cycle}: expected the resumed cluster to serve queries again, got {:?}",
            serving.text("ClusterAvailabilityStatus")
        );
    }

    // The transient states are states the service only passes THROUGH: a pause
    // of a cluster that is already being suspended, or a resume of one already
    // being brought back, is refused — the same precondition every other state
    // is checked against. The clock is stopped so the cluster stays inside the
    // span however long the calls take.
    emulator.stop_clock();
    let paused = emulator
        .call("PauseCluster", &[("ClusterIdentifier", identifier)])
        .await;
    assert_eq!(
        paused.text("ClusterStatus").as_deref(),
        Some(state::STATUS_PAUSING),
        "case the refusals: expected the pause to report {:?}, got {:?}",
        state::STATUS_PAUSING,
        paused.text("ClusterStatus")
    );
    for (case, action) in [
        ("a second pause while the first is being applied", "PauseCluster"),
        ("a resume of a cluster that is still being suspended", "ResumeCluster"),
    ] {
        let refused = emulator
            .call(action, &[("ClusterIdentifier", identifier)])
            .await;
        assert_eq!(
            (refused.status, refused.error_code().as_deref()),
            (400, Some("InvalidClusterState")),
            "case {case}: expected 400 InvalidClusterState, got {} / {:?} with body {}",
            refused.status,
            refused.error_code(),
            refused.body
        );
    }
    // Advancing the stopped clock across the span settles the suspension, which
    // is what the pause owed all along.
    emulator.advance_clock(state::PROVISIONING_SPAN);
    await_status(&emulator, "the refusals", identifier, state::STATUS_PAUSED).await;
}
