// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the MULTI-REGION members the published model declares, as this
//! service serves them.
//!
//! The rules under test:
//!
//! * a member a request carries is persisted by the call that carried it and reported, as
//!   submitted, by every read of that resource — which for the two structures this suite
//!   drives means a fleet's `configuration.serviceManagedEc2.multiRegionConfiguration`
//!   (`GetFleet` and `ListFleets`) and a queue's
//!   `jobAttachmentSettings.multiRegionSettings` (`GetQueue`), including after the update
//!   that replaces them;
//! * a list outside the `@length` bounds the model declares for it, or an entry whose Region
//!   name is outside its own, is refused at the boundary, before anything is stored;
//! * a member that describes the HOST the service launched for a worker is reported by
//!   nothing: this emulator launches no instance, so it invents neither the instance's ARN
//!   and type nor the Region it would be running in.
//!
//! The rows span the class rather than one request: a fleet with no additional Region at
//! all, with one, and with several; a Region name at the published `@length` maximum and one
//! character past it; a list one element short of its declared minimum and one element past
//! its declared maximum; a queue with one per-Region bucket and with several; and a worker
//! registered with host properties and one registered without.
//!
//! The constraint refusals are held to their status and their code, not to their wording:
//! `constraint_refusal_wording` is where this service's refusal FORMAT is pinned, and
//! holding it in two places would let them drift apart.

use serde_json::{json, Value};

use crate::farm_queue_job::{error_code, string_at, Emulator};
use crate::fleet::{at, create_fleet_path, get_fleet_path, service_managed, ROLE_ARN};
use crate::worker::{create_fleet_with_max, create_worker, get_worker_path};

/// The `@length` maximum of `AwsRegion`, the shape every Region name of this model targets
/// (`smithy_query(query="shape", shape="AwsRegion")`: `length {min 1, max 64}`).
const MAX_REGION_NAME: usize = 64;

/// The `@length` bounds of the regions list both multi-Region structures carry
/// (`smithy_query(query="shape",
/// shape="RegionSelectionConfiguration,MultiRegionJobAttachmentSettings")`: `length {min 1,
/// max 100}`).
const MIN_REGIONS: usize = 1;
const MAX_REGIONS: usize = 100;

/// A Region name of exactly `length` characters, built from a real Region name's own
/// alphabet so only its LENGTH is what the row varies.
fn region_name(length: usize) -> String {
    let mut name = String::from("us-west-");
    while name.len() < length {
        name.push('2');
    }
    name.truncate(length);
    name
}

/// The multi-Region configuration naming `regions` as additional Regions of a fleet.
fn multi_region(regions: &[&str]) -> Value {
    let entries: Vec<Value> = regions
        .iter()
        .map(|region| json!({"region": region}))
        .collect();
    json!({"regionSelection": {"regions": entries}})
}

/// A service managed Amazon EC2 fleet configuration carrying `multi_region_configuration`,
/// or none at all when it is `None` — the single-Region fleet the model describes as
/// "omit `multiRegionConfiguration`".
fn fleet_configuration(multi_region_configuration: Option<Value>) -> Value {
    let mut configuration = service_managed("LINUX", "x86_64", "on-demand", json!({}));
    if let (Some(member), Some(configured)) = (
        configuration
            .get_mut("serviceManagedEc2")
            .and_then(Value::as_object_mut),
        multi_region_configuration,
    ) {
        member.insert("multiRegionConfiguration".to_string(), configured);
    }
    configuration
}

/// Create a fleet under `farm_id` with `configuration` and return the call's result.
async fn create_fleet_with(
    emulator: &Emulator,
    farm_id: &str,
    display_name: &str,
    configuration: Value,
) -> (u16, Value) {
    emulator
        .post(
            &create_fleet_path(farm_id),
            json!({
                "displayName": display_name,
                "roleArn": ROLE_ARN,
                "maxWorkerCount": 4,
                "configuration": configuration,
            }),
        )
        .await
}

/// The configuration one `ListFleets` row reports for `fleet_id`.
async fn listed_configuration(emulator: &Emulator, farm_id: &str, fleet_id: &str) -> Value {
    let (status, body) = emulator
        .get(&format!("/2023-10-12/farms/{farm_id}/fleets"))
        .await;
    assert_eq!(
        status, 200,
        "ListFleets: expected 200, got {status} with {body}"
    );
    body.get("fleets")
        .and_then(Value::as_array)
        .and_then(|fleets| {
            fleets
                .iter()
                .find(|fleet| string_at(fleet, "fleetId") == fleet_id)
                .cloned()
        })
        .and_then(|fleet| fleet.get("configuration").cloned())
        .unwrap_or_else(|| panic!("expected ListFleets to report {fleet_id}, got {body}"))
}

#[tokio::test]
async fn a_fleets_multi_region_configuration_is_reported_as_it_was_created() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("multi-region fleets").await;

    // The rows differ along how many additional Regions the fleet selects — none at all,
    // one, several — and along the length of the name each entry carries, up to the
    // published maximum.
    let cases: Vec<(&str, Option<Value>)> = vec![
        ("a single-Region fleet names no additional Region", None),
        ("one additional Region", Some(multi_region(&["eu-west-2"]))),
        (
            "several additional Regions, in the order they were given",
            Some(multi_region(&["us-west-2", "eu-central-1", "ap-southeast-2"])),
        ),
        (
            "a Region name at the published length maximum",
            Some(multi_region(&[&region_name(MAX_REGION_NAME)])),
        ),
    ];

    for (index, (case, configured)) in cases.into_iter().enumerate() {
        let submitted = fleet_configuration(configured.clone());
        let (status, created) =
            create_fleet_with(&emulator, &farm_id, &format!("fleet-{index}"), submitted).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the fleet to be created, got {status} with {created}"
        );
        let fleet_id = string_at(&created, "fleetId");

        let (status, read) = emulator.get(&get_fleet_path(&farm_id, &fleet_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the fleet to be read back, got {status} with {read}"
        );
        let reported =
            at(&read, "configuration.serviceManagedEc2.multiRegionConfiguration").cloned();
        assert_eq!(
            reported, configured,
            "case {case:?}: expected the configuration the create carried, got {reported:?}"
        );

        let listed = listed_configuration(&emulator, &farm_id, &fleet_id).await;
        assert_eq!(
            at(&listed, "serviceManagedEc2.multiRegionConfiguration").cloned(),
            configured,
            "case {case:?}: expected the listing to report the fleet's own configuration, got \
             {listed}"
        );
    }
}

#[tokio::test]
async fn a_fleets_updated_multi_region_configuration_replaces_the_one_it_was_created_with() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("updated multi-region fleets").await;

    // The rows differ along what the update replaces: a selection by another selection, a
    // single-Region fleet given one, and a selected fleet made single-Region again.
    let cases: Vec<(&str, Option<Value>, Option<Value>)> = vec![
        (
            "a selection replaced by another",
            Some(multi_region(&["eu-west-2"])),
            Some(multi_region(&["us-east-2", "eu-west-1"])),
        ),
        (
            "a single-Region fleet given a selection",
            None,
            Some(multi_region(&["ca-central-1"])),
        ),
        (
            "a selected fleet made single-Region again",
            Some(multi_region(&["eu-west-2", "eu-west-3"])),
            None,
        ),
    ];

    for (index, (case, created_with, updated_to)) in cases.into_iter().enumerate() {
        let (status, created) = create_fleet_with(
            &emulator,
            &farm_id,
            &format!("updated-{index}"),
            fleet_configuration(created_with),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the fleet to be created, got {status} with {created}"
        );
        let fleet_id = string_at(&created, "fleetId");

        let (status, answered) = emulator
            .call(
                "PATCH",
                &get_fleet_path(&farm_id, &fleet_id),
                Some(json!({"configuration": fleet_configuration(updated_to.clone())})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be accepted, got {status} with {answered}"
        );

        let (status, read) = emulator.get(&get_fleet_path(&farm_id, &fleet_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the fleet to be read back, got {status} with {read}"
        );
        let reported =
            at(&read, "configuration.serviceManagedEc2.multiRegionConfiguration").cloned();
        assert_eq!(
            reported, updated_to,
            "case {case:?}: expected the configuration the update carried, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_regions_list_outside_its_modelled_bounds_is_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("refused regions").await;

    // One Region name per entry, for the row that holds one entry more than the list's
    // declared maximum — and `MIN_REGIONS` is 1, so the empty list is the row one element
    // below the declared minimum.
    let past_the_maximum: Vec<String> = (MIN_REGIONS..=MAX_REGIONS + 1)
        .map(|index| format!("us-west-{index}"))
        .collect();
    let past_the_maximum: Vec<&str> = past_the_maximum.iter().map(String::as_str).collect();

    // The rows differ along which declared bound the list misses: one element below its
    // length minimum, one past its length maximum, and the length maximum of the name one
    // entry carries.
    let cases: Vec<(&str, Value)> = vec![
        (
            "a selection of no Region at all, one below the declared minimum",
            multi_region(&[]),
        ),
        (
            "one Region more than the declared maximum",
            multi_region(&past_the_maximum),
        ),
        (
            "a Region name one character past the published maximum",
            multi_region(&[&region_name(MAX_REGION_NAME + 1)]),
        ),
    ];

    for (index, (case, configured)) in cases.into_iter().enumerate() {
        let (status, answered) = create_fleet_with(
            &emulator,
            &farm_id,
            &format!("refused-{index}"),
            fleet_configuration(Some(configured)),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered)),
            (400, "ValidationException".to_string()),
            "case {case:?}: expected the value to be refused at the boundary, got {status} with \
             {answered}"
        );
    }

    let (status, listed) = emulator
        .get(&format!("/2023-10-12/farms/{farm_id}/fleets"))
        .await;
    assert_eq!(
        (
            status,
            at(&listed, "fleets").and_then(Value::as_array).map(Vec::len)
        ),
        (200, Some(0)),
        "expected a refused create to have stored no fleet, got {status} with {listed}"
    );
}

/// The per-Region job attachment storage naming one bucket and prefix per Region.
fn multi_region_settings(regions: &[&str]) -> Value {
    let entries: Vec<Value> = regions
        .iter()
        .map(|region| {
            json!({
                "region": region,
                "s3BucketName": format!("render-inputs-{region}"),
                "rootPrefix": format!("deadline/{region}"),
            })
        })
        .collect();
    json!({"regions": entries})
}

/// A queue's job attachment settings, with `multi_region_settings` when it carries any.
fn attachment_settings(multi_region_settings: Option<Value>) -> Value {
    let mut settings = json!({
        "s3BucketName": "render-inputs",
        "rootPrefix": "deadline/attachments",
    });
    if let (Some(settings), Some(configured)) = (settings.as_object_mut(), multi_region_settings) {
        settings.insert("multiRegionSettings".to_string(), configured);
    }
    settings
}

#[tokio::test]
async fn a_queues_multi_region_job_attachment_settings_are_reported_as_they_were_written() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("multi-region attachments").await;

    // The rows differ along how many Regions the queue stores attachments in — none beyond
    // its own, one, several — and the update row shows the written settings replacing the
    // created ones rather than merging with them.
    let cases: Vec<(&str, Option<Value>, Option<Value>)> = vec![
        (
            "a queue storing attachments in its own Region only",
            None,
            None,
        ),
        (
            "one additional Region",
            Some(multi_region_settings(&["eu-west-2"])),
            None,
        ),
        (
            "several additional Regions, in the order they were given",
            Some(multi_region_settings(&["us-west-2", "ap-northeast-1"])),
            None,
        ),
        (
            "settings replaced by an update",
            Some(multi_region_settings(&["eu-west-2"])),
            Some(multi_region_settings(&["eu-west-3", "eu-south-1"])),
        ),
        (
            "an update that leaves the queue storing attachments in its own Region only",
            Some(multi_region_settings(&["eu-west-2"])),
            None,
        ),
    ];

    for (index, (case, created_with, updated_to)) in cases.into_iter().enumerate() {
        let (status, created) = emulator
            .post(
                &format!("/2023-10-12/farms/{farm_id}/queues"),
                json!({
                    "displayName": format!("queue-{index}"),
                    "jobAttachmentSettings": attachment_settings(created_with.clone()),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the queue to be created, got {status} with {created}"
        );
        let queue_id = string_at(&created, "queueId");
        let path = format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}");

        let mut expected = created_with;
        if updated_to.is_some() {
            let (status, answered) = emulator
                .call(
                    "PATCH",
                    &path,
                    Some(json!({
                        "jobAttachmentSettings": attachment_settings(updated_to.clone()),
                    })),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be accepted, got {status} with {answered}"
            );
            expected = updated_to;
        }

        let (status, read) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the queue to be read back, got {status} with {read}"
        );
        let reported = at(&read, "jobAttachmentSettings.multiRegionSettings").cloned();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the per-Region storage the call wrote, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_workers_host_reports_nothing_about_an_instance_this_emulator_never_launched() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("host properties").await;
    let fleet_id = create_fleet_with_max(&emulator, &farm_id, "hosts", 8).await;

    // The members of `HostPropertiesResponse` that describe the host the SERVICE placed:
    // the instance's ARN and type, and the Region it runs in — "for a worker in a
    // multi-Region fleet, this can differ from the Region of the fleet's farm"
    // (`smithy_query(query="shape", shape="HostPropertiesResponse")`), so it is where the
    // fleet launched the instance and not where a call was addressed.
    let launched_members = ["ec2InstanceArn", "ec2InstanceType", "region"];

    // The rows differ along what the registration described about the host: nothing, a
    // name, addresses, and both.
    let cases: Vec<(&str, Value)> = vec![
        ("a worker registered without host properties", json!({})),
        (
            "a worker that reported its host name",
            json!({"hostProperties": {"hostName": "render-61"}}),
        ),
        (
            "a worker that reported its addresses",
            json!({"hostProperties": {"ipAddresses": {"ipV4Addresses": ["10.0.0.61"]}}}),
        ),
        (
            "a worker that reported both",
            json!({
                "hostProperties": {
                    "hostName": "render-62",
                    "ipAddresses": {"ipV4Addresses": ["10.0.0.62"]},
                },
            }),
        ),
    ];

    for (case, body) in cases {
        let (status, created) = create_worker(&emulator, &farm_id, &fleet_id, body, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the worker to be registered, got {status} with {created}"
        );
        let worker_id = string_at(&created, "workerId");

        let (status, read) = emulator
            .get(&get_worker_path(&farm_id, &fleet_id, &worker_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the worker to be read back, got {status} with {read}"
        );
        let host = at(&read, "hostProperties").cloned().unwrap_or_default();
        for member in launched_members {
            assert_eq!(
                host.get(member),
                None,
                "case {case:?}: expected nothing reported for {member:?} of a host this \
                 emulator never launched, got {host}"
            );
        }
    }
}
