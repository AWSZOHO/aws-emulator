// SPDX-License-Identifier: CC0-1.0

//! What a refresh a caller STOPPED explains itself with, and the launch template its desired
//! configuration names.
//!
//! THE RULES:
//!
//! * `InstanceRefresh$StatusReason` is "the explanation for the specific status assigned to
//!   this operation" (`smithy_query(query="doc",shape="InstanceRefresh",member="StatusReason")`)
//!   and `RollbackDetails$RollbackReason` is "the reason for this instance refresh rollback"
//!   (`smithy_query(query="doc",shape="RollbackDetails",member="RollbackReason")`), so a
//!   refresh a caller cancelled and a refresh a caller rolled back each report the
//!   service-authored sentence for that class — fixed text naming nothing of the request,
//!   because `CancelInstanceRefresh` and `RollbackInstanceRefresh` are the only things that
//!   stop one.
//! * A launch-template specification this service STORES names its template both ways:
//!   "conditional: you must specify either a `LaunchTemplateId` or a `LaunchTemplateName`"
//!   (`smithy_query(query="shape",shape="LaunchTemplateSpecification")`), so a request states
//!   one of them and the service resolves the other against the account's own launch-template
//!   store — which is why a read of the refresh reports both, whichever half the request
//!   stated, exactly as a read of a group reports both.
//!
//! The rows span what the rules generalise over: which of the two halves of the template's
//! identity the request stated, and which call stopped the refresh.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, create_launch_template, element_body, emulator, p, query, tag_value, tag_values,
    xml_unescape,
};

/// The zone every group here places its instances in.
const ZONE: (&str, &str) = ("AvailabilityZones.member.1", "us-west-2a");

/// The sentence a refresh a CALLER cancelled explains its status with, written out here rather
/// than taken from the crate's own constant — a test re-using the implementation's literal
/// would assert nothing.
const CANCELLED_REASON: &str = "Cancelled due to user request.";

/// The sentence the rollback of a refresh a CALLER rolled back reports as its reason.
const ROLLBACK_REASON: &str = "Rollback triggered due to user request.";

/// How long a row waits for the instance the group owes before calling it a failure. A
/// BACKSTOP, not a wait: the loop looks AGAIN until the group reports it.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// Which half of the launch template's identity the request states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Identity {
    /// `DesiredConfiguration.LaunchTemplate.LaunchTemplateName`.
    Name,
    /// `DesiredConfiguration.LaunchTemplate.LaunchTemplateId`.
    Id,
}

/// Which call stops the refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// `CancelInstanceRefresh`, which the refresh explains through `StatusReason`.
    Cancel,
    /// `RollbackInstanceRefresh`, which the refresh explains through
    /// `RollbackDetails$RollbackReason`.
    Rollback,
}

/// Create one group holding `capacity` instances, launching from `template` at `version` —
/// a PINNED version, which is what a group a refresh of it can be rolled back must carry.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    template: &str,
    version: &str,
    capacity: i32,
) {
    let params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", template),
        p("LaunchTemplate.Version", version),
        p("MinSize", "0"),
        p("MaxSize", "2"),
        p("DesiredCapacity", capacity.to_string()),
        p(ZONE.0, ZONE.1),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
    );
}

/// Look at the group until it reports `wanted` instances, every one of them `InService`, or a
/// generous deadline passes.
async fn settled_instances(router: &MultiServiceRouter, case: &str, name: &str, wanted: usize) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
        );
        let states = tag_values(&body, "LifecycleState");
        if states.len() == wanted && states.iter().all(|state| state == "InService") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} instance(s) in service, got {states:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Start one refresh of `name` whose desired configuration names `template` by `identity` at
/// `version`, and answer the id the service tracks it by.
async fn start_refresh(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    identity: Identity,
    template_name: &str,
    template_id: &str,
    version: &str,
) -> String {
    let stated = match identity {
        Identity::Name => p(
            "DesiredConfiguration.LaunchTemplate.LaunchTemplateName",
            template_name,
        ),
        Identity::Id => p(
            "DesiredConfiguration.LaunchTemplate.LaunchTemplateId",
            template_id,
        ),
    };
    let params = vec![
        p("AutoScalingGroupName", name),
        stated,
        p("DesiredConfiguration.LaunchTemplate.Version", version),
    ];
    let (status, body) = query(router, "StartInstanceRefresh", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh expected 200, got {status}: {body}"
    );
    let id = tag_value(&body, "InstanceRefreshId");
    assert!(
        !id.is_empty(),
        "case {case:?}: a started refresh carries its id, got {body}"
    );
    id
}

/// The body of the newest refresh `DescribeInstanceRefreshes` reports for `name`.
async fn newest_refresh(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceRefreshes expected 200, got {status}: {body}"
    );
    body
}

/// RULE: a refresh's desired configuration reports the launch template by BOTH halves of its
/// identity, whichever half the request stated.
#[tokio::test]
async fn a_refresh_reports_the_desired_template_by_both_halves_of_its_identity() {
    let rows: [(&str, Identity); 2] = [
        ("the desired template stated by name", Identity::Name),
        ("the desired template stated by id", Identity::Id),
    ];

    for (index, (case, identity)) in rows.into_iter().enumerate() {
        let (router, _engine) = emulator();
        let group_template = format!("lt-refresh-group-{index}");
        let desired_template = format!("lt-refresh-desired-{index}");
        let (_, group_version) = create_launch_template(&router, &group_template).await;
        let (desired_id, desired_version) =
            create_launch_template(&router, &desired_template).await;

        let name = format!("asg-refresh-desired-{index}");
        create_group(&router, case, &name, &group_template, &group_version, 1).await;
        settled_instances(&router, case, &name, 1).await;
        start_refresh(
            &router,
            case,
            &name,
            identity,
            &desired_template,
            &desired_id,
            &desired_version,
        )
        .await;

        let body = newest_refresh(&router, case, &name).await;
        let desired = element_body(&body, "DesiredConfiguration").unwrap_or_else(|| {
            panic!("case {case:?}: the refresh must report the desired configuration, got {body}")
        });
        let reported = (
            tag_value(desired, "LaunchTemplateId"),
            tag_value(desired, "LaunchTemplateName"),
            tag_value(desired, "Version"),
        );
        assert_eq!(
            reported,
            (
                desired_id.clone(),
                desired_template.clone(),
                desired_version.clone()
            ),
            "case {case:?}: expected the desired configuration to name the template by id, by \
             name and by version, got {reported:?}"
        );
    }
}

/// RULE: a refresh a caller STOPPED reports the service-authored sentence for the way it was
/// stopped.
#[tokio::test]
async fn a_stopped_refresh_reports_why_a_caller_stopped_it() {
    // (case, the call that stops the refresh, the member it is explained through, the sentence)
    let rows: [(&str, Stop, &str, &str); 2] = [
        (
            "a refresh a caller cancelled",
            Stop::Cancel,
            "StatusReason",
            CANCELLED_REASON,
        ),
        (
            "a refresh a caller rolled back",
            Stop::Rollback,
            "RollbackReason",
            ROLLBACK_REASON,
        ),
    ];

    for (index, (case, stop, member, sentence)) in rows.into_iter().enumerate() {
        let (router, _engine) = emulator();
        let group_template = format!("lt-refresh-stop-group-{index}");
        let desired_template = format!("lt-refresh-stop-desired-{index}");
        let (_, group_version) = create_launch_template(&router, &group_template).await;
        let (desired_id, desired_version) =
            create_launch_template(&router, &desired_template).await;

        let name = format!("asg-refresh-stop-{index}");
        create_group(&router, case, &name, &group_template, &group_version, 1).await;
        settled_instances(&router, case, &name, 1).await;
        let started = start_refresh(
            &router,
            case,
            &name,
            Identity::Name,
            &desired_template,
            &desired_id,
            &desired_version,
        )
        .await;

        let action = match stop {
            Stop::Cancel => "CancelInstanceRefresh",
            Stop::Rollback => "RollbackInstanceRefresh",
        };
        let (status, body) = query(&router, action, &[("AutoScalingGroupName", name.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {action} expected 200, got {status}: {body}"
        );
        assert_eq!(
            tag_value(&body, "InstanceRefreshId"),
            started,
            "case {case:?}: {action} must answer the refresh it acted on, got {body}"
        );

        let body = newest_refresh(&router, case, &name).await;
        let explained = xml_unescape(&tag_value(&body, member));
        assert_eq!(
            explained, sentence,
            "case {case:?}: expected {member} to be {sentence:?}, got {explained:?}"
        );
        // The sentence is the service's own: it quotes nothing of the request.
        assert!(
            !explained.contains(name.as_str()) && !explained.contains(started.as_str()),
            "case {case:?}: expected {member} to name nothing of the request, got {explained:?}"
        );
    }
}
