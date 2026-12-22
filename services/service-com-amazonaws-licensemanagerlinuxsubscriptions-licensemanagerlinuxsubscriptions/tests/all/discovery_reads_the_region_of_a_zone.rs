// SPDX-License-Identifier: CC0-1.0

//! The Region a discovered instance belongs to is the one its Availability Zone NAMES.
//!
//! The rule under test: an Availability Zone name carries the Region it is in — it is "the
//! Region code, followed by a letter identifier" (Amazon EC2 User Guide, "Regions and
//! Zones") — so the source Region an instance of the account's inventory is discovered under
//! is the Region part of its `Placement$AvailabilityZone`, whatever zone letter follows it,
//! and an instance whose zone names another Region belongs to that Region's own hop instead.
//! The workspace reads that Region part in one place
//! (`service_common::aws_availability_zones::region_of_zone`), which both the owner of the
//! zones and this pass answer from.
//!
//! The rows span what the rule generalises over: the zone LETTER (the first zone of a
//! Region, a second zone of that same Region, a letter past the three every Region
//! publishes, and a Region whose second letter names no zone at all) and the Region the zone
//! name carries, against the `SourceRegions` the account's settings name — the last row runs
//! in a Region those settings leave out, so it belongs to no hop of the pass.
//!
//! The zones are the owner's own: every instance is launched into its zone through
//! `ec2:RunInstances`, which places an instance only in a zone the Region publishes, and the
//! zone the pass reads back is the one EC2 reports for that instance. Both reports the pass
//! feeds are asserted — `ListLinuxSubscriptionInstances` entry by entry, and the
//! `ListLinuxSubscriptions` count beside it — so the reading is driven end to end.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::EmbeddedEmulator;

use crate::discovery_from_ec2::{reported_subscriptions, Fleet, ENABLED, RHEL};
use crate::harness::Reply;

/// The `SourceRegions` the account discovers, the Regions four of the five rows run in.
///
/// `us-west-2` is also the Region every call to this service is signed for
/// (`crate::harness::REGION`), the other two are only Regions instances run in.
const SOURCE_REGIONS: &[&str] = &["us-west-2", "us-east-1", "ap-northeast-1"];

/// One row: one instance, launched into `zone`, which names `region`.
struct Row {
    /// What this row is about, named in every assertion it drives.
    case: &'static str,
    /// The Region the launch is addressed at, which is the Region its zone names.
    region: &'static str,
    /// The zone the instance is placed in. Each is a zone name AWS publishes for that Region
    /// ("Regions and Zones", and the Region's own `DescribeAvailabilityZones` answer), the
    /// same catalog `service_common::aws_availability_zones` holds.
    zone: &'static str,
    /// Whether the account's settings discover that Region, and so whether the pass reports
    /// the instance at all.
    discovered: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the first zone of the Region the calls are signed for",
        region: "us-west-2",
        zone: "us-west-2a",
        discovered: true,
    },
    Row {
        case: "a second zone of that same Region",
        region: "us-west-2",
        zone: "us-west-2c",
        discovered: true,
    },
    Row {
        case: "a zone letter past the three every Region publishes",
        region: "us-east-1",
        zone: "us-east-1e",
        discovered: true,
    },
    Row {
        case: "a Region whose second zone letter names no zone",
        region: "ap-northeast-1",
        zone: "ap-northeast-1c",
        discovered: true,
    },
    Row {
        case: "a zone of a Region the settings do not name",
        region: "eu-central-1",
        zone: "eu-central-1b",
        discovered: false,
    },
];

/// This service and EC2 over one engine ([`Fleet`]), with the launches of this suite PLACED
/// in the zone a row names.
///
/// The EC2 client is addressed at the row's Region over the router's own in-process
/// callback — the seam the discovery pass itself reaches EC2 through — so the instance a row
/// is about exists because EC2 answered for it.
struct Zoned {
    fleet: Fleet,
    callback: EmbeddedEmulator,
}

impl Zoned {
    fn new() -> Self {
        let fleet = Fleet::new();
        let callback = EmbeddedEmulator::from_router(fleet.h.router.clone());
        Self { fleet, callback }
    }

    /// An EC2 client addressed at `region`, over the in-process callback.
    fn ec2(&self, region: &str) -> ::aws_sdk_ec2::Client {
        let config = ::aws_sdk_ec2::Config::builder()
            .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
            .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
            .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
            .credentials_provider(self.callback.aws_credentials_provider())
            .http_client(self.callback.http_client())
            .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        ::aws_sdk_ec2::Client::from_conf(config)
    }

    /// Launch ONE instance of `image_id` into `zone` and answer the id EC2 minted, without
    /// waiting for the state EC2's clock owes it.
    async fn launch_into(&self, row: &Row, image_id: &str) -> String {
        let case = row.case;
        let launched = self
            .ec2(row.region)
            .run_instances()
            .image_id(image_id)
            .placement(
                ::aws_sdk_ec2::types::Placement::builder()
                    .availability_zone(row.zone)
                    .build(),
            )
            .min_count(1)
            .max_count(1)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("setup: case {case:?}: EC2 must launch into {}: {error:?}", row.zone)
            });
        launched
            .instances()
            .first()
            .and_then(::aws_sdk_ec2::types::Instance::instance_id)
            .map(str::to_string)
            .unwrap_or_else(|| {
                panic!("setup: case {case:?}: EC2 must answer the launch with an instance id")
            })
    }

    /// The `Placement$AvailabilityZone` EC2 reports for `instance_id`.
    async fn reported_zone(&self, region: &str, instance_id: &str) -> String {
        self.ec2(region)
            .describe_instances()
            .instance_ids(instance_id)
            .send()
            .await
            .unwrap_or_else(|error| panic!("EC2 must describe {instance_id}: {error:?}"))
            .reservations()
            .iter()
            .flat_map(::aws_sdk_ec2::types::Reservation::instances)
            .find(|instance| instance.instance_id() == Some(instance_id))
            .and_then(|instance| {
                instance
                    .placement()
                    .and_then(::aws_sdk_ec2::types::Placement::availability_zone)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| panic!("EC2 must report a zone for {instance_id}"))
    }
}

/// The Region a `ListLinuxSubscriptionInstances` body reports each instance under, by
/// `InstanceID`.
fn reported_regions(reply: &Reply, case: &str) -> BTreeMap<String, String> {
    reply
        .ok(case)
        .get("Instances")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no Instances in {:?}", reply.body))
        .iter()
        .map(|entry| {
            let member = |name: &str| {
                entry
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("case {case:?}: no {name} in {entry:?}"))
                    .to_string()
            };
            (member("InstanceID"), member("Region"))
        })
        .collect()
}

#[tokio::test]
async fn a_discovered_instance_is_reported_under_the_region_its_zone_names() {
    let zoned = Zoned::new();
    let image_id = zoned.fleet.publish_image(RHEL);

    // Every row's instance, launched into its own zone through EC2 itself. The launches are
    // made first and waited for after, so the span EC2's clock owes each of them is one span
    // for the whole fleet rather than one per row.
    let mut launched: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        let instance_id = zoned.launch_into(row, &image_id).await;
        launched.push((row, instance_id));
    }
    for (row, instance_id) in &launched {
        // Both reports are of the RUNNING instances, so each row waits for the launch to come
        // up before any list is read.
        zoned.fleet.settled_running(row.region, instance_id).await;
        let zone = zoned.reported_zone(row.region, instance_id).await;
        assert_eq!(
            zone, row.zone,
            "setup: case {:?}: EC2 must place {instance_id} in {}, it reports {zone:?}",
            row.case, row.zone
        );
        // The Region part of that zone name, read through the workspace's one reading of it,
        // is the Region the row is about: the rows state zone names, not a second grammar.
        let named = service_common::aws_availability_zones::region_of_zone(&zone);
        assert_eq!(
            named,
            Some(row.region),
            "case {:?}: the zone {zone:?} must name the Region {:?}, it names {named:?}",
            row.case,
            row.region
        );
    }

    zoned.fleet.set_discovery(ENABLED, SOURCE_REGIONS).await;

    // One report, which materializes one pass over every source Region: each instance of
    // those Regions is reported, under the Region its zone names.
    let case = "the discovered fleet, by the zone each instance runs in";
    let reply = zoned.fleet.instances(&json!({})).await;
    let reported = reported_regions(&reply, case);
    let expected: BTreeMap<String, String> = launched
        .iter()
        .filter(|(row, _)| row.discovered)
        .map(|(row, instance_id)| (instance_id.clone(), row.region.to_string()))
        .collect();
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the discovered instances {expected:?}, got {reported:?}"
    );
    for (row, instance_id) in &launched {
        let case = row.case;
        assert_eq!(
            reported.get(instance_id).map(String::as_str),
            row.discovered.then_some(row.region),
            "case {case:?}: an instance in {} must {} be reported under {}, the list answered \
             {:?}",
            row.zone,
            if row.discovered { "" } else { "not" },
            row.region,
            reply.body
        );
    }

    // The sibling list reports from the same pass, so its one subscription counts exactly the
    // instances of the discovered Regions — "the total amount of running instances using this
    // subscription" (`Subscription$InstanceCount`).
    let (name, subscription_type) = RHEL
        .subscription
        .expect("the AMI this fleet launches from bills a Linux subscription");
    let counted = i64::try_from(expected.len()).expect("a small instance count");
    let subscriptions = reported_subscriptions(&zoned.fleet.subscriptions(&json!({})).await, case);
    assert_eq!(
        subscriptions,
        vec![(name.to_string(), subscription_type.to_string(), counted)],
        "case {case:?}: the subscription must count the {counted} discovered instances, got \
         {subscriptions:?}"
    );

    // And a report of ONE source Region answers the instances whose zones name THAT Region,
    // rather than every instance of the pass: the Region a record is filed under is the one
    // its zone carries.
    for region in SOURCE_REGIONS {
        let case = &format!("the instances of {region} alone");
        let reply = zoned
            .fleet
            .instances(&json!({
                "Filters": [{ "Name": "Region", "Values": [region], "Operator": "Equal" }]
            }))
            .await;
        let reported = reported_regions(&reply, case);
        let expected: BTreeMap<String, String> = launched
            .iter()
            .filter(|(row, _)| row.discovered && row.region == *region)
            .map(|(row, instance_id)| (instance_id.clone(), row.region.to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }
}
