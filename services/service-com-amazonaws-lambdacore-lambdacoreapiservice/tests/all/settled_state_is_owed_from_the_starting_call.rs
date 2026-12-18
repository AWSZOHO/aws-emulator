// SPDX-License-Identifier: CC0-1.0

//! What the FIRST report a client takes after an asynchronous call is answered, over the same
//! router the emulator serves from (the shared `network_connector_lifecycle` harness), with
//! nothing about the store arranged and nothing waited for.
//!
//! RULE under test: the outcome of the asynchronous work a call of this control plane starts is
//! owed from the instant that call answers, so the transient is the starting call's own answer
//! and the FIRST call that reports the record afterwards carries the state the work reached.
//! `CreateNetworkConnector` is asynchronous — the connector "starts in `PENDING` state while
//! ENIs are provisioned in your VPC" and a client is told to "use `GetNetworkConnector` to poll
//! the connector state until it reaches `ACTIVE`" — and an update's `LastUpdateStatus`
//! "transitions through `InProgress` to `Successful`". The interval that poll probes at and the
//! budget it allows the loop are the CLIENT'S: a client that probes once, straight after the
//! call that started the work, and whose next probe would fall outside the budget it allowed,
//! still has to see the loop converge, and a loop that expires against the transient leaves
//! everything the model states over the state it converges on — attaching the connector to a
//! compute resource, `UpdateNetworkConnector`, `DeleteNetworkConnector` — unreachable.
//!
//! The rows span what the rule generalises over: WHICH call starts the work (a connector create,
//! a connector update, and the create of a runtime and of a runtime version in this service's
//! other resource family), WHICH operation reports the record afterwards (`GetNetworkConnector`
//! in each `Identifier` form, `ListNetworkConnectors`, `ListNetworkConnectorVersions`, the
//! runtime family's own reads), HOW MANY probes the client's loop pays for, and WHICH
//! configuration the connector was created with.
//!
//! The other end of the same rule is the sibling suites': that a record which still owes the
//! work reports the transient to every operation and refuses the mutations the model states over
//! a connector that is not `ACTIVE`
//! ([`crate::pending_window_outlives_the_calls_that_follow`],
//! [`crate::provisioning_window_is_open_to_the_next_call`],
//! [`crate::lifecycle_convergence`]), and that the one window this clock holds open in the wall
//! clock — a deletion in flight, whose repeat delete "succeeds without error" only while the
//! record is still there — stays open across the calls a client sends next.
//!
//! Nothing here sleeps, waits for a span or asserts on the wall clock: every row makes its
//! report straight after the call it is about, and a row that converges does so on the probe
//! that finds it.

use serde_json::{json, Value};

use crate::network_connector_lifecycle::{
    asked_configuration, assert_status, at, call, create, delete, emulator, get, list,
    list_versions, minimal_create, report_answer, state_pointer, text, update, vpc_egress, Answer,
    Created, EVERY_REPORT, OPERATOR_ROLE,
};

/// The URI prefix the customer-managed runtime family is bound under (`CreateRuntime` is
/// `POST /2026-10-01/runtimes`).
const RUNTIME_PREFIX: &str = "/2026-10-01/runtimes";

/// Assert the value `answer` reports at `pointer` is `expected`, naming `what`.
fn assert_reports(case: &str, what: &str, answer: &Answer, pointer: &str, expected: &str) {
    assert_eq!(
        text(&answer.body, pointer),
        expected,
        "case {case:?}: {what} must report {pointer} as {expected:?}, got {} with {:?}",
        answer.status,
        answer.body
    );
}

/// RULE: the create's own `202` carries `PENDING`, and the FIRST `GetNetworkConnector` that
/// follows it — one call, with nothing waited for — reports the connector `ACTIVE`.
///
/// The rows differ in which `Identifier` form that read addresses the connector in (`Name`, the
/// service-assigned `Id` and the `Arn` are all forms `NetworkConnectorIdentifier` accepts) and in
/// the configuration the create carried, since the convergence is the resource's and is no
/// property of the request's payload. The configuration members and their value sets come from
/// `NetworkConnectorVpcEgressConfiguration` (SubnetIds 1..16, SecurityGroupIds 0..16,
/// NetworkProtocol one of `IPv4` / `DualStack`, AssociatedComputeResourceTypes one of `MicroVm`
/// / `WebFunction`).
#[tokio::test]
async fn the_first_read_after_a_create_reports_the_settled_state() {
    // (the row, how the read addresses the connector, the configuration the create carried)
    let rows: [(&str, &str, Value); 4] = [
        (
            "read by name, one subnet",
            "name",
            vpc_egress(&["subnet-0123456789abcdef0"], &[], None, None),
        ),
        (
            "read by id, two subnets and two security groups",
            "id",
            vpc_egress(
                &["subnet-0123456789abcdef0", "subnet-00112233445566778"],
                &["sg-0123456789abcdef0", "sg-0fedcba9876543210"],
                None,
                None,
            ),
        ),
        (
            "read by arn, the dual-stack protocol and the web-function compute type",
            "arn",
            vpc_egress(
                &["subnet-00112233445566778"],
                &["sg-0123456789abcdef0"],
                Some("DualStack"),
                Some("WebFunction"),
            ),
        ),
        (
            "read by name, the IPv4 protocol and the micro-VM compute type",
            "name",
            vpc_egress(
                &["subnet-0fedcba9876543210"],
                &[],
                Some("IPv4"),
                Some("MicroVm"),
            ),
        ),
    ];

    for (case, form, configuration) in rows {
        let router = emulator();
        let name = "first_read";
        let created = create(
            &router,
            json!({
                "Name": name,
                "Configuration": configuration,
                "OperatorRole": OPERATOR_ROLE,
            }),
        )
        .await;
        assert_status(case, "the create", &created, 202);
        assert_reports(case, "the create's own answer", &created, "/State", "PENDING");
        let id = text(&created.body, "/Id");
        let arn = text(&created.body, "/Arn");
        let identifier = match form {
            "name" => name.to_string(),
            "id" => id.clone(),
            _ => arn.clone(),
        };

        // The one read the poll the documentation prescribes takes first. Nothing is waited
        // for and nothing is arranged: the provisioning is owed from the create onwards.
        let first = get(&router, &identifier).await;
        assert_status(case, "the first read after the create", &first, 200);
        assert_reports(case, "the first read after the create", &first, "/State", "ACTIVE");
        // The state the connector reached is still explained by the creation that provisioned
        // it, and the read reports the connector the create minted.
        assert_reports(
            case,
            "the first read after the create",
            &first,
            "/StateReason",
            "Initial creation",
        );
        assert_eq!(
            at(&first.body, "/Id"),
            json!(id),
            "case {case:?}: the first read reports the connector the create minted, got {:?}",
            at(&first.body, "/Id")
        );
        assert_eq!(
            at(&first.body, "/Configuration"),
            at(&created.body, "/Configuration"),
            "case {case:?}: the first read reports the configuration the create stored, got {:?}",
            at(&first.body, "/Configuration")
        );

        // The version the create minted provisioned with it, so the version listing reports it
        // settled too.
        let versions = list_versions(&router, &identifier, "").await;
        assert_status(case, "the version listing", &versions, 200);
        assert_eq!(
            at(&versions.body, "/NetworkConnectorVersions/0/State"),
            json!("ACTIVE"),
            "case {case:?}: the version the create minted is settled too, got {:?}",
            at(&versions.body, "/NetworkConnectorVersions/0/State")
        );
    }
}

/// RULE, stated of the loop the documentation prescribes: a client's poll converges however few
/// probes its budget pays for, the one-probe loop included — a client that probes once straight
/// after the create and whose next probe would fall outside the budget it allowed.
///
/// The rows differ in how many probes the client's loop takes; no row waits between two probes,
/// so no row is decided by how fast the host runs, and the shortest row is the loop that gets
/// exactly ONE look.
#[tokio::test]
async fn a_poll_that_pays_for_one_probe_still_converges() {
    for probes in [1_u32, 2, 3] {
        let case = format!("a client's loop that pays for {probes} probe(s)");
        let router = emulator();
        let name = "one_probe";
        let created = create(&router, minimal_create(name)).await;
        assert_status(&case, "the create", &created, 202);
        assert_reports(&case, "the create's own answer", &created, "/State", "PENDING");

        let mut last = None;
        for _ in 0..probes {
            let answer = get(&router, name).await;
            if answer.status == 200 && text(&answer.body, "/State") == "ACTIVE" {
                last = Some(answer);
                break;
            }
            last = Some(answer);
        }
        let last = last.expect("a client's loop takes at least one look");
        assert_eq!(
            text(&last.body, "/State"),
            "ACTIVE",
            "case {case:?}: the documented poll must converge on State ACTIVE inside the probes \
             the client's budget pays for, last answer {} with {:?}",
            last.status,
            last.body
        );
    }
}

/// RULE applied to what the convergence is FOR: the calls the model gates on the state the work
/// reaches are served to a client that made the starting call and read once — an update ("the
/// connector must be in `ACTIVE` state to accept updates"), the read that reports that update
/// settled, and a delete ("you can delete connectors in `ACTIVE` or `FAILED` states").
///
/// The rows differ in which `Identifier` form each of those calls addresses the connector in,
/// since what they are stated over is the resource and not the reference.
#[tokio::test]
async fn the_connector_a_create_minted_is_usable_from_the_next_call_on() {
    for form in ["name", "id", "arn"] {
        let case = format!("the calls address the connector by {form}");
        let router = emulator();
        let name = "usable_at_once";
        let created = create(&router, minimal_create(name)).await;
        assert_status(&case, "the create", &created, 202);
        let identifier = match form {
            "name" => name.to_string(),
            "id" => text(&created.body, "/Id"),
            _ => text(&created.body, "/Arn"),
        };

        let accepted = update(
            &router,
            &identifier,
            json!({ "Configuration": asked_configuration() }),
        )
        .await;
        assert_status(&case, "the update of the connector just created", &accepted, 202);
        assert_reports(
            &case,
            "the update's own answer",
            &accepted,
            "/LastUpdateStatus",
            "InProgress",
        );

        // The first read after the update: its outcome is owed from the update onwards too.
        let settled = get(&router, &identifier).await;
        assert_status(&case, "the first read after the update", &settled, 200);
        assert_reports(
            &case,
            "the first read after the update",
            &settled,
            "/LastUpdateStatus",
            "Successful",
        );
        assert_eq!(
            at(
                &settled.body,
                "/Configuration/VpcEgressConfiguration/SubnetIds"
            ),
            json!(["subnet-0fedcba9876543210"]),
            "case {case:?}: the accepted update is what the settled connector reports, got {:?}",
            at(
                &settled.body,
                "/Configuration/VpcEgressConfiguration/SubnetIds"
            )
        );

        let deleted = delete(&router, &identifier).await;
        assert_status(&case, "the delete of the connector just updated", &deleted, 202);
        assert_reports(&case, "the delete's own answer", &deleted, "/State", "DELETING");
    }
}

/// RULE for what the catalog and the version listing report of an update whose outcome is owed
/// from the update itself: the first report each of them gives after that update carries the
/// version it appended, settled — "each configuration update creates a new immutable version".
#[tokio::test]
async fn the_first_listing_after_an_update_reports_the_version_it_appended() {
    let router = emulator();
    let name = "listed_after_update";
    let created = create(&router, minimal_create(name)).await;
    assert_status("the update's listings", "the create", &created, 202);
    let accepted = update(
        &router,
        name,
        json!({ "Configuration": asked_configuration() }),
    )
    .await;
    assert_status("the update's listings", "the update", &accepted, 202);

    let catalog = list(&router, "").await;
    assert_status("the update's listings", "the catalog", &catalog, 200);
    assert_eq!(
        at(&catalog.body, "/NetworkConnectors/0/LatestVersion"),
        json!(2),
        "the first catalog after the update reports the version it appended, got {:?}",
        at(&catalog.body, "/NetworkConnectors/0/LatestVersion")
    );
    let versions = list_versions(&router, name, "").await;
    assert_status("the update's listings", "the version listing", &versions, 200);
    assert_eq!(
        at(&versions.body, "/NetworkConnectorVersions/1/State"),
        json!("ACTIVE"),
        "the first version listing after the update reports that version settled, got {:?}",
        at(&versions.body, "/NetworkConnectorVersions/1/State")
    );
}

/// RULE generalised over every operation that reports a connector: the FIRST report taken after
/// the create carries the state the provisioning reached, whichever operation that report is
/// taken through.
///
/// The rows are the shared harness's `EVERY_REPORT` — `GetNetworkConnector` in each `Identifier`
/// form the model admits (`Name`, `Id`, the unqualified ARN and the version-qualified one),
/// `ListNetworkConnectors` and `ListNetworkConnectorVersions` — so no report path can be
/// special-cased. The sibling suite [`crate::lifecycle_convergence`] states the same over a due
/// instant it arranges; what this row set adds is that NOTHING is arranged: the report is simply
/// the next call after the create.
#[tokio::test]
async fn the_first_report_after_the_create_carries_the_provisioned_state() {
    for report in EVERY_REPORT {
        let case = format!("the provisioning reported through {report:?}");
        let router = emulator();
        let name = "first_report";
        let created = create(&router, minimal_create(name)).await;
        assert_status(&case, "the create", &created, 202);
        let connector = Created {
            name: name.to_string(),
            id: text(&created.body, "/Id"),
            arn: text(&created.body, "/Arn"),
        };

        let first = report_answer(&router, report, &connector).await;
        assert_status(&case, "the first report after the create", &first, 200);
        let pointer = state_pointer(report);
        assert_eq!(
            text(&first.body, pointer),
            "ACTIVE",
            "case {case:?}: the first report after the create must carry {pointer} as ACTIVE, got \
             {} with {:?}",
            first.status,
            first.body
        );
    }
}

/// RULE applied to this service's OTHER resource family, which provisions under the same clock:
/// a runtime version is minted `CREATING` (`RuntimeVersionState$CREATING` is "being created")
/// and a runtime alias `CREATING` ("not yet available for use"), each in the create's own
/// answer, and the first read of each afterwards reports `ACTIVE`.
///
/// The rows are the two resources that family mints asynchronously, so the rule is not one the
/// connector handlers hold alone. (`CreateRuntime` is not a row: `RuntimeState` declares no
/// state for a runtime being created, so that create owes the clock nothing.)
#[tokio::test]
async fn the_first_read_after_a_runtime_child_create_reports_the_settled_state() {
    let router = emulator();
    let runtime = "settled.runtime";
    let created = call(
        &router,
        "POST",
        RUNTIME_PREFIX,
        Some(json!({ "Name": runtime })),
    )
    .await;
    assert_status("the runtime the children hang under", "CreateRuntime", &created, 202);

    // (the row, the create's URI, its request, the status it answers, the read's URI)
    let rows: [(&str, String, Value, u16, String); 2] = [
        (
            "a runtime version",
            format!("{RUNTIME_PREFIX}/{runtime}/versions"),
            json!({ "Name": "v1", "ImageUri": "registry/image:v1" }),
            201,
            format!("{RUNTIME_PREFIX}/{runtime}/versions/v1"),
        ),
        (
            "a runtime alias",
            format!("{RUNTIME_PREFIX}/{runtime}/aliases"),
            json!({ "Name": "live", "RuntimeVersion": "v1" }),
            201,
            format!("{RUNTIME_PREFIX}/{runtime}/aliases/live"),
        ),
    ];

    for (case, uri, request, status, read_uri) in rows {
        let created = call(&router, "POST", &uri, Some(request)).await;
        assert_status(case, "the create", &created, status);
        assert_reports(case, "the create's own answer", &created, "/State", "CREATING");
        let first = call(&router, "GET", &read_uri, None).await;
        assert_status(case, "the first read after the create", &first, 200);
        assert_reports(
            case,
            "the first read after the create",
            &first,
            "/State",
            "ACTIVE",
        );
    }
}
