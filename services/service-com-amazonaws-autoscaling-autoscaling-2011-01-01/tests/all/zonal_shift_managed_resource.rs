// SPDX-License-Identifier: CC0-1.0

//! An Auto Scaling group with zonal shift enabled, as the service that REPORTS managed
//! resources sees it: Amazon EC2 Auto Scaling over awsQuery, Amazon EC2 over ec2Query and ARC
//! Zonal Shift over restJson1, all served by ONE router over ONE engine — so what is asserted
//! is what a client holding all three SDKs sees.
//!
//! RULE: Amazon Application Recovery Controller models no operation that registers a managed
//! resource — a resource becomes one through the service that OWNS it — so a group whose
//! `AvailabilityZoneImpairmentPolicy` states `ZonalShiftEnabled` true ("If `true`, enable
//! zonal shift for your Auto Scaling group",
//! `smithy_query(query="doc",shape="AvailabilityZoneImpairmentPolicy",member="ZonalShiftEnabled")`)
//! is one of the resources ARC manages: `GetManagedResource` on the group's ARN answers 200
//! with that ARN, the group's name, one `appliedWeights` entry per Availability Zone the group
//! is deployed in and no zonal shift in progress, and `ListManagedResources` lists the ARN.
//! The policy turned off, or the group deleted, takes the registration away again — after
//! which the read is refused without disclosing whether anything exists.
//!
//! The rows differ along what the rule generalises over: HOW the group states its placement
//! (by subnet, by zone name, by zone ID — the three spellings a create accepts), and how MANY
//! Availability Zones it spans. The zones asserted on are the Availability Zone IDs the GROUP
//! itself reports (`AutoScalingGroup$AvailabilityZoneIds`), never a value this suite made up:
//! ARC names a zone by its ID ("The Availability Zone (for example, `use1-az1`)",
//! `StartZonalShiftRequest$awayFrom`), and the pairing of a zone's name with its ID is Amazon
//! EC2's.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_arczonalshift_percdataplane as arc_service;

use crate::support::{
    borrowed, create_launch_template, element_or_absent, form_encode, named_list, p, query,
    seed_subnets, tag_value, SeededSubnet, REGION,
};

/// The launch template every group of this suite launches from.
const TEMPLATE: &str = "lt-zonal-shift";

/// The sentence ARC refuses a call about a resource it holds no record of with, read from the
/// service that words it rather than written out here.
const TARGET_UNAVAILABLE: &str = arc_service::state::TARGET_UNAVAILABLE_MESSAGE;

/// One emulator carrying Amazon EC2 Auto Scaling, Amazon EC2, Elastic Load Balancing v2 and
/// ARC Zonal Shift over ONE shared engine, as the production router mounts them.
fn emulator_with_arc() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (mut router, engine) = crate::support::emulator();
    router.register_service(arc_service::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// One restJson1 call to ARC Zonal Shift, answered with its status and parsed body.
async fn arc(router: &MultiServiceRouter, method: &str, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("arc-zonal-shift.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/arc-zonal-shift\
                 /aws4_request, SignedHeaders=host, Signature=abc"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// `GetManagedResource` for one resource identifier. The identifier is one path LABEL, so
/// every byte of the ARN that a URI does not convey literally is escaped.
async fn get_managed_resource(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    arc(
        router,
        "GET",
        &format!("/managedresources/{}", form_encode(arn)),
    )
    .await
}

/// The ARNs `ListManagedResources` reports, in the order it reports them.
async fn listed_managed_resources(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = arc(router, "GET", "/managedresources").await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListManagedResources must answer 200, got {status} {body}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: items is required, got {body}"))
        .iter()
        .map(|item| item["arn"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The Availability Zone IDs ARC reports for a managed resource: the keys of its
/// `appliedWeights`, sorted, beside the weight each carries.
fn reported_zones(case: &str, view: &Value) -> Vec<(String, f64)> {
    let mut zones: Vec<(String, f64)> = view["appliedWeights"]
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: appliedWeights is required, got {view}"))
        .iter()
        .map(|(zone, weight)| (zone.clone(), weight.as_f64().unwrap_or(f64::NAN)))
        .collect();
    zones.sort_by(|left, right| left.0.cmp(&right.0));
    zones
}

/// How a group states the Availability Zones it is deployed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// `VPCZoneIdentifier`: the subnets the group launches into, whose zones this service
    /// resolves from Amazon EC2's own store.
    Subnets,
    /// `AvailabilityZones`: the zone NAMES the group launches in.
    ZoneNames,
    /// `AvailabilityZoneIds`: the same placement stated by zone ID.
    ZoneIds,
}

/// One group the rule is asserted over.
struct Row {
    case: &'static str,
    name: &'static str,
    placement: Placement,
    /// How many Availability Zones the group spans.
    zones: usize,
}

/// The three spellings of a placement, across the zone counts a group can span.
const ROWS: &[Row] = &[
    Row {
        case: "a group placed by subnet across two zones",
        name: "asg-zonal-shift-subnets",
        placement: Placement::Subnets,
        zones: 2,
    },
    Row {
        case: "a group placed by zone name across three zones",
        name: "asg-zonal-shift-zone-names",
        placement: Placement::ZoneNames,
        zones: 3,
    },
    Row {
        case: "a group placed by zone id across one zone",
        name: "asg-zonal-shift-zone-ids",
        placement: Placement::ZoneIds,
        zones: 1,
    },
];

/// The request members that state `row`'s placement over `subnets`.
fn placement_params(row: &Row, subnets: &[SeededSubnet], zone_ids: &[String]) -> Vec<(String, String)> {
    match row.placement {
        Placement::Subnets => {
            let ids: Vec<&str> = subnets.iter().map(|subnet| subnet.id.as_str()).collect();
            vec![p("VPCZoneIdentifier", ids.join(","))]
        }
        Placement::ZoneNames => subnets
            .iter()
            .enumerate()
            .map(|(index, subnet)| {
                p(
                    &format!("AvailabilityZones.member.{}", index + 1),
                    subnet.zone.clone(),
                )
            })
            .collect(),
        Placement::ZoneIds => zone_ids
            .iter()
            .enumerate()
            .map(|(index, zone_id)| {
                p(
                    &format!("AvailabilityZoneIds.member.{}", index + 1),
                    zone_id.clone(),
                )
            })
            .collect(),
    }
}

/// The group members every row's create carries: a group that maintains no capacity, so each
/// row settles on its configuration rather than on instances coming into service.
fn group_params(name: &str) -> Vec<(String, String)> {
    vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("DesiredCapacity", "0"),
    ]
}

/// The `AvailabilityZoneImpairmentPolicy` members for one `ZonalShiftEnabled` value, with the
/// health check behaviour the enum offers for an impaired zone.
fn policy_params(enabled: bool) -> Vec<(String, String)> {
    vec![
        p(
            "AvailabilityZoneImpairmentPolicy.ZonalShiftEnabled",
            if enabled { "true" } else { "false" },
        ),
        p(
            "AvailabilityZoneImpairmentPolicy.ImpairedZoneHealthCheckBehavior",
            "IgnoreUnhealthy",
        ),
    ]
}

/// Read one group back and answer `(its ARN, the Availability Zone IDs it reports)`.
async fn described(router: &MultiServiceRouter, case: &str, name: &str) -> (String, Vec<String>) {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups must answer 200, got {status} {body}"
    );
    let arn = tag_value(&body, "AutoScalingGroupARN");
    assert!(
        !arn.is_empty(),
        "case {case:?}: the group must report its ARN, got {body}"
    );
    let zone_ids = named_list(case, &body, "AvailabilityZoneIds");
    (arn, zone_ids)
}

/// Assert ARC holds no managed resource for `arn`: the read of one is refused 403 without
/// disclosing whether anything exists.
async fn assert_not_managed(router: &MultiServiceRouter, case: &str, arn: &str, situation: &str) {
    let (status, body) = get_managed_resource(router, arn).await;
    assert_eq!(
        (status, body["Message"].as_str()),
        (403, Some(TARGET_UNAVAILABLE)),
        "case {case:?}: {situation}, got {status} {body}"
    );
    let listed = listed_managed_resources(router, case).await;
    assert!(
        !listed.contains(&arn.to_string()),
        "case {case:?}: {situation} — the ARN must leave ListManagedResources, got {listed:?}"
    );
}

/// Assert ARC reports `arn` as a managed resource named `name` across `zone_ids`.
async fn assert_managed(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    name: &str,
    zone_ids: &[String],
) {
    let (status, view) = get_managed_resource(router, arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetManagedResource must answer 200 for a group with zonal shift \
         enabled, got {status} {view}"
    );
    assert_eq!(
        (view["arn"].as_str(), view["name"].as_str()),
        (Some(arn), Some(name)),
        "case {case:?}: expected the group's own ARN and name, got {view}"
    );
    let mut expected: Vec<(String, f64)> = zone_ids
        .iter()
        .map(|zone| (zone.clone(), 1.0_f64))
        .collect();
    expected.sort_by(|left, right| left.0.cmp(&right.0));
    assert_eq!(
        reported_zones(case, &view),
        expected,
        "case {case:?}: expected weight 1 in each of {zone_ids:?}, got {view}"
    );
    assert_eq!(
        view["zonalShifts"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: a resource with no shift in progress lists none, got {view}"
    );
    let listed = listed_managed_resources(router, case).await;
    assert!(
        listed.contains(&arn.to_string()),
        "case {case:?}: expected ListManagedResources to list {arn}, got {listed:?}"
    );
}

#[tokio::test]
async fn enabling_zonal_shift_on_a_group_registers_it_as_an_arc_managed_resource() {
    for row in ROWS {
        let case = row.case;
        // One emulator per row, so each row's assertions are about its own stores.
        let (router, engine) = emulator_with_arc();
        create_launch_template(&router, TEMPLATE).await;
        let subnets = seed_subnets(&engine, row.zones);
        // The zone IDs Amazon EC2 pairs with those zones, taken from EC2's own catalog
        // through the group below rather than written out here.
        let zone_ids_of_subnets: Vec<String> = subnets
            .iter()
            .filter_map(|subnet| {
                service_com_amazonaws_ec2_amazonec2::state::zone_id_for_zone_name(&subnet.zone)
            })
            .collect();
        assert_eq!(
            zone_ids_of_subnets.len(),
            row.zones,
            "setup {case:?}: expected one zone id per seeded subnet, got {zone_ids_of_subnets:?}"
        );

        let mut params = group_params(row.name);
        params.extend(placement_params(row, &subnets, &zone_ids_of_subnets));
        params.extend(policy_params(true));
        let (status, body) =
            query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateAutoScalingGroup must answer 200, got {status} {body}"
        );

        // The group's own answer is what the registration is compared against.
        let (arn, zone_ids) = described(&router, case, row.name).await;
        assert_eq!(
            zone_ids.len(),
            row.zones,
            "case {case:?}: expected the group to report one zone id per zone, got {zone_ids:?}"
        );
        assert_managed(&router, case, &arn, row.name, &zone_ids).await;

        // The policy turned off deregisters it, and turning it back on registers it again:
        // the registration follows the state the store holds, not the call that wrote it.
        let mut disable = vec![p("AutoScalingGroupName", row.name)];
        disable.extend(policy_params(false));
        let (status, body) =
            query(&router, "UpdateAutoScalingGroup", &borrowed(&disable)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateAutoScalingGroup must answer 200, got {status} {body}"
        );
        assert_not_managed(
            &router,
            case,
            &arn,
            "the policy turned off takes the managed resource away",
        )
        .await;

        let mut enable = vec![p("AutoScalingGroupName", row.name)];
        enable.extend(policy_params(true));
        let (status, body) = query(&router, "UpdateAutoScalingGroup", &borrowed(&enable)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: re-enabling must answer 200, got {status} {body}"
        );
        assert_managed(&router, case, &arn, row.name, &zone_ids).await;

        // And the group deleted, it is a managed resource of nothing.
        let (status, body) = query(
            &router,
            "DeleteAutoScalingGroup",
            &[("AutoScalingGroupName", row.name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteAutoScalingGroup must answer 200, got {status} {body}"
        );
        assert_not_managed(
            &router,
            case,
            &arn,
            "a deleted group is no managed resource",
        )
        .await;
    }
}

#[tokio::test]
async fn a_group_whose_policy_does_not_enable_zonal_shift_is_no_managed_resource() {
    // The rows differ in WHAT the group states about the policy: nothing at all, the policy
    // with the member left out, and the policy stating false — none of which enables zonal
    // shift, so none of them makes the group a managed resource.
    struct PolicyRow {
        case: &'static str,
        name: &'static str,
        /// The `AvailabilityZoneImpairmentPolicy` members the create carries.
        policy: Vec<(String, String)>,
    }
    let rows: Vec<PolicyRow> = vec![
        PolicyRow {
            case: "no policy at all",
            name: "asg-no-policy",
            policy: Vec::new(),
        },
        PolicyRow {
            case: "a policy that leaves ZonalShiftEnabled out",
            name: "asg-policy-without-the-member",
            policy: vec![p(
                "AvailabilityZoneImpairmentPolicy.ImpairedZoneHealthCheckBehavior",
                "ReplaceUnhealthy",
            )],
        },
        PolicyRow {
            case: "a policy stating false",
            name: "asg-policy-false",
            policy: policy_params(false),
        },
    ];

    let (router, engine) = emulator_with_arc();
    create_launch_template(&router, TEMPLATE).await;
    let subnets = seed_subnets(&engine, 2);
    let subnet_ids: Vec<&str> = subnets.iter().map(|subnet| subnet.id.as_str()).collect();
    let mut arns: Vec<(&str, String)> = Vec::new();

    for row in &rows {
        let case = row.case;
        let mut params = group_params(row.name);
        params.push(p("VPCZoneIdentifier", subnet_ids.join(",")));
        params.extend(row.policy.iter().cloned());
        let (status, body) =
            query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateAutoScalingGroup must answer 200, got {status} {body}"
        );
        let (arn, _) = described(&router, case, row.name).await;
        arns.push((case, arn.clone()));
        assert_not_managed(
            &router,
            case,
            &arn,
            "a group that does not enable zonal shift is not a managed resource",
        )
        .await;
    }

    // None of the three published an entry between them: the listing names no group of this
    // account, whatever resources ARC manages besides.
    let listed = listed_managed_resources(&router, "no group enables zonal shift").await;
    for (case, arn) in &arns {
        assert!(
            !listed.contains(arn),
            "case {case:?}: expected ListManagedResources not to name {arn}, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn the_registration_follows_the_zones_the_group_spans() {
    // An update that moves the group to other Availability Zones moves the zones ARC reports
    // for it: the registration is derived from the group's own placement rather than
    // accumulated. The rows are the placements the group is updated to, differing in count and
    // in identity.
    let case = "a group moved between zone sets";
    let (router, engine) = emulator_with_arc();
    create_launch_template(&router, TEMPLATE).await;
    let subnets = seed_subnets(&engine, 3);

    let mut params = group_params("asg-zonal-shift-moves");
    params.push(p("VPCZoneIdentifier", subnets[0].id.clone()));
    params.extend(policy_params(true));
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup must answer 200, got {status} {body}"
    );
    let (arn, zone_ids) = described(&router, case, "asg-zonal-shift-moves").await;
    assert_managed(&router, case, &arn, "asg-zonal-shift-moves", &zone_ids).await;

    let moves: &[(&str, &[usize])] = &[
        ("all three subnets", &[0, 1, 2]),
        ("two other subnets", &[1, 2]),
        ("one subnet again", &[2]),
    ];
    for (change, indexes) in moves {
        let ids: Vec<String> = indexes
            .iter()
            .map(|index| subnets[*index].id.clone())
            .collect();
        let params = vec![
            p("AutoScalingGroupName", "asg-zonal-shift-moves"),
            p("VPCZoneIdentifier", ids.join(",")),
        ];
        let (status, body) =
            query(&router, "UpdateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}, {change}: UpdateAutoScalingGroup must answer 200, got {status} \
             {body}"
        );
        let (_, zone_ids) = described(&router, case, "asg-zonal-shift-moves").await;
        assert_eq!(
            zone_ids.len(),
            indexes.len(),
            "case {case:?}, {change}: expected one zone id per subnet, got {zone_ids:?}"
        );
        assert_managed(&router, case, &arn, "asg-zonal-shift-moves", &zone_ids).await;
    }
}

#[tokio::test]
async fn a_read_of_a_managed_group_changes_nothing_a_later_caller_sees() {
    // Every read above is a read: ARC reports the same registration however often it is asked,
    // and a group of the account that is not registered stays unregistered.
    let case = "a managed group read twice";
    let (router, engine) = emulator_with_arc();
    create_launch_template(&router, TEMPLATE).await;
    let subnets = seed_subnets(&engine, 2);
    let subnet_ids: Vec<&str> = subnets.iter().map(|subnet| subnet.id.as_str()).collect();

    let mut params = group_params("asg-zonal-shift-stable");
    params.push(p("VPCZoneIdentifier", subnet_ids.join(",")));
    params.extend(policy_params(true));
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup must answer 200, got {status} {body}"
    );
    let (arn, zone_ids) = described(&router, case, "asg-zonal-shift-stable").await;

    let (_, first) = get_managed_resource(&router, &arn).await;
    let (_, second) = get_managed_resource(&router, &arn).await;
    assert_eq!(
        first, second,
        "case {case:?}: expected two reads to report the same resource, got {first} then \
         {second}"
    );
    assert_managed(&router, case, &arn, "asg-zonal-shift-stable", &zone_ids).await;

    // The group's own read reports the policy it was created with, whatever ARC was asked.
    let (status, body) = query(
        &router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", "asg-zonal-shift-stable")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups must answer 200, got {status} {body}"
    );
    let policy = element_or_absent(&body, "AvailabilityZoneImpairmentPolicy")
        .unwrap_or_else(|| panic!("case {case:?}: the group must report its policy, got {body}"));
    assert_eq!(
        (
            tag_value(policy, "ZonalShiftEnabled"),
            tag_value(policy, "ImpairedZoneHealthCheckBehavior")
        ),
        ("true".to_string(), "IgnoreUnhealthy".to_string()),
        "case {case:?}: expected the stored policy to round trip, got {policy}"
    );
}

/// The `AvailabilityZoneImpairmentPolicy` the group `name` reports, or `None` when the read
/// does not name the member at all.
async fn described_policy(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Option<(String, String)> {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups must answer 200, got {status} {body}"
    );
    element_or_absent(&body, "AvailabilityZoneImpairmentPolicy").map(|policy| {
        (
            tag_value(policy, "ZonalShiftEnabled"),
            tag_value(policy, "ImpairedZoneHealthCheckBehavior"),
        )
    })
}

#[tokio::test]
async fn a_group_holds_an_impairment_policy_only_while_zonal_shift_is_enabled() {
    // RULE: Amazon EC2 Auto Scaling holds an Availability Zone impairment policy for a group
    // only while zonal shift is enabled for it — the policy says how the group behaves "for the
    // impaired Availability Zone in an active zonal shift" — so a request stating a policy that
    // enables nothing leaves the group with no policy at all, reported exactly as for a group
    // that never stated one.
    //
    // The rows differ along WHAT the request states about the policy and WHICH write states it:
    // the create, and the update that follows it.
    struct Row {
        case: &'static str,
        name: &'static str,
        /// What the create states for the policy.
        created: Vec<(String, String)>,
        /// What the create's read must report.
        after_create: Option<(String, String)>,
        /// What the update states for the policy.
        updated: Vec<(String, String)>,
        /// What the update's read must report.
        after_update: Option<(String, String)>,
    }
    let enabled = Some(("true".to_string(), "IgnoreUnhealthy".to_string()));
    let rows: Vec<Row> = vec![
        Row {
            case: "enabled, then turned off",
            name: "asg-policy-enabled-then-off",
            created: policy_params(true),
            after_create: enabled.clone(),
            updated: vec![p(
                "AvailabilityZoneImpairmentPolicy.ZonalShiftEnabled",
                "false",
            )],
            after_update: None,
        },
        Row {
            case: "created off, then turned on",
            name: "asg-policy-off-then-enabled",
            created: policy_params(false),
            after_create: None,
            updated: policy_params(true),
            after_update: enabled.clone(),
        },
        Row {
            case: "only the health check behaviour, then enabled",
            name: "asg-policy-behaviour-only",
            created: vec![p(
                "AvailabilityZoneImpairmentPolicy.ImpairedZoneHealthCheckBehavior",
                "ReplaceUnhealthy",
            )],
            after_create: None,
            updated: policy_params(true),
            after_update: enabled.clone(),
        },
        Row {
            case: "no policy at all, then one enabling nothing",
            name: "asg-policy-never-stated",
            created: Vec::new(),
            after_create: None,
            updated: vec![p(
                "AvailabilityZoneImpairmentPolicy.ImpairedZoneHealthCheckBehavior",
                "IgnoreUnhealthy",
            )],
            after_update: None,
        },
    ];

    let (router, engine) = emulator_with_arc();
    create_launch_template(&router, TEMPLATE).await;
    let subnets = seed_subnets(&engine, 2);
    let subnet_ids: Vec<&str> = subnets.iter().map(|subnet| subnet.id.as_str()).collect();

    for row in &rows {
        let case = row.case;
        let mut params = group_params(row.name);
        params.push(p("VPCZoneIdentifier", subnet_ids.join(",")));
        params.extend(row.created.iter().cloned());
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateAutoScalingGroup must answer 200, got {status} {body}"
        );
        let reported = described_policy(&router, case, row.name).await;
        assert_eq!(
            reported, row.after_create,
            "case {case:?}: after the create, expected {:?}, got {reported:?}",
            row.after_create
        );

        let mut params = vec![p("AutoScalingGroupName", row.name)];
        params.extend(row.updated.iter().cloned());
        let (status, body) = query(&router, "UpdateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateAutoScalingGroup must answer 200, got {status} {body}"
        );
        let reported = described_policy(&router, case, row.name).await;
        assert_eq!(
            reported, row.after_update,
            "case {case:?}: after the update, expected {:?}, got {reported:?}",
            row.after_update
        );

        // And what ARC manages follows the same fact: the group is a managed resource exactly
        // while it holds a policy enabling zonal shift.
        let (arn, zone_ids) = described(&router, case, row.name).await;
        if row.after_update.is_some() {
            assert_managed(&router, case, &arn, row.name, &zone_ids).await;
        } else {
            assert_not_managed(
                &router,
                case,
                &arn,
                "a group holding no policy that enables zonal shift is not a managed resource",
            )
            .await;
        }
    }
}
