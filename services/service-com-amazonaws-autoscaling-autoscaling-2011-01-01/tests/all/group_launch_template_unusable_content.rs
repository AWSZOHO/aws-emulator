// SPDX-License-Identifier: CC0-1.0

//! The launch-template CONTENT a group may not be configured against: a version naming the
//! Dedicated Host its launches go on.
//!
//! THE RULE: Amazon EC2 stores a launch-template version whatever it says, and a launch made
//! against that service directly honours it — but a group launches through Amazon EC2 Auto
//! Scaling, which places the group's capacity itself across the Availability Zones the group is
//! configured for. A version naming a Dedicated Host ("the ID of the Dedicated Host for the
//! instance",
//! `smithy_query(query="doc",shape="LaunchTemplatePlacementRequest",member="HostId")`) pins
//! every launch to one host the caller allocated, which is not a placement this service makes on
//! a caller's behalf — so a group pointed at such a version is refused at the API boundary, on
//! the create AND on the update, rather than being left bound to parameters every scale-out
//! would fail on.
//!
//! The rows differ along whether the tenancy beside the host id is stated at all and along the
//! host id's own form, and each is driven through BOTH operations that write a group's launch
//! source. The table carries a version the service must ACCEPT — the same parameters without a
//! host — so no row can pass by refusing everything, and every refused row reads the account
//! back: the create left no group and the update left the group on the version it already had.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;
use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{
    borrowed, p, query, seed_subnets, tag_value, tag_values, xml_unescape, SEEDED_IMAGE_ID,
    SEEDED_INSTANCE_TYPE,
};

/// The wire code a refusal of a template whose CONTENT this service cannot use carries: the
/// service's own parameter code, the one a version declaring an interface without a device index
/// is answered.
const INVALID_QUERY_PARAMETER: &str = "InvalidQueryParameter";

/// One emulator with Auto Scaling and Amazon EC2 on ONE engine: the launch templates a group is
/// configured against are Amazon EC2's own records.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Put one launch template carrying `data` in the account's own Amazon EC2 store, through that
/// service's own writer — the content a row is about is the stored version's, so it is written
/// where the version lives.
fn seed_template(
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    data: ec2_service::ops::types::RequestLaunchTemplateData,
) {
    let state = ec2::service_state(&**engine).expect("the EC2 store is mounted on this engine");
    let mut store = state.lock();
    store.insert_launch_template(ec2::LaunchTemplateSpec {
        name: name.to_string(),
        created_by: engine::emulator_arn("iam", "", "root"),
        create_time: std::time::SystemTime::now(),
        tags: Vec::new(),
        operator: None,
        version_description: None,
        data,
    });
}

/// The launch parameters of a version a group CAN be configured against: the image every suite
/// here starts from and the instance type its launches are made as.
fn usable_data() -> ec2_service::ops::types::RequestLaunchTemplateData {
    ec2_service::ops::types::RequestLaunchTemplateData {
        image_id: Some(SEEDED_IMAGE_ID.to_string()),
        instance_type: Some(SEEDED_INSTANCE_TYPE.to_string()),
        ..Default::default()
    }
}

/// The same parameters with a `Placement` that names `host_id` and, where a row states one, the
/// tenancy beside it.
fn placed_on_a_host(
    host_id: &str,
    tenancy: Option<&str>,
) -> ec2_service::ops::types::RequestLaunchTemplateData {
    ec2_service::ops::types::RequestLaunchTemplateData {
        placement: Some(ec2_service::ops::types::LaunchTemplatePlacementRequest {
            host_id: Some(host_id.to_string()),
            tenancy: tenancy.map(str::to_string),
            ..Default::default()
        }),
        ..usable_data()
    }
}

/// The wire code and the unescaped message of one refusal.
fn refusal(body: &str) -> (String, String) {
    (
        tag_value(body, "Code"),
        xml_unescape(&tag_value(body, "Message")),
    )
}

/// The launch template name the group reports, or `""` when it reports none.
async fn reported_template(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups for {name} expected HTTP 200, got {status} with {body:?}"
    );
    tag_value(&body, "LaunchTemplateName")
}

/// The names of every group the account holds.
async fn group_names(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = query(router, "DescribeAutoScalingGroups", &[]).await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups expected HTTP 200, got {status} with {body:?}"
    );
    tag_values(&body, "AutoScalingGroupName")
}

/// The sentence a group pointed at a version naming a Dedicated Host is refused with: fixed
/// text, carrying nothing of the request. Written out here rather than read from a constant of
/// the crate under test.
const HOST_ID_MESSAGE: &str = "Incompatible launch template: Tenancy host ID is not supported \
                               for Auto Scaling.";

/// One row of the table: the launch parameters the version carries, and whether a group pointed
/// at it is refused.
struct Row {
    case: &'static str,
    /// The `Placement` the version states, as `(host id, tenancy)`, or `None` for a version that
    /// states no placement at all.
    host: Option<(&'static str, Option<&'static str>)>,
    refused: bool,
}

/// The rows, shared by the create and the update: the rule is about the VERSION's content, so
/// the two writers of a group's launch source answer it identically.
const ROWS: &[Row] = &[
    Row {
        case: "a version that names no host",
        host: None,
        refused: false,
    },
    Row {
        case: "a host id with tenancy host",
        host: Some(("h-0123456789abcdef0", Some("host"))),
        refused: true,
    },
    Row {
        case: "a host id with no tenancy stated",
        host: Some(("h-0123456789abcdef0", None)),
        refused: true,
    },
    Row {
        case: "a host id of the legacy short form",
        host: Some(("h-12345678", Some("host"))),
        refused: true,
    },
];

/// The launch parameters one row's template is stored with.
fn row_data(row: &Row) -> ec2_service::ops::types::RequestLaunchTemplateData {
    match row.host {
        Some((host_id, tenancy)) => placed_on_a_host(host_id, tenancy),
        None => usable_data(),
    }
}

/// A CREATE pointed at a version naming a Dedicated Host is refused and leaves no group behind.
#[tokio::test]
async fn a_create_on_a_host_placed_launch_template_is_refused() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (router, engine) = emulator();
        let subnet = seed_subnets(&engine, 1)
            .first()
            .expect("one seeded subnet")
            .clone();
        let template = format!("lt-host-create-{index}");
        seed_template(&engine, &template, row_data(row));

        let name = format!("asg-host-create-{index}");
        let params = vec![
            p("AutoScalingGroupName", name.clone()),
            p("LaunchTemplate.LaunchTemplateName", template.clone()),
            p("MinSize", "0"),
            p("MaxSize", "1"),
            p("DesiredCapacity", "0"),
            p("VPCZoneIdentifier", subnet.id.clone()),
        ];
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;

        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body:?}"
            );
            assert_eq!(
                refusal(&body),
                (
                    INVALID_QUERY_PARAMETER.to_string(),
                    HOST_ID_MESSAGE.to_string()
                ),
                "case {case:?}: expected the incompatible-template refusal, got {body}"
            );
            assert!(
                group_names(&router).await.is_empty(),
                "case {case:?}: a refused create leaves no group behind"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: the create must be served, got {status} with {body:?}"
        );
        assert_eq!(
            group_names(&router).await,
            vec![name.clone()],
            "case {case:?}: the served create leaves the group behind"
        );
    }
}

/// An UPDATE onto such a version is refused and leaves the group on the version it already had.
#[tokio::test]
async fn an_update_onto_a_host_placed_launch_template_is_refused() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (router, engine) = emulator();
        let subnet = seed_subnets(&engine, 1)
            .first()
            .expect("one seeded subnet")
            .clone();
        let held = format!("lt-host-held-{index}");
        let replacement = format!("lt-host-update-{index}");
        seed_template(&engine, &held, usable_data());
        seed_template(&engine, &replacement, row_data(row));

        let name = format!("asg-host-update-{index}");
        let params = vec![
            p("AutoScalingGroupName", name.clone()),
            p("LaunchTemplate.LaunchTemplateName", held.clone()),
            p("MinSize", "0"),
            p("MaxSize", "1"),
            p("DesiredCapacity", "0"),
            p("VPCZoneIdentifier", subnet.id.clone()),
        ];
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the group must be created on a usable version, got {status}: {body}"
        );

        let (status, body) = query(
            &router,
            "UpdateAutoScalingGroup",
            &[
                ("AutoScalingGroupName", name.as_str()),
                ("LaunchTemplate.LaunchTemplateName", replacement.as_str()),
            ],
        )
        .await;

        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body:?}"
            );
            assert_eq!(
                refusal(&body),
                (
                    INVALID_QUERY_PARAMETER.to_string(),
                    HOST_ID_MESSAGE.to_string()
                ),
                "case {case:?}: expected the incompatible-template refusal, got {body}"
            );
            assert_eq!(
                reported_template(&router, &name).await,
                held,
                "case {case:?}: a refused update leaves the group on the version it had"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: the update must be served, got {status} with {body:?}"
        );
        assert_eq!(
            reported_template(&router, &name).await,
            replacement,
            "case {case:?}: the served update leaves the group on the new version"
        );
    }
}
