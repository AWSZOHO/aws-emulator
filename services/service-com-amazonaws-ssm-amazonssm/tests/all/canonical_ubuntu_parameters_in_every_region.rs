// SPDX-License-Identifier: CC0-1.0

//! The Canonical Ubuntu namespace of AWS's published hierarchy, read at EVERY Region's
//! endpoint, with the Amazon EC2 join made at the SAME endpoint.
//!
//! RULE under test: the parameters AWS publishes under `/aws/service` are AWS's own and are
//! published in every account and Region alike, so a read of a published Ubuntu `ami-id` path
//! is served by whichever Region's endpoint asked for it — HTTP 200 echoing the path, `Type`
//! `String`, an `ami-`-prefixed `Value` naming an image THAT endpoint's Amazon EC2 serves, and
//! the ARN of a parameter belonging to no account, `arn:aws:ssm:<region>::parameter<name>` —
//! while a path of that same namespace whose release Canonical never published is refused
//! `ParameterNotFound` with the empty message at every endpoint alike. Resolving an image id
//! through such a path is the Region-portable way a client pins a distribution image without
//! hardcoding a per-Region id, so the namespace belongs to no one endpoint.
//!
//! Every case goes through the wire a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.GetParameter` and an `awsJson1_1` body for Parameter Store, and an
//! `ec2Query` form POST for the Amazon EC2 read (`OPERATIONS.md`, "Wire protocol"), both signed
//! for the Region of the case. Nothing reaches into a state struct, and the harness is this
//! crate's own ([`super::parameter_store`], [`super::public_parameter_catalog`]).
//!
//! What this pins beside the suites it sits with: `all/published_parameters_in_every_region.rs`
//! reads the AMI-alias namespaces in several Regions without describing what they resolve to,
//! and `all/canonical_ubuntu_image_parameters.rs` makes the Amazon EC2 join for this namespace
//! at ONE endpoint; the rows here cross the two — the Region the read is signed for against the
//! release, the token the release is named by, the architecture and the root-device form the
//! path carries.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::parameter_store::{call_in_region, error_code, error_message};
use super::public_parameter_catalog::{
    describe_image_in, element, emulator, is_ami_id, PUBLISHED_TYPE, UBUNTU_NAMESPACE,
};

/// The Regions the reads below are signed for.
///
/// SOURCE: a request's Region is its SigV4 credential scope, which the harness writes into the
/// `Authorization` header ([`super::parameter_store::call_in_region`]). Commercial Region codes
/// spanning the geographies an endpoint is addressed by, one of them the Region the rest of
/// this crate's suites read in, so the table spans more than the endpoint one recorded run used.
const REGIONS: &[&str] = &["us-west-2", "eu-west-1", "ap-southeast-2", "ca-central-1"];

/// The `Image$Name` prefix Canonical publishes its images under.
const UBUNTU_IMAGE_NAME_PREFIX: &str = "ubuntu/images/";

/// One published path to read in each Region.
struct Published {
    /// What it is, for a case label.
    case: &'static str,
    /// The token the path names the release by: its version number or its codename.
    release_token: &'static str,
    /// The release the image's own description names, which is the version number whichever
    /// token the path named it by.
    release: &'static str,
    /// The architecture token the path carries.
    architecture_token: &'static str,
    /// The `Image$Architecture` that token names.
    architecture: &'static str,
    /// The root-device form token the path carries.
    root_device: &'static str,
}

/// The published paths each Region of [`REGIONS`] is asked for.
///
/// SOURCE: the path form Canonical publishes an Ubuntu AMI id under
/// (`/aws/service/canonical/ubuntu/<product>/<release>/<stream>/<version>/<architecture>/<virtualization>/<root
/// device>/ami-id`), over releases this emulator's published image catalog holds. The rows
/// differ along every level of it the rule generalises over, so no Region is asked only the one
/// path a template pins.
const PUBLISHED: &[Published] = &[
    Published {
        case: "the release a template pins by its version number, 64-bit x86",
        release_token: "22.04",
        release: "22.04",
        architecture_token: "amd64",
        architecture: "x86_64",
        root_device: "ebs-gp2",
    },
    Published {
        case: "the newest release named by its codename, 64-bit Arm, the current SSD form",
        release_token: "noble",
        release: "24.04",
        architecture_token: "arm64",
        architecture: "arm64",
        root_device: "ebs-gp3",
    },
    Published {
        case: "an older release, published for the earlier SSD form alone",
        release_token: "20.04",
        release: "20.04",
        architecture_token: "amd64",
        architecture: "x86_64",
        root_device: "ebs-gp2",
    },
];

/// The published path
/// `/aws/service/canonical/ubuntu/server/<release>/stable/current/<architecture>/hvm/<root
/// device>/ami-id`.
fn path(release_token: &str, architecture_token: &str, root_device: &str) -> String {
    format!(
        "{UBUNTU_NAMESPACE}/server/{release_token}/stable/current/{architecture_token}/hvm/\
         {root_device}/ami-id"
    )
}

/// One `GetParameter` call for `name`, signed for `region`.
async fn read(router: &MultiServiceRouter, region: &str, name: &str) -> (u16, Value) {
    call_in_region(router, region, "GetParameter", &json!({ "Name": name })).await
}

/// RULE: every Region's endpoint serves this namespace, reporting the path asked for as a
/// `String` parameter whose value is an AMI id, with the account-less ARN of the Region asked —
/// and the id it reports names an image that very endpoint's Amazon EC2 serves: exactly one
/// available, public machine image of the architecture the path names, whose own name and
/// description name the release.
#[tokio::test]
async fn a_published_ubuntu_path_resolves_to_an_image_of_the_region_that_served_it() {
    let router = emulator();

    for region in REGIONS {
        for row in PUBLISHED {
            let case = format!("{} in {region}", row.case);
            let name = path(row.release_token, row.architecture_token, row.root_device);
            let (status, body) = read(&router, region, &name).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 for {name}, got {status} with {body}"
            );
            let parameter = &body["Parameter"];
            assert_eq!(
                parameter["Name"].as_str(),
                Some(name.as_str()),
                "case {case:?}: expected the read to echo the path, got {parameter}"
            );
            assert_eq!(
                parameter["Type"].as_str(),
                Some(PUBLISHED_TYPE),
                "case {case:?}: expected Type {PUBLISHED_TYPE}, got {parameter}"
            );
            assert_eq!(
                parameter["ARN"].as_str(),
                Some(format!("arn:aws:ssm:{region}::parameter{name}").as_str()),
                "case {case:?}: expected the account-less published ARN of {region}, got \
                 {parameter}"
            );
            let image_id = parameter["Value"].as_str().unwrap_or_default().to_string();
            assert!(
                is_ami_id(&image_id),
                "case {case:?}: expected an AMI id as the value, got {image_id:?}"
            );

            let (status, described) = describe_image_in(&router, region, &image_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from DescribeImages for {image_id}, got \
                 {status} with {described}"
            );
            assert_eq!(
                described.matches("<imageId>").count(),
                1,
                "case {case:?}: expected exactly one image for {image_id}, got {described}"
            );
            let reported = |tag: &str| -> String {
                element(&described, tag).unwrap_or_else(|| {
                    panic!("case {case:?}: the described image reports {tag}: {described}")
                })
            };
            for (tag, expected) in [
                ("imageId", image_id.as_str()),
                ("imageState", "available"),
                ("imageType", "machine"),
                ("virtualizationType", "hvm"),
                ("rootDeviceType", "ebs"),
                ("isPublic", "true"),
                ("architecture", row.architecture),
            ] {
                assert_eq!(
                    reported(tag),
                    expected,
                    "case {case:?}: expected {tag} {expected:?} for {image_id}, got {described}"
                );
            }
            let image_name = reported("name");
            assert!(
                image_name.starts_with(UBUNTU_IMAGE_NAME_PREFIX),
                "case {case:?}: expected a name under {UBUNTU_IMAGE_NAME_PREFIX}, got \
                 {image_name:?}"
            );
            let description = reported("description");
            assert!(
                description.contains(&format!("Canonical, Ubuntu, {}", row.release)),
                "case {case:?}: expected the description to name the publisher and release \
                 {:?}, got {description:?}",
                row.release
            );
        }
    }
}

/// RULE: the refusal is reserved for a path this namespace publishes nothing under, and it is
/// the same at every Region's endpoint — `ParameterNotFound`, with the empty message Parameter
/// Store words a name it holds no parameter for, so a client cannot read "this release is not
/// published" as "this endpoint serves no public parameters".
#[tokio::test]
async fn an_unpublished_release_is_refused_the_same_way_at_every_region() {
    let router = emulator();

    let unpublished: &[(&str, String)] = &[
        (
            "a release Canonical never published",
            path("37.04", "amd64", "ebs-gp2"),
        ),
        (
            "a codename Canonical never published",
            path("fictional", "arm64", "ebs-gp3"),
        ),
    ];

    for region in REGIONS {
        for (label, name) in unpublished {
            let case = format!("{label} in {region}");
            let (status, body) = read(&router, region, name).await;
            assert_eq!(
                (status, error_code(&body)),
                (400, "ParameterNotFound".to_string()),
                "case {case:?}: expected ParameterNotFound for {name}, got {status} with {body}"
            );
            assert_eq!(
                error_message(&body),
                "",
                "case {case:?}: expected no message for {name}, got {body}"
            );
            assert!(
                body["Parameter"].is_null(),
                "case {case:?}: expected a refusal to carry no Parameter, got {body}"
            );
        }
    }
}
