// SPDX-License-Identifier: CC0-1.0

//! AMIs are Region-scoped.
//!
//! The rule under test: an AMI is a resource of ONE Region — the Region the request that
//! created it was signed for — so its id resolves only through that Region's endpoint. Through
//! any other Region's endpoint the id names no image at all: `DescribeImages` refuses it
//! `InvalidAMIID.NotFound`, "The image id '[<ami-id>]' does not exist", and reports no image,
//! which is the same answer the account's describes give an id no image ever carried. Copying
//! an AMI into another Region therefore produces a SEPARATE image with an id of its own, and
//! the two ids resolve one Region each — the shape of a multi-Region distribution.
//!
//! The suites:
//!
//! 1. the copy table — rows differing along the Region PAIR a copy spans, each asserting both
//!    directions: the copy resolves in the destination Region and not in the source's, the
//!    source resolves in its own Region and not in the destination's, and the unfiltered
//!    report of each Region's own images carries one of the two and not the other;
//! 2. the writer table — rows differing along the operation that CREATED the image
//!    (`RegisterImage` over the wire, and the copy above), so the Region recorded is the one
//!    of the request rather than of any one writer;
//! 3. the NAME scope — "the name must be unique for AMIs in the Region for this account", so
//!    one name is free in every other Region while a second image of the same name in the same
//!    Region is refused;
//! 4. the LAUNCH path — a launch naming an AMI another Region holds is refused with the same
//!    code and sentence, whether the id arrives on the request or through a launch template,
//!    while the same launch in the AMI's own Region is served;
//! 5. the published catalog — "the images available to you include public images" is a catalog
//!    Amazon publishes in every Region, so it resolves through every Region's endpoint.

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, INVALID_AMI_NAME_DUPLICATE, ImageSpec,
    LINUX_ROOT_DEVICE_NAME, availability_zones_in_region,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, indexed};

/// The code EC2 answers for an AMI id the account can see no image for — including an id whose
/// image another Region holds.
const NOT_FOUND: &str = "InvalidAMIID.NotFound";

/// The HTTP status EC2 answers a refusal about the request with.
const REFUSAL_STATUS: u16 = 400;

/// The HTTP status `DryRunOperation` carries: the request would have been served.
const DRY_RUN_STATUS: u16 = 412;

/// The code a `DryRun` probe of a request that would have been served answers.
const DRY_RUN_OPERATION: &str = "DryRunOperation";

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// The message EC2 words an absent AMI id with: fixed text around the id the REQUEST sent.
fn does_not_exist(image_id: &str) -> String {
    format!("The image id '[{image_id}]' does not exist")
}

/// Store one private AMI of the calling account IN `region`, through the store's own writer —
/// what a register or a copy of an image calls — and answer its id.
fn seed_image(engine: &engine::InMemoryEngine, region: &str, name: &str) -> String {
    engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: name.to_string(),
        description: format!("the region-scope suite's {name}"),
        region: Some(region.to_string()),
        ..ImageSpec::default()
    })
}

/// `DescribeImages` for one id, signed for `region`.
async fn describe_id(
    router: &MultiServiceRouter,
    region: &str,
    image_id: &str,
) -> (u16, String) {
    call(
        router,
        region,
        "DescribeImages",
        &indexed("ImageId", &[image_id]),
    )
    .await
}

/// Assert that `region`'s endpoint resolves `image_id` and reports that image.
async fn assert_resolves(router: &MultiServiceRouter, case: &str, region: &str, image_id: &str) {
    let (status, body) = describe_id(router, region, image_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {region} holds the AMI, so its own endpoint must resolve \
         {image_id}, got {status} with body {body}"
    );
    assert!(
        elements(&body, "imageId").iter().any(|id| id == image_id),
        "case {case:?}: {region} must report {image_id}, got {body}"
    );
}

/// Assert that `region`'s endpoint refuses `image_id` as an AMI it holds no image for.
async fn assert_absent(router: &MultiServiceRouter, case: &str, region: &str, image_id: &str) {
    let (status, body) = describe_id(router, region, image_id).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: {region} holds no image under {image_id}, so the call is refused, \
         got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        NOT_FOUND,
        "case {case:?}: expected {NOT_FOUND} from {region} for {image_id}, got {body}"
    );
    assert_eq!(
        error_message(&body),
        does_not_exist(image_id),
        "case {case:?}: expected {:?} from {region}, got {body}",
        does_not_exist(image_id)
    );
    assert!(
        elements(&body, "imageId").is_empty(),
        "case {case:?}: a refused request reports no image, got {body}"
    );
}

/// The ids of the account's OWN images that `region`'s endpoint reports.
async fn own_image_ids(router: &MultiServiceRouter, case: &str, region: &str) -> Vec<String> {
    let (status, body) = call(router, region, "DescribeImages", &[p("Owner.1", "self")]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the inventory of {region} must be served, got {status} with body {body}"
    );
    elements(&body, "imageId")
}

/// Copy `source_image_id` out of `source_region` into `region` under `name`, and answer the id
/// the copy was minted with — the AMI a distribution into another Region creates.
async fn copy_image(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    source_region: &str,
    source_image_id: &str,
    name: &str,
) -> (u16, String) {
    let _ = case;
    call(
        router,
        region,
        "CopyImage",
        &[
            p("SourceRegion", source_region),
            p("SourceImageId", source_image_id),
            p("Name", name),
        ],
    )
    .await
}

/// The id a served copy answered with.
async fn copied(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    source_region: &str,
    source_image_id: &str,
    name: &str,
) -> String {
    let (status, body) =
        copy_image(router, case, region, source_region, source_image_id, name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the copy into {region} must be served, got {status} with body {body}"
    );
    element(&body, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: the copy must report its imageId: {body}"))
}

// ---------------------------------------------------------------------------
// 1. A copy is a separate AMI, and each id resolves in one Region only
// ---------------------------------------------------------------------------

/// A copy into another Region is a SEPARATE AMI: its id resolves through the destination
/// Region's endpoint and nowhere else, the source's id resolves through the source Region's
/// endpoint and nowhere else, and each Region's inventory carries only its own.
#[tokio::test]
async fn a_copied_ami_resolves_only_through_the_region_that_holds_it() {
    // Rows: the Region PAIR the copy spans — the pair an Image Builder distribution uses, one
    // across a continent, and one spanning two continents of the same partition.
    let pairs = [
        ("us-east-1", "us-east-2"),
        ("us-west-2", "eu-west-1"),
        ("ap-southeast-1", "us-east-1"),
    ];
    for (home, away) in pairs {
        let case = format!("{home} -> {away}");
        let (router, engine) = emulator();
        let source = seed_image(&engine, home, "region-scope-source");
        let copy = copied(
            &router,
            &case,
            away,
            home,
            &source,
            "region-scope-distributed",
        )
        .await;
        assert_ne!(
            copy, source,
            "case {case:?}: a copy is a separate AMI with an id of its own"
        );

        // Each id through its own Region's endpoint, and through the other's.
        assert_resolves(&router, &case, home, &source).await;
        assert_resolves(&router, &case, away, &copy).await;
        assert_absent(&router, &case, away, &source).await;
        assert_absent(&router, &case, home, &copy).await;

        // And the unfiltered inventory of each Region carries its own image only, so the
        // scope holds for a report that names no id at all.
        let at_home = own_image_ids(&router, &case, home).await;
        assert!(
            at_home.contains(&source) && !at_home.contains(&copy),
            "case {case:?}: {home} reports its own AMI {source} and not {copy}, got {at_home:?}"
        );
        let at_away = own_image_ids(&router, &case, away).await;
        assert!(
            at_away.contains(&copy) && !at_away.contains(&source),
            "case {case:?}: {away} reports its own AMI {copy} and not {source}, got {at_away:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. The Region is the REQUEST's, whichever writer created the image
// ---------------------------------------------------------------------------

/// The first zone of `region`, which a volume this suite snapshots is created in.
fn zone_name(region: &str) -> String {
    availability_zones_in_region(region)[0].zone_name.clone()
}

/// Mint one snapshot of this account in `region`, through the operations that create one.
async fn snapshot_in(router: &MultiServiceRouter, case: &str, region: &str) -> String {
    let (status, body) = call(
        router,
        region,
        "CreateVolume",
        &[p("AvailabilityZone", zone_name(region)), p("Size", "8")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the volume must be created in {region}, got {status} with body {body}"
    );
    let volume_id = element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: no volumeId in {body}"));
    let (status, body) = call(router, region, "CreateSnapshot", &[p("VolumeId", &volume_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the snapshot must be created in {region}, got {status} with body {body}"
    );
    element(&body, "snapshotId")
        .unwrap_or_else(|| panic!("case {case:?}: no snapshotId in {body}"))
}

/// Register one AMI in `region` over the wire, from a snapshot of that Region, and answer its
/// id.
async fn register_in(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    name: &str,
) -> String {
    let snapshot_id = snapshot_in(router, case, region).await;
    let (status, body) = call(
        router,
        region,
        "RegisterImage",
        &[
            p("Name", name),
            p("RootDeviceName", LINUX_ROOT_DEVICE_NAME),
            p("BlockDeviceMapping.1.DeviceName", LINUX_ROOT_DEVICE_NAME),
            p("BlockDeviceMapping.1.Ebs.SnapshotId", &snapshot_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the register in {region} must be served, got {status} with body {body}"
    );
    element(&body, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: the register must report its imageId: {body}"))
}

/// An AMI belongs to the Region the request that CREATED it was signed for, whichever
/// operation created it — so the same register made in two Regions produces two AMIs, each
/// resolving through one endpoint.
#[tokio::test]
async fn a_registered_ami_belongs_to_the_region_its_request_was_signed_for() {
    // Rows: which Region the register is made in, and which other Region's endpoint is asked
    // for the id afterwards.
    let pairs = [("us-east-2", "us-east-1"), ("eu-central-1", "us-west-1")];
    for (home, away) in pairs {
        let case = format!("RegisterImage in {home}, asked in {away}");
        let (router, _engine) = emulator();
        let image_id = register_in(&router, &case, home, "region-scope-registered").await;
        assert_resolves(&router, &case, home, &image_id).await;
        assert_absent(&router, &case, away, &image_id).await;
    }
}

// ---------------------------------------------------------------------------
// 3. An AMI name is unique per Region
// ---------------------------------------------------------------------------

/// "The name must be unique for AMIs in the Region for this account": one name is free in
/// every other Region — which is what lets one build be distributed into several Regions under
/// one name — while a second AMI of that name in the SAME Region is refused.
#[tokio::test]
async fn an_ami_name_is_unique_per_region_only() {
    let (router, engine) = emulator();
    let home = "us-east-1";
    let destinations = ["us-east-2", "eu-west-1"];
    let shared_name = "region-scope-one-name";
    let source = seed_image(&engine, home, "region-scope-name-source");

    // The same name taken in each destination Region: every copy is served.
    for away in destinations {
        let case = format!("{shared_name} in {away}");
        let copy = copied(&router, &case, away, home, &source, shared_name).await;
        assert_resolves(&router, &case, away, &copy).await;
    }

    // And a SECOND AMI of that name in a Region that already holds one is refused, so the
    // scope above is the Region rather than the rule being gone.
    let away = destinations[0];
    let case = format!("{shared_name} twice in {away}");
    let (status, body) = copy_image(
        &router,
        &case,
        away,
        home,
        &source,
        shared_name,
    )
    .await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: a name already taken in {away} is refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_AMI_NAME_DUPLICATE,
        "case {case:?}: expected {INVALID_AMI_NAME_DUPLICATE}, got {body}"
    );
}

// ---------------------------------------------------------------------------
// 4. The launch path resolves an AMI id in the Region it was asked in
// ---------------------------------------------------------------------------

/// A launch naming an AMI that another Region holds is refused with that id's absent-image
/// code and sentence — whether the id arrives on the request or through a launch template —
/// while the same launch in the AMI's own Region is served.
#[tokio::test]
async fn a_launch_cannot_run_from_another_regions_ami() {
    // Rows: where the `ImageId` of the launch comes from. A probe (`DryRun`) is used so the
    // row that IS served answers `DryRunOperation` rather than minting instances.
    let through_the_request = "ImageId on the request";
    let through_a_template = "ImageId from a launch template";
    for row in [through_the_request, through_a_template] {
        let home = "us-east-1";
        let away = "us-east-2";
        let (router, engine) = emulator();
        let image_id = seed_image(&engine, away, "region-scope-launch-source");

        // A launch template carrying the AMI id, created in each Region a launch is made in:
        // the template is a resource of its own, and what is under test is the AMI the launch
        // resolves from it — so each Region gets a template of its own name.
        let template_name = |region: &str| format!("region-scope-launch-template-{region}");

        let launch_params = |region: &str| -> Vec<(String, String)> {
            let mut params = vec![
                p("MinCount", "1"),
                p("MaxCount", "1"),
                p("DryRun", "true"),
            ];
            if row == through_a_template {
                params.push(p("LaunchTemplate.LaunchTemplateName", template_name(region)));
            } else {
                params.push(p("ImageId", &image_id));
            }
            params
        };

        if row == through_a_template {
            for region in [home, away] {
                let (status, body) = call(
                    &router,
                    region,
                    "CreateLaunchTemplate",
                    &[
                        p("LaunchTemplateName", template_name(region)),
                        p("LaunchTemplateData.ImageId", &image_id),
                    ],
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {row:?}: the launch template must be created in {region}, got \
                     {status} with body {body}"
                );
            }
        }

        // In the Region that does NOT hold the AMI: the id names no image, so the launch is
        // refused instead of probing on.
        let (status, body) = call(
            &router,
            home,
            "RunInstances",
            &launch_params(home),
        )
        .await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {row:?}: a launch in {home} from an AMI {away} holds is refused, got \
             {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            NOT_FOUND,
            "case {row:?}: expected {NOT_FOUND}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            does_not_exist(&image_id),
            "case {row:?}: expected {:?}, got {body}",
            does_not_exist(&image_id)
        );

        // And in the AMI's OWN Region the same probe is answered `DryRunOperation`, so what
        // the refusal above pins is the Region scope rather than the launch itself.
        let (status, body) = call(
            &router,
            away,
            "RunInstances",
            &launch_params(away),
        )
        .await;
        assert_eq!(
            status, DRY_RUN_STATUS,
            "case {row:?}: the same probe in {away} must be answered as a probe, got \
             {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            DRY_RUN_OPERATION,
            "case {row:?}: expected {DRY_RUN_OPERATION} from {away}, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// 5. The catalog Amazon publishes is published in every Region
// ---------------------------------------------------------------------------

/// "The images available to you include public images" (`DescribeImages`): the catalog Amazon
/// publishes is published in every Region, so each Region's endpoint resolves the same public
/// AMI id the next one does — the control that tells the Region scope above from an inventory
/// that simply went missing.
#[tokio::test]
async fn the_published_catalog_resolves_through_every_region() {
    let (router, _engine) = emulator();
    let case = "the published catalog";
    let (status, body) = call(
        &router,
        "us-east-1",
        "DescribeImages",
        &[p("Owner.1", "amazon")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the published catalog must be served, got {status} with body {body}"
    );
    let published = elements(&body, "imageId");
    let image_id = published
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: the catalog must carry an AMI: {body}"))
        .clone();

    // Rows: Regions of three continents, each asked for the same published id.
    for region in ["us-east-1", "us-east-2", "eu-west-1", "ap-southeast-1"] {
        assert_resolves(&router, case, region, &image_id).await;
    }
}
