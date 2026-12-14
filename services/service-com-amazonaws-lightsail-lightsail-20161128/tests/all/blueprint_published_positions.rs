// SPDX-License-Identifier: CC0-1.0

//! `GetBlueprints` — WHICH images the published instance-image catalog holds and
//! at WHICH position it reports each of them.
//!
//! Every case drives the service through the front door a client uses: `POST /`
//! with `X-Amz-Target: Lightsail_20161128.GetBlueprints` (or `CreateInstances`,
//! or `GetInstance`) and an `awsJson1_1` body, dispatched by the multi-service
//! router. The catalog walk and the entry helpers are the sibling suites'
//! (`published_catalog_text_and_links`), reused rather than copied.
//!
//! The rule, from `smithy_query(query="operation",operation="GetBlueprints")` —
//! "Returns the list of available instance images, or *blueprints*. You can use
//! a blueprint to create a new instance already running a specific operating
//! system, as well as a preinstalled app or development stack" — and
//! `Blueprint$blueprintId`, "The ID for the virtual private server image": the
//! catalog is the service's OWN published set, identical for every account, so
//!
//! * it holds exactly the images the service offers — an image it does not offer
//!   is absent from the answer rather than listed, and `CreateInstances` refuses
//!   that id as it refuses any image that does not exist; and
//! * it reports them in the published order, so the answer's Nth entry is the
//!   service's Nth image and a client that reads the list positionally reads the
//!   image the service publishes there.
//!
//! The cases are tables spanning what the rule generalises over: every position
//! of the operating-system block (both platforms, both `type` values and every
//! image family the catalog publishes), and, for the membership rule, an image
//! the catalog must not hold beside releases of families it does hold, each
//! checked against both answers and against the create that resolves an id.

use serde_json::json;

use crate::instance_lifecycle::{error_code, Emulator};
use crate::published_catalog_text_and_links::{blueprint_catalog, image_of, listing, text};

/// One position of the published catalog and the image reported at it.
///
/// SOURCE: the positions a recorded `GetBlueprints` answer reports — the answer a
/// request that asks for no inactive entries gets, whose Windows block opens the
/// listing (the operating-system releases newest first, then the images that
/// preinstall a SQL Server edition on one) and whose Linux/Unix operating systems
/// follow it, the last of them `centos_stream_9`, after which the application
/// stacks begin.
///
/// The rows are the whole operating-system block rather than the positions one
/// report quoted, so the order is pinned on the entries between the quoted ones
/// as well: they span both platforms, both `type` values (the SQL Server images
/// are `app` rows inside the Windows block) and every family the catalog
/// publishes.
const PUBLISHED_POSITIONS: &[(usize, &str)] = &[
    (0, "windows_server_2025"),
    (1, "windows_server_2022"),
    (2, "windows_server_2019"),
    (3, "windows_server_2016"),
    (4, "windows_server_2022_sql_2022_express"),
    (5, "windows_server_2022_sql_2019_express"),
    (6, "amazon_linux_2023"),
    (7, "amazon_linux_2"),
    (8, "ubuntu_24_04"),
    (9, "ubuntu_22_04"),
    (10, "ubuntu_20_04"),
    (11, "debian_12"),
    (12, "debian_11"),
    (13, "almalinux_9"),
    (14, "freebsd_14"),
    (15, "centos_stream_9"),
];

/// The position the last operating system of the published order is reported at:
/// the end of [`PUBLISHED_POSITIONS`], after which every entry is an application
/// stack.
const LAST_OPERATING_SYSTEM: usize = PUBLISHED_POSITIONS.len() - 1;

/// The two values of the modelled `BlueprintType` enum
/// (`smithy_query(query="shape",shape="BlueprintType")`), written out here rather
/// than read off the crate so this suite pins them.
const TYPE_OS: &str = "os";
const TYPE_APP: &str = "app";

/// An id the published catalog does not hold, and why a client might offer it.
///
/// The rows differ along what the rule generalises over: a distribution the
/// service does not offer at all, another release of a family it does offer, and
/// a release of a published family that is older than the ones it offers. None of
/// them is an id a recorded answer reports, so none may be published or launched.
const NOT_PUBLISHED: &[(&str, &str)] = &[
    ("opensuse_15", "a distribution the catalog does not offer"),
    ("almalinux_8", "an older release of an offered family"),
    ("ubuntu_16_04", "a release withdrawn before the offered ones"),
];

/// The images a default `GetBlueprints` walk reports, in the order it reports
/// them: the answer a client reads its launch choices off.
async fn published_images(emulator: &Emulator) -> Vec<String> {
    listing(emulator, "GetBlueprints", "blueprints", json!({}))
        .await
        .iter()
        .map(|image| text(image, "blueprintId"))
        .collect()
}

/// RULE: the answer's Nth entry is the service's Nth published image, so the
/// catalog read position by position is the published catalog.
#[tokio::test]
async fn each_published_image_is_reported_at_its_published_position() {
    let emulator = Emulator::new();
    let reported = published_images(&emulator).await;

    for (position, blueprint_id) in PUBLISHED_POSITIONS {
        assert_eq!(
            reported.get(*position).map(String::as_str),
            Some(*blueprint_id),
            "case position {position}: expected the published image {blueprint_id:?}, got the \
             ids {reported:?}"
        );
    }

    // The same rule over whatever the catalog holds: the application stacks
    // follow the operating systems, so no operating-system image is reported
    // after the last position above, and the stacks begin at the next one.
    let catalog = listing(&emulator, "GetBlueprints", "blueprints", json!({})).await;
    assert!(
        catalog.len() > LAST_OPERATING_SYSTEM + 1,
        "case the whole catalog: expected the application stacks to follow the operating \
         systems, got {} entries",
        catalog.len()
    );
    for (position, image) in catalog.iter().enumerate().skip(LAST_OPERATING_SYSTEM + 1) {
        let case = text(image, "blueprintId");
        assert_eq!(
            text(image, "type"),
            TYPE_APP,
            "case position {position} ({case}): every entry after the last operating system is \
             an application stack, got {image:?}"
        );
    }
    for (position, image) in catalog.iter().take(LAST_OPERATING_SYSTEM + 1).enumerate() {
        let case = text(image, "blueprintId");
        let kind = text(image, "type");
        assert!(
            kind == TYPE_OS || text(image, "platform") == "WINDOWS",
            "case position {position} ({case}): the operating-system block holds the \
             operating systems and, on the Windows platform, the images that preinstall a \
             database engine on one, got {kind:?}"
        );
    }
}

/// RULE: an image the service does not publish is not in the catalog at all — it
/// is absent from the answer a client picks an id from, absent from the answer
/// that asks for the retired entries too, and refused by the create that
/// resolves an id against the catalog. An image it DOES publish resolves there,
/// which is what makes the catalog the thing a launch is checked against.
#[tokio::test]
async fn an_image_the_catalog_does_not_publish_is_absent_everywhere_and_cannot_be_launched() {
    let emulator = Emulator::new();
    let offered = published_images(&emulator).await;
    let whole: Vec<String> = blueprint_catalog(&emulator)
        .await
        .iter()
        .map(|image| text(image, "blueprintId"))
        .collect();

    for (blueprint_id, why) in NOT_PUBLISHED {
        let case = format!("{blueprint_id} ({why})");
        assert!(
            !offered.iter().any(|id| id == blueprint_id),
            "case {case}: the catalog does not offer this image, got the ids {offered:?}"
        );
        assert!(
            !whole.iter().any(|id| id == blueprint_id),
            "case {case}: an image the catalog does not hold is not reported even when the \
             retired entries are asked for, got the ids {whole:?}"
        );
        let (status, answered) = emulator
            .call(
                "CreateInstances",
                json!({
                    "instanceNames": ["not-published"],
                    "availabilityZone": "us-east-1a",
                    "blueprintId": blueprint_id,
                    "bundleId": "micro_3_0",
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the create to refuse an image that does not exist, got \
             {answered:?}"
        );
        assert_eq!(
            error_code(&answered),
            "NotFoundException",
            "case {case}: expected the does-not-exist refusal, got {answered:?}"
        );
        assert_eq!(
            answered["message"].as_str(),
            Some(
                format!("The specified blueprint does not exist or is deprecated: {blueprint_id}")
                    .as_str()
            ),
            "case {case}: expected the refusal to name the rejected blueprint, got {answered:?}"
        );
    }

    // The contrast: the last operating system of the published order resolves,
    // and the instance created from it reads back carrying that image.
    let launched = PUBLISHED_POSITIONS[LAST_OPERATING_SYSTEM].1;
    emulator
        .ok(
            "CreateInstances",
            json!({
                "instanceNames": ["from-the-catalog"],
                "availabilityZone": "us-east-1a",
                "blueprintId": launched,
                "bundleId": "micro_3_0",
            }),
        )
        .await;
    let instance = emulator
        .ok("GetInstance", json!({"instanceName": "from-the-catalog"}))
        .await["instance"]
        .clone();
    assert_eq!(
        text(&instance, "blueprintId"),
        launched,
        "case {launched}: expected the instance to run the requested image, got {instance:?}"
    );
    let published = image_of(&blueprint_catalog(&emulator).await, launched);
    assert_eq!(
        text(&instance, "blueprintName"),
        text(&published, "name"),
        "case {launched}: expected the instance to report the name the catalog publishes for \
         this image, got {instance:?}"
    );
}
