// SPDX-License-Identifier: CC0-1.0

//! What a client whose poll has a SHORT BUDGET is answered, over the same router the emulator
//! serves from (the shared `network_connector_lifecycle` harness), with nothing about the store
//! arranged.
//!
//! RULE under test: the asynchronous work a call of this control plane starts falls due inside
//! the budget a CLIENT gives the loop the documentation prescribes, whatever interval that client
//! probes at and however few probes its budget pays for. `CreateNetworkConnector` is asynchronous
//! — the connector "starts in `PENDING` state while ENIs are provisioned in your VPC" and a
//! client is told to "use `GetNetworkConnector` to poll the connector state until it reaches
//! `ACTIVE`" — and an update's status "transitions through `InProgress` to `Successful`", while a
//! delete's cleanup ends in the `ResourceNotFoundException` a read of a removed connector is
//! answered. Each of those is a loop a client runs with a budget of its own, so a window wider
//! than that budget is one the loop expires against: the client is left with no terminal state at
//! all, and everything the model states over the state the work reaches (attaching the connector
//! to a compute resource, updating it, deleting it) is unreachable.
//!
//! The rows span what the rule generalises over: WHICH window a call of this control plane opens
//! (the create's provisioning, an accepted update in flight, an accepted delete's cleanup) and
//! WHICH shape of poll the client runs inside one budget — many short intervals, a few longer
//! ones, and the two-look poll a client that probes twice a second apart runs. Each row's budget
//! is checked against [`SHORTEST_BUDGET`], so no row can pass by giving the service more time
//! than the rule allows it.
//!
//! The other end of the same window — that it is still OPEN to the requests a client sends next,
//! so the transient and the refusals the model states over it are reachable — is the sibling
//! suites' ([`crate::pending_window_outlives_the_calls_that_follow`] end to end, and
//! [`crate::owed_transitions_fall_due_inside_a_poll`] off the record's own arithmetic).
//!
//! Nothing here asserts on the wall clock or waits outside a poll loop: each row looks again for
//! its CONDITION, and a row that converges answers on the look that finds it. A slower host
//! spends longer per look, which only gives the condition more room, so no row is decided by how
//! fast the host runs.

use std::time::Duration;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::network_connector_lifecycle::{
    asked_configuration, at, create, delete, emulator, get, minimal_create, provisioned, text,
    update, Answer,
};

/// The shortest budget a client gives the loop the documentation prescribes.
///
/// The budget is the CLIENT'S and no document states one: a workflow that creates a connector,
/// polls it and then uses it may allow the convergence no more than a second before it gives up.
/// That is the budget every row below spends, so what the rows assert is that the window closes
/// inside the smallest budget a client is likely to give it rather than inside a generous one.
const SHORTEST_BUDGET: Duration = Duration::from_secs(1);

/// One client's poll: how long it waits between two looks, and how many looks its budget pays
/// for.
#[derive(Clone, Copy, Debug)]
struct ClientPoll {
    case: &'static str,
    between_looks: Duration,
    looks: u32,
}

/// Three ways a client spends one budget, from many short intervals to two long ones.
const CLIENT_POLLS: [ClientPoll; 3] = [
    ClientPoll {
        case: "ten looks a tenth of a second apart",
        between_looks: Duration::from_millis(100),
        looks: 10,
    },
    ClientPoll {
        case: "four looks a quarter of a second apart",
        between_looks: Duration::from_millis(250),
        looks: 4,
    },
    ClientPoll {
        case: "two looks half a second apart",
        between_looks: Duration::from_millis(500),
        looks: 2,
    },
];

/// Which window a row is about: every one a call of this control plane opens.
#[derive(Clone, Copy, Debug)]
enum Window {
    /// `CreateNetworkConnector`: the connector "starts in `PENDING` state while ENIs are
    /// provisioned in your VPC" and the poll runs "until it reaches `ACTIVE`".
    Provisioning,
    /// `UpdateNetworkConnector`: `LastUpdateStatus` "transitions through `InProgress` to
    /// `Successful`".
    UpdateInFlight,
    /// `DeleteNetworkConnector`: "the connector transitions to `DELETING` state", and once the
    /// deletion completes a read answers `ResourceNotFoundException`.
    DeleteInFlight,
}

/// Every window, so no row's starting call can be special-cased.
const EVERY_WINDOW: [Window; 3] = [
    Window::Provisioning,
    Window::UpdateInFlight,
    Window::DeleteInFlight,
];

/// What the loop a client runs over this window is waiting to be answered.
fn converges_on(window: Window) -> &'static str {
    match window {
        Window::Provisioning => "State ACTIVE",
        Window::UpdateInFlight => "LastUpdateStatus Successful",
        Window::DeleteInFlight => "HTTP 404 for the removed connector",
    }
}

/// Whether `answer` is the one the loop over this window is waiting for.
fn has_converged(window: Window, answer: &Answer) -> bool {
    match window {
        Window::Provisioning => answer.status == 200 && text(&answer.body, "/State") == "ACTIVE",
        Window::UpdateInFlight => {
            answer.status == 200 && text(&answer.body, "/LastUpdateStatus") == "Successful"
        }
        Window::DeleteInFlight => answer.status == 404,
    }
}

/// Bring the connector `name` to the point this row's starting call is made from, and make that
/// call, answering what it reported.
///
/// The two rows whose window a mutation opens need an `ACTIVE` connector to make that mutation
/// on, which is what the clock owes a new one: the harness's poll looks for that CONDITION, and
/// only the window the row's own starting call opens is the one its budget is spent on.
async fn start_the_work(router: &MultiServiceRouter, window: Window, name: &str) -> Answer {
    let created = create(router, minimal_create(name)).await;
    if let Window::Provisioning = window {
        return created;
    }
    provisioned(router, name).await;
    match window {
        Window::UpdateInFlight => {
            update(
                router,
                name,
                json!({ "Configuration": asked_configuration() }),
            )
            .await
        }
        _ => delete(router, name).await,
    }
}

/// Run `client`'s poll over `GetNetworkConnector` and answer the last look it took, stopping at
/// the look that finds the window closed.
async fn poll_on_a_budget(
    router: &MultiServiceRouter,
    name: &str,
    window: Window,
    client: ClientPoll,
) -> Answer {
    let mut last = None;
    for _ in 0..client.looks {
        // The same wait the shared harness's poll loop takes between two looks: this service
        // runs no background work, so a look answers from the record whatever the thread did
        // in between.
        std::thread::sleep(client.between_looks);
        let answer = get(router, name).await;
        if has_converged(window, &answer) {
            return answer;
        }
        last = Some(answer);
    }
    last.expect("a client's poll takes at least one look")
}

/// RULE: every window a call of this control plane opens closes inside the budget a client gives
/// the documented poll, whatever interval that client probes at.
#[tokio::test]
async fn every_window_a_call_opens_closes_inside_a_short_client_poll() {
    for window in EVERY_WINDOW {
        for client in CLIENT_POLLS {
            let case = format!("{window:?}, polled by a client taking {}", client.case);
            let budget = client.between_looks * client.looks;
            assert!(
                budget <= SHORTEST_BUDGET,
                "case {case:?}: the row has to spend a client's budget and no more \
                 ({SHORTEST_BUDGET:?}), but it would spend {budget:?}"
            );

            let router = emulator();
            let name = "short_budget";
            let started = start_the_work(&router, window, name).await;
            assert_eq!(
                started.status, 202,
                "case {case:?}: the call that opens the window must be accepted, got {} with {:?}",
                started.status, started.body
            );

            let last = poll_on_a_budget(&router, name, window, client).await;
            assert!(
                has_converged(window, &last),
                "case {case:?}: the documented poll must converge on {} inside the budget the \
                 client gives it ({} looks {:?} apart), last answer {} with {:?}",
                converges_on(window),
                client.looks,
                client.between_looks,
                last.status,
                last.body
            );
        }
    }
}

/// RULE, stated of the loop the create's own documentation prescribes and of the connector that
/// loop reports: a client that creates a connector and polls `GetNetworkConnector` on a short
/// budget is answered the connector it created, in the state the provisioning reached, and the
/// calls the documentation gates on that state are served from there.
///
/// The rows differ in which `Identifier` form the poll addresses the connector in — `Name`, the
/// service-assigned `Id` and the `Arn` are all forms `NetworkConnectorIdentifier` accepts — since
/// the convergence is the resource's and not the reference's.
#[tokio::test]
async fn a_client_that_creates_and_polls_on_a_short_budget_can_use_the_connector() {
    let forms = ["name", "id", "arn"];

    for form in forms {
        let client = CLIENT_POLLS[0];
        let case = format!("the poll addresses the connector by {form}");
        let router = emulator();
        let name = "short_budget_usable";
        let created = create(&router, minimal_create(name)).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: creating {name:?} must be accepted, got {} with {:?}",
            created.status, created.body
        );
        let id = text(&created.body, "/Id");
        let arn = text(&created.body, "/Arn");
        let identifier = match form {
            "name" => name.to_string(),
            "id" => id.clone(),
            _ => arn.clone(),
        };

        let settled = poll_on_a_budget(&router, &identifier, Window::Provisioning, client).await;
        assert!(
            has_converged(Window::Provisioning, &settled),
            "case {case:?}: the documented poll must converge on State ACTIVE inside the budget \
             the client gives it ({} looks {:?} apart), last answer {} with {:?}",
            client.looks,
            client.between_looks,
            settled.status,
            settled.body
        );
        assert_eq!(
            at(&settled.body, "/Id"),
            json!(id),
            "case {case:?}: the poll reports the connector the create minted, got {:?}",
            at(&settled.body, "/Id")
        );
        assert_eq!(
            at(&settled.body, "/Arn"),
            json!(arn),
            "case {case:?}: the poll reports the ARN the create issued, got {:?}",
            at(&settled.body, "/Arn")
        );

        // "The connector must be in `ACTIVE` state to accept updates": the state the poll
        // converged on is the one that call is stated over, so it is served from there.
        let accepted = update(
            &router,
            &identifier,
            json!({ "Configuration": asked_configuration() }),
        )
        .await;
        assert_eq!(
            accepted.status, 202,
            "case {case:?}: the connector the poll found ACTIVE accepts an update, got {} with \
             {:?}",
            accepted.status, accepted.body
        );
    }
}
