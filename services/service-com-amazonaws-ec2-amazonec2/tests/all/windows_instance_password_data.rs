// SPDX-License-Identifier: CC0-1.0

//! The ADMINISTRATOR PASSWORD a Windows instance publishes, end to end over the wire the
//! service speaks — `ec2Query`, through the crate's shared [`super::ec2_query`] harness.
//!
//! RULE under test: an instance launched from an AMI whose `Image$Platform` is `windows` and
//! whose launch named an RSA key pair this account holds publishes, once its guest's boot has
//! happened, a non-empty base64 `PasswordData` carrying exactly one RSA block under that key
//! pair's modulus; that blob and its `Timestamp` are then served unchanged on every later read,
//! and no two instances publish one blob. Every other launch form publishes the empty string
//! and no timestamp at all — "returns an empty string if the password is not available"
//! (`GetPasswordDataResult$PasswordData`) — because no Windows boot agent generated a password
//! for it or no RSA public key exists to encrypt one under.
//!
//! The rows differ along what the rule generalises over: the platform of the AMI (a Windows
//! one and a Linux one), whether the launch named a key pair at all, and the TYPE of the key
//! pair it named (`rsa` and `ed25519`) — so the published row is one row of a table rather
//! than the specification. That the blob really is the password encrypted to the launch key
//! pair, decryptable with the private half that key pair's create handed the caller and with
//! no other, is pinned by the unit tests of `src/state/windows_password_data.rs`, which hold
//! the private key.
//!
//! Nothing here waits a fixed time: the boot that generates the password is a stored due
//! instant, so the suite LOOKS AGAIN until the blob is published or a generous deadline
//! passes. Every instance is launched BEFORE that wait, so by the time the published blob has
//! been observed every other instance's own boot span has passed too — which is what makes
//! "it publishes nothing" an answer rather than a race.

use std::time::{Duration, Instant};

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, IMAGE_PLATFORM_WINDOWS,
    PLATFORM_DETAILS_WINDOWS, RSA_KEY_PAIR_MODULUS_BITS,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, member};

/// The Region every call here is signed for; it only selects the ec2Query envelope, since
/// password data carries no Region member.
const REGION: &str = "us-west-2";

/// How long the suite looks again for a condition another clock owes.
///
/// Generous on purpose: the boot that generates the password is a stored due instant and
/// nothing sleeps for it, so a case looks again until the condition holds rather than waiting
/// a fixed time.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long one look-again cycle pauses before polling again.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One ec2Query call through the shared harness.
async fn api(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// The two images the rows launch from, written into the store the way a register operation
/// would: "this value is set to `windows` for Windows AMIs; otherwise, it is blank"
/// (`Image$Platform`) is what makes an image a Windows one, and so the platform whose boot
/// agent generates an administrator password at all.
struct Images {
    windows: String,
    linux: String,
}

/// One emulator over its own engine, with those two images seeded.
fn emulator() -> (MultiServiceRouter, Images) {
    let (router, engine) = super::ec2_query::emulator();
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let windows = guard.insert_image(ImageSpec {
        name: "windows-password-data-windows".to_string(),
        platform: Some(IMAGE_PLATFORM_WINDOWS.to_string()),
        platform_details: PLATFORM_DETAILS_WINDOWS.to_string(),
        ..ImageSpec::default()
    });
    let linux = guard.insert_image(ImageSpec {
        name: "windows-password-data-linux".to_string(),
        ..ImageSpec::default()
    });
    drop(guard);
    (router, Images { windows, linux })
}

/// Create the key pair `key_name` of type `key_type` in the account, so a launch may name it.
async fn create_key_pair(router: &MultiServiceRouter, key_name: &str, key_type: &str) {
    let (status, body) = api(
        router,
        "CreateKeyPair",
        &[p("KeyName", key_name), p("KeyType", key_type)],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateKeyPair({key_name}, {key_type}) must succeed, got {status}: {body}"
    );
}

/// Launch one instance from `image_id`, optionally naming a key pair, and answer its id.
async fn launch(router: &MultiServiceRouter, image_id: &str, key_name: Option<&str>) -> String {
    let mut params = vec![
        p("ImageId", image_id),
        p("MinCount", "1"),
        p("MaxCount", "1"),
    ];
    if let Some(key_name) = key_name {
        params.push(p("KeyName", key_name));
    }
    let (status, body) = api(router, "RunInstances", &params).await;
    assert_eq!(status, 200, "RunInstances must succeed, got {status}: {body}");
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("RunInstances must report the instance it minted: {body}"))
}

/// What `GetPasswordData` reports for `instance_id`: `(passwordData, timestamp)`, each as the
/// envelope carries it.
async fn password_data(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> (Option<String>, Option<String>) {
    let (status, body) = api(
        router,
        "GetPasswordData",
        &[p("InstanceId", instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetPasswordData must succeed, got {status}: {body}"
    );
    assert_eq!(
        member(&body, "instanceId"),
        Some(instance_id.to_string()),
        "case {case:?}: the response must name the instance the service resolved, got {body}"
    );
    (member(&body, "passwordData"), member(&body, "timestamp"))
}

/// Look again until `instance_id` publishes a non-empty `passwordData`, and answer it with the
/// timestamp beside it — or fail naming the case when [`DEADLINE`] passes first.
async fn published_password_data(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> (String, String) {
    let until = Instant::now() + DEADLINE;
    loop {
        let (blob, timestamp) = password_data(router, case, instance_id).await;
        if let Some(blob) = blob.filter(|blob| !blob.is_empty()) {
            let timestamp = timestamp.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: published password data must carry the instant it was \
                     written"
                )
            });
            return (blob, timestamp);
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {instance_id} to publish its encrypted Administrator \
             password, and GetPasswordData kept reporting none"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// How many bytes one RSA block under a key pair of this service's modulus is:
/// `(modulus bit length + 7) / 8`.
fn block_bytes() -> usize {
    (RSA_KEY_PAIR_MODULUS_BITS as usize).div_ceil(8)
}

/// One launch form, and whether it publishes password data.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// Whether the launch uses the Windows AMI.
    windows: bool,
    /// The key pair the launch names, as `(name, key type)`, or `None` for a launch that names
    /// none.
    key_pair: Option<(&'static str, &'static str)>,
    /// Whether the instance publishes a password at all.
    publishes: bool,
}

/// The launch forms the table covers.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Windows instance launched with an RSA key pair",
            windows: true,
            key_pair: Some(("windows-rsa", "rsa")),
            publishes: true,
        },
        Row {
            case: "a second Windows instance, launched with a second RSA key pair",
            windows: true,
            key_pair: Some(("windows-rsa-other", "rsa")),
            publishes: true,
        },
        Row {
            case: "a Windows instance launched with an ED25519 key pair",
            windows: true,
            key_pair: Some(("windows-ed25519", "ed25519")),
            publishes: false,
        },
        Row {
            case: "a Windows instance launched with no key pair",
            windows: true,
            key_pair: None,
            publishes: false,
        },
        Row {
            case: "a Linux instance launched with an RSA key pair",
            windows: false,
            key_pair: Some(("linux-rsa", "rsa")),
            publishes: false,
        },
        Row {
            case: "a Linux instance launched with no key pair",
            windows: false,
            key_pair: None,
            publishes: false,
        },
    ]
}

#[tokio::test]
async fn only_a_windows_instance_with_an_rsa_key_pair_publishes_password_data() {
    let (router, images) = emulator();
    // Every instance is launched before any blob is awaited, so the rows' boot spans run
    // together and the rows that publish nothing have had theirs pass by the time they are
    // read.
    let mut launched = Vec::new();
    for row in rows() {
        if let Some((key_name, key_type)) = row.key_pair {
            create_key_pair(&router, key_name, key_type).await;
        }
        let image_id = if row.windows {
            images.windows.as_str()
        } else {
            images.linux.as_str()
        };
        let instance_id = launch(&router, image_id, row.key_pair.map(|(name, _)| name)).await;
        launched.push((row, instance_id));
    }

    let mut published: Vec<(&str, String)> = Vec::new();
    for (row, instance_id) in &launched {
        if !row.publishes {
            continue;
        }
        let (blob, timestamp) = published_password_data(&router, row.case, instance_id).await;
        let decoded = decoded(row.case, &blob);
        assert_eq!(
            decoded.len(),
            block_bytes(),
            "case {:?}: expected exactly one {}-byte RSA block, got {} bytes",
            row.case,
            block_bytes(),
            decoded.len()
        );
        // The blob keeps being served afterwards, byte for byte, with the same instant beside
        // it: it is the password that boot generated, not something a read produces.
        let (again, again_timestamp) = password_data(&router, row.case, instance_id).await;
        assert_eq!(
            (again.as_deref(), again_timestamp.as_deref()),
            (Some(blob.as_str()), Some(timestamp.as_str())),
            "case {:?}: a later read must serve the same blob and instant, got {:?} at {:?}",
            row.case,
            again,
            again_timestamp
        );
        published.push((row.case, blob));
    }

    // The rows that publish nothing: the empty string the model documents, and no instant for
    // data that does not exist.
    for (row, instance_id) in &launched {
        if row.publishes {
            continue;
        }
        let (blob, timestamp) = password_data(&router, row.case, instance_id).await;
        assert_eq!(
            blob.as_deref(),
            Some(""),
            "case {:?}: expected an empty passwordData, got {blob:?}",
            row.case
        );
        assert_eq!(
            timestamp, None,
            "case {:?}: expected no timestamp for a password that does not exist, got \
             {timestamp:?}",
            row.case
        );
    }

    // And no two machines publish one password: the secret is the instance's own.
    assert!(
        published.len() >= 2,
        "the table must publish more than one blob, got {}",
        published.len()
    );
    assert_ne!(
        published[0].1, published[1].1,
        "case {:?} and case {:?} must publish different blobs",
        published[0].0, published[1].0
    );
}

/// `blob` as the ciphertext bytes its base64 text carries, or a panic naming the case when it
/// is not base64 at all — the blob a client feeds to its decryption tool.
fn decoded(case: &str, blob: &str) -> Vec<u8> {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD
        .decode(blob)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: passwordData must be base64 text, got {blob:?} ({error})")
        })
}

/// The same rule over an AMI AMAZON PUBLISHES rather than one the suite wrote, launched the way
/// a client launches one: into a subnet of a VPC of its own, naming the key pair it keeps the
/// private half of. A Linux instance of the SAME key pair in the SAME subnet is the negative
/// control beside it — the two differ in the platform of their image and in nothing else.
#[tokio::test]
async fn a_published_windows_image_publishes_password_data_too() {
    let (router, engine) = super::ec2_query::emulator();
    drop(engine);
    let windows = published_image(&router, "platform", IMAGE_PLATFORM_WINDOWS).await;
    let linux = published_image(&router, "name", "al2023-ami-*-x86_64").await;
    let subnet = private_subnet(&router).await;

    create_key_pair(&router, "published-windows-rsa", "rsa").await;
    let mut launched = Vec::new();
    for (case, image_id, publishes) in [
        ("a published Windows Server image", &windows, true),
        ("a published Amazon Linux image", &linux, false),
    ] {
        let mut params = vec![
            p("ImageId", image_id.as_str()),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("KeyName", "published-windows-rsa"),
            p("SubnetId", subnet.as_str()),
            p("InstanceType", INSTANCE_TYPE),
        ];
        params.extend(super::ec2_query::launch_type_for_image(&router, REGION, case, image_id).await);
        let (status, body) = api(&router, "RunInstances", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: RunInstances into {subnet} must succeed, got {status}: {body}"
        );
        let instance_id = element(&body, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: RunInstances reports an instance id: {body}"));
        launched.push((case, instance_id, publishes));
    }

    for (case, instance_id, publishes) in &launched {
        if *publishes {
            let (blob, _) = published_password_data(&router, case, instance_id).await;
            assert_eq!(
                decoded(case, &blob).len(),
                block_bytes(),
                "case {case:?}: expected exactly one {}-byte RSA block, got {} bytes",
                block_bytes(),
                decoded(case, &blob).len()
            );
        } else {
            let (blob, timestamp) = password_data(&router, case, instance_id).await;
            assert_eq!(
                (blob.as_deref(), timestamp),
                (Some(""), None),
                "case {case:?}: a non-Windows instance of the same key pair publishes nothing"
            );
        }
    }
}

/// The instance type the issue's client launches, which is also a type every published x86-64
/// image of the catalog runs.
const INSTANCE_TYPE: &str = "t3.large";

/// The id of one image Amazon publishes that the filter `(name, value)` selects.
async fn published_image(router: &MultiServiceRouter, name: &str, value: &str) -> String {
    let (status, body) = api(
        router,
        "DescribeImages",
        &[
            p("Owner.1", "amazon"),
            p("Filter.1.Name", name),
            p("Filter.1.Value.1", value),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeImages for {name}={value:?} must answer, got {status}: {body}"
    );
    element(&body, "imageId").unwrap_or_else(|| {
        panic!("the published catalog must hold an image with {name}={value:?}, got {body}")
    })
}

/// A subnet of a VPC of the account's own, with no route to the internet — the subnet the
/// issue's client launches into.
async fn private_subnet(router: &MultiServiceRouter) -> String {
    let (status, body) = api(router, "CreateVpc", &[p("CidrBlock", "10.20.0.0/16")]).await;
    assert_eq!(status, 200, "CreateVpc must succeed, got {status}: {body}");
    let vpc_id = element(&body, "vpcId")
        .unwrap_or_else(|| panic!("CreateVpc reports a VPC id: {body}"));
    let (status, body) = api(
        router,
        "CreateSubnet",
        &[p("VpcId", vpc_id.as_str()), p("CidrBlock", "10.20.1.0/24")],
    )
    .await;
    assert_eq!(status, 200, "CreateSubnet must succeed, got {status}: {body}");
    element(&body, "subnetId").unwrap_or_else(|| panic!("CreateSubnet reports a subnet id: {body}"))
}
