// SPDX-License-Identifier: CC0-1.0

//! The TIMING of the rollout gate, read from the data plane: which version a session is
//! served as the CLOCK carries a rollout through its growth intervals.
//!
//! RULE: how far a deployment's rollout has got is owed by the clock, not by anybody
//! calling — a strategy that declares a rollout window reaches its targets one growth
//! interval at a time — and the configuration in force for a session is the one the
//! rollout has reached that session with (`PercentageComplete` is "the percentage of
//! targets for which the deployment is available"). So a session opened before the first
//! interval has elapsed is served the version that was in force BEFORE the rollout
//! started, and a session opened once the whole rollout window has passed is served the
//! new version — with nothing about the deployment written by hand.
//!
//! The companion suite `rollout_percentage_splits_sessions` asserts the gate itself over
//! a table of percentages; this one asserts that the clock is what moves a deployment
//! through them, which is why it writes no percentage into either store: the rollout window
//! the strategy declares is the span the rollout is paced over, so the CLOCK that window is
//! measured on is driven and the service is left to work out the share it owes.
//!
//! The second test here is the other transition the clock owes the data plane: the refusal
//! a withdrawn triple owes a session, which a client converges on by looking again rather
//! than by anything it does. The third is that same refusal for the token a client was
//! HOLDING when the deletion happened — one its own earlier poll was answered from — which
//! keeps resolving for its lifetime and so converges on the withdrawal rather than on a
//! verdict about the request.

use std::time::{Duration, Instant};

use bytes::Bytes;

use super::configuration_session_poll::{Emulator, Hierarchy};

/// The two versions deployed, told apart by their bytes.
const PREVIOUS: &[u8] = br#"{"tier":"one"}"#;
/// See [`PREVIOUS`].
const NEW: &[u8] = br#"{"tier":"two"}"#;

/// RULE: the rollout gate moves with the clock — before the rollout's first growth
/// interval a session is served the previous version, and once the whole rollout window
/// has passed it is served the new one.
#[tokio::test]
async fn the_version_a_session_is_served_follows_the_clock_through_the_rollout() {
    let emulator = Emulator::new();
    let hierarchy = emulator
        .create_hierarchy("paced-app", "production", "flags")
        .await;

    // The previous version goes out with a strategy that has nothing to wait for, and is
    // left to settle, so it is in force for every session when the rollout starts.
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            PREVIOUS,
            "application/json",
            None,
        )
        .await;
    emulator.settle_deployments(&hierarchy);

    // A strategy that declares a rollout window and grows in TWO intervals, so the
    // rollout has reached nobody when the deployment starts and every target once its
    // window has passed.
    const WINDOW_IN_MINUTES: i32 = 1;
    let version = host_version(&emulator, &hierarchy, NEW).await;
    let created = emulator
        .post_json(
            "/deploymentstrategies",
            r#"{"Name":"two-intervals","DeploymentDurationInMinutes":1,"GrowthFactor":50.0,
                "GrowthType":"LINEAR","FinalBakeTimeInMinutes":1440,"ReplicateTo":"NONE"}"#,
        )
        .await;
    assert_eq!(
        created.status,
        201,
        "CreateDeploymentStrategy: expected 201, got {} body {}",
        created.status,
        created.text()
    );
    let strategy = created.string("Id");
    let application_id = &hierarchy.application_id;
    let environment_id = &hierarchy.environment_id;
    let profile_id = &hierarchy.profile_id;
    let started = emulator
        .post_json(
            &format!("/applications/{application_id}/environments/{environment_id}/deployments"),
            &format!(
                r#"{{"DeploymentStrategyId":"{strategy}",
                      "ConfigurationProfileId":"{profile_id}",
                      "ConfigurationVersion":"{version}"}}"#
            ),
        )
        .await;
    assert_eq!(
        started.status,
        201,
        "StartDeployment: expected 201, got {} body {}",
        started.status,
        started.text()
    );

    // Before the first growth interval has elapsed the rollout has reached nobody.
    let served = poll_one_session(&emulator, &hierarchy).await;
    assert_eq!(
        served.as_slice(),
        PREVIOUS,
        "case a rollout whose first interval has not elapsed: expected the previous \
         version, got {:?}",
        String::from_utf8_lossy(&served)
    );

    // Once the whole rollout window has passed, every target has been reached. That window
    // is the one the strategy declared and the rollout is paced over it
    // (`…appconfig…::state::rollout_window`), so the clock it is measured on is driven
    // rather than waited out, and the suite then looks again until the session is served the
    // new version — the CONDITION, on a host of any speed.
    emulator.bring_the_schedule_forward(
        &hierarchy,
        service_com_amazonaws_appconfig_amazonappconfig::state::rollout_window(WINDOW_IN_MINUTES),
    );
    let give_up_at = Instant::now() + CONVERGENCE_DEADLINE;
    loop {
        let served = poll_one_session(&emulator, &hierarchy).await;
        if served.as_slice() == NEW {
            break;
        }
        assert!(
            Instant::now() < give_up_at,
            "case a rollout whose window has passed: expected the new version, got {:?}",
            String::from_utf8_lossy(&served)
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// How long a poll loop here is given to converge on what the clock already owes it: far
/// more than any span the service records a deadline one of (`state::WITHDRAWAL_SPAN`, a
/// deployment's own schedule), so the tests wait for the CONDITION on a host of any speed
/// and fail only on a chain that never converges at all.
const CONVERGENCE_DEADLINE: Duration = Duration::from_secs(120);

/// How long the poll loops below pause between looks. A client polls at the cadence the
/// response tells it to; this one only has to look often enough to notice what fell due
/// shortly after it did.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(250);

/// RULE: the refusal a withdrawn triple owes a session falls due on the CLOCK, and it is
/// owed by the whole poll chain — so a client that keeps polling the session it opened
/// before the deletion, following the rotation its polls hand back, converges on the
/// modelled `ResourceNotFoundException` naming the resource that is gone. Nothing is written
/// into either store here: the deletion goes through AppConfig's own operation and the
/// deadline is reached by waiting for it.
#[tokio::test]
async fn a_session_opened_before_a_deletion_converges_on_the_refusal() {
    let emulator = Emulator::new();
    let hierarchy = emulator
        .create_hierarchy("withdrawn-app", "production", "flags")
        .await;
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            PREVIOUS,
            "application/json",
            None,
        )
        .await;

    // The token the client holds BEFORE the deletion, and the configuration it is serving.
    let token = emulator
        .session_token(
            &hierarchy.application_id,
            &hierarchy.environment_id,
            &hierarchy.profile_id,
        )
        .await;
    let served = emulator.get_latest_configuration(&token).await;
    assert_eq!(
        served.status,
        200,
        "the poll before the deletion expected 200, got {} body {}",
        served.status,
        served.text()
    );
    assert_eq!(
        served.body.as_ref(),
        PREVIOUS,
        "the poll before the deletion must serve the deployed bytes, got {:?}",
        String::from_utf8_lossy(&served.body)
    );

    let application_id = &hierarchy.application_id;
    let environment_id = &hierarchy.environment_id;
    let deleted = emulator
        .send(
            "DELETE",
            &format!("/applications/{application_id}/environments/{environment_id}"),
            "application/json",
            &[],
            Bytes::new(),
        )
        .await;
    assert_eq!(
        deleted.status,
        204,
        "DeleteEnvironment expected 204, got {} body {}",
        deleted.status,
        deleted.text()
    );

    // The client keeps polling the session, presenting the token its last poll handed back
    // — the successor a client is told to poll with next — and looking again until the
    // refusal has fallen due rather than waiting a fixed time for it.
    let mut holding = served.next_token();
    let give_up_at = Instant::now() + CONVERGENCE_DEADLINE;
    let refusal = loop {
        let poll = emulator.get_latest_configuration(&holding).await;
        if poll.status != 200 {
            break poll;
        }
        holding = poll.next_token();
        assert!(
            Instant::now() < give_up_at,
            "a configuration session opened before its environment was deleted must stop \
             being served: its polls were still answered 200 with {:?} for the whole \
             poll window",
            String::from_utf8_lossy(&poll.body)
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    };

    assert_eq!(
        refusal.status,
        404,
        "the poll expected 404 once the withdrawal had fallen due, got {} \
         body {}",
        refusal.status,
        refusal.text()
    );
    assert_eq!(
        refusal.error_code(),
        "ResourceNotFoundException",
        "expected ResourceNotFoundException, got {}",
        refusal.text()
    );
    let body = refusal.json();
    assert_eq!(
        body["ResourceType"].as_str(),
        Some("Environment"),
        "expected the ResourceType of the level that is gone, got {}",
        refusal.text()
    );
    assert_eq!(
        body["Message"].as_str(),
        Some("Environment not found"),
        "expected the level's fixed not-found sentence, got {}",
        refusal.text()
    );
    assert_eq!(
        body["ReferencedBy"]["EnvironmentIdentifier"].as_str(),
        Some(hierarchy.environment_id.as_str()),
        "expected ReferencedBy to name the environment the session referenced, got {}",
        refusal.text()
    );
    assert!(
        refusal.header("next-poll-configuration-token").is_none(),
        "a refused poll serves nothing, so it must rotate no token, got {}",
        refusal.text()
    );
}

/// One row of [`a_token_the_client_holds_from_before_a_deletion_converges_on_the_refusal`]:
/// how deep the poll chain had been walked when the environment was deleted, WHICH of the
/// tokens that chain had minted the client keeps presenting, how the session spelled its
/// triple and what it was being served.
#[derive(Debug, Clone, Copy)]
struct HeldTokenCase {
    name: &'static str,
    /// Polls the session made BEFORE the deletion, each presenting the token the one before
    /// it handed back — so a row with none holds the token the session was started with and
    /// a row with several holds one a poll minted.
    polls_before: usize,
    /// Which token of the chain the client holds and keeps presenting afterwards: `0` is
    /// the one `StartConfigurationSession` minted, `n` the successor the `n`th poll rotated.
    /// A row whose held token is not the chain's last has already ANSWERED a poll.
    held: usize,
    /// Whether the session spelled its triple by id rather than by name — each identifier is
    /// "the ID or the name" of its level, and `ReferencedBy` echoes the spelling used.
    by_id: bool,
    content: &'static [u8],
    content_type: &'static str,
}

const HELD_TOKEN_CASES: &[HeldTokenCase] = &[
    HeldTokenCase {
        name: "the token the session was started with, which has answered no poll yet",
        polls_before: 0,
        held: 0,
        by_id: true,
        content: br#"{"shared":"between-both-environments"}"#,
        content_type: "application/json",
    },
    HeldTokenCase {
        name: "the token the session was started with, which answered its one poll before \
               the deletion",
        polls_before: 1,
        held: 0,
        by_id: true,
        content: b"on",
        content_type: "text/plain",
    },
    HeldTokenCase {
        name: "a successor two polls deep, which answered the poll before the deletion",
        polls_before: 3,
        held: 2,
        by_id: false,
        content: &[0x01, 0x02, 0x03, 0x04],
        content_type: "application/octet-stream",
    },
];

/// RULE: answering a poll does not use a configuration token up — the one thing that stops
/// a token resolving is its own lifetime running out — so the token a client is HOLDING
/// when its environment is deleted is still a live capability, and what it is answered is
/// the verdict the session's withdrawal owes: served from the configuration the session is
/// bound to until the refusal the deletion made due has fallen due on the CLOCK, and the
/// modelled `ResourceNotFoundException` (404) naming the resource that is gone from then
/// on. A client that keeps presenting that one token therefore converges on the withdrawal
/// refusal, and is never told instead that its REQUEST was malformed.
///
/// This is the half [`a_session_opened_before_a_deletion_converges_on_the_refusal`] above
/// does not reach: that client follows the rotation its polls hand back, while this one
/// re-presents a token its own earlier poll was answered from. WHICH level of the hierarchy
/// is removed is the table in `super::deletion_does_not_break_a_bound_session`; the rows
/// here differ along which token of the chain is held, how deep the chain was walked,
/// whether that token had already answered a poll, the spelling of the triple and the form
/// and content type of the configuration. Nothing is written into either store: the deletion
/// goes through AppConfig's own operation and the deadline is reached by looking again.
#[tokio::test]
async fn a_token_the_client_holds_from_before_a_deletion_converges_on_the_refusal() {
    for case in HELD_TOKEN_CASES {
        let name = case.name;
        let emulator = Emulator::new();
        let hierarchy = emulator
            .create_hierarchy("held-token-app", "production", "flags")
            .await;
        emulator
            .deploy(
                &hierarchy,
                &hierarchy.profile_id,
                case.content,
                case.content_type,
                None,
            )
            .await;

        let (application, environment, profile) = if case.by_id {
            (
                &hierarchy.application_id,
                &hierarchy.environment_id,
                &hierarchy.profile_id,
            )
        } else {
            (
                &hierarchy.application_name,
                &hierarchy.environment_name,
                &hierarchy.profile_name,
            )
        };

        // The chain as the store holds it: the token the session was started with, plus one
        // for each poll it made before the deletion.
        let mut chain = vec![emulator.session_token(application, environment, profile).await];
        for poll in 0..case.polls_before {
            let holding = chain
                .last()
                .expect("the chain always holds the token it was started with")
                .clone();
            let served = emulator.get_latest_configuration(&holding).await;
            assert_eq!(
                served.status,
                200,
                "case {name}: poll {poll} before the deletion expected 200, got {} body {}",
                served.status,
                served.text()
            );
            chain.push(served.next_token());
        }
        let held = chain
            .get(case.held)
            .unwrap_or_else(|| {
                panic!(
                    "case {name}: the chain must hold token {} after {} poll(s)",
                    case.held, case.polls_before
                )
            })
            .clone();

        let application_id = &hierarchy.application_id;
        let environment_id = &hierarchy.environment_id;
        let deleted = emulator
            .send(
                "DELETE",
                &format!("/applications/{application_id}/environments/{environment_id}"),
                "application/json",
                &[],
                Bytes::new(),
            )
            .await;
        assert_eq!(
            deleted.status,
            204,
            "case {name}: DeleteEnvironment expected 204, got {} body {}",
            deleted.status,
            deleted.text()
        );

        // THE RULE: the client presents the ONE token it is holding, over and over, and
        // looks again until the refusal has fallen due rather than waiting a fixed time for
        // it. Every answer before the deadline is served from the session's binding — the
        // configuration it is bound to, or nothing for a client that already holds it — and
        // presenting the same token again is answered again, so the only non-200 that can
        // end this loop is the withdrawal's.
        let give_up_at = Instant::now() + CONVERGENCE_DEADLINE;
        let refusal = loop {
            let poll = emulator.get_latest_configuration(&held).await;
            if poll.status != 200 {
                break poll;
            }
            assert!(
                poll.body.is_empty() || poll.body.as_ref() == case.content,
                "case {name}: a poll served from the session's binding must serve the \
                 configuration it is bound to, got {:?}",
                String::from_utf8_lossy(&poll.body)
            );
            assert!(
                Instant::now() < give_up_at,
                "case {name}: a token minted before the environment was deleted must stop \
                 serving, and its polls were still answered 200 for the whole poll window"
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        };

        assert_eq!(
            refusal.status,
            404,
            "case {name}: the poll expected 404 once the withdrawal had fallen due, got {} \
             body {}",
            refusal.status,
            refusal.text()
        );
        assert_eq!(
            refusal.error_code(),
            "ResourceNotFoundException",
            "case {name}: a token the client holds from before the deletion must be answered \
             the withdrawal's refusal rather than a verdict about the request, got {}",
            refusal.text()
        );
        let body = refusal.json();
        assert_eq!(
            body["ResourceType"].as_str(),
            Some("Environment"),
            "case {name}: expected the ResourceType of the level that is gone, got {}",
            refusal.text()
        );
        assert_eq!(
            body["Message"].as_str(),
            Some("Environment not found"),
            "case {name}: expected the level's fixed not-found sentence, got {}",
            refusal.text()
        );
        assert_eq!(
            body["ReferencedBy"]["EnvironmentIdentifier"].as_str(),
            Some(environment.as_str()),
            "case {name}: expected ReferencedBy to name the environment the session \
             referenced, got {}",
            refusal.text()
        );
        assert!(
            refusal.header("next-poll-configuration-token").is_none(),
            "case {name}: a refused poll serves nothing, so it must rotate no token, got {}",
            refusal.text()
        );

        // And that refusal is the STABLE answer the client's loop converges on: the same
        // held token presented again is refused the same way.
        let again = emulator.get_latest_configuration(&held).await;
        assert_eq!(
            again.status,
            404,
            "case {name}: the held token presented again expected 404, got {} body {}",
            again.status,
            again.text()
        );
        assert_eq!(
            again.error_code(),
            "ResourceNotFoundException",
            "case {name}: the held token presented again expected the same refusal, got {}",
            again.text()
        );
    }
}

/// Open one session over the triple, poll it once, and answer the bytes it was served.
async fn poll_one_session(emulator: &Emulator, hierarchy: &Hierarchy) -> Vec<u8> {
    let token = emulator
        .session_token(
            &hierarchy.application_id,
            &hierarchy.environment_id,
            &hierarchy.profile_id,
        )
        .await;
    let reply = emulator.get_latest_configuration(&token).await;
    assert_eq!(
        reply.status,
        200,
        "GetLatestConfiguration must answer 200, got {} body {}",
        reply.status,
        reply.text()
    );
    reply.body.to_vec()
}

/// Write one hosted configuration version, answering the version number AppConfig minted.
async fn host_version(emulator: &Emulator, hierarchy: &Hierarchy, content: &[u8]) -> String {
    let application_id = &hierarchy.application_id;
    let profile_id = &hierarchy.profile_id;
    let written = emulator
        .send(
            "POST",
            &format!(
                "/applications/{application_id}/configurationprofiles/{profile_id}\
                 /hostedconfigurationversions"
            ),
            "application/json",
            &[],
            Bytes::copy_from_slice(content),
        )
        .await;
    assert_eq!(
        written.status,
        201,
        "CreateHostedConfigurationVersion: expected 201, got {} body {}",
        written.status,
        written.text()
    );
    written
        .header("version-number")
        .unwrap_or_else(|| panic!("no Version-Number header; headers {:?}", written.headers))
        .to_string()
}
