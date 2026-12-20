// SPDX-License-Identifier: CC0-1.0

//! WHICH CLASS the Windows fast launch operations refuse an `ImageId` that resolves to no image
//! with — driven over the wire the service speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! The RULE asserted here, over a table of unresolvable ids and over EVERY operation of the
//! family: **an operation of the EC2 Fast Launch family resolves the image id a request names
//! as part of its OWN request validation, so an id that resolves to no image the calling
//! account can see in the Region it asked in is refused HTTP 400 `InvalidRequest` with that
//! family's sentence — `Can't <the call>. Image ID: <the id the request sent> is not valid.` —
//! rather than with EC2's shared AMI-lookup refusal `InvalidAMIID.NotFound`; and nothing is
//! stored.**
//!
//! Why it matters: a client branching on the code has to tell "this is not a valid Fast Launch
//! request" (permanent, surfaced to the operator together with the Fast Launch explanation)
//! from "this AMI id does not exist" (which callers commonly treat as image propagation and
//! retry, or route into AMI-cleanup logic). The second answer sends it down the wrong branch.
//!
//! The rows differ along what the rule generalises over: HOW the id fails to resolve (the
//! all-zero placeholder, a long-form id of the right shape nothing holds, a retired short-form
//! id, an image of another account this one cannot see, and an image of the account that
//! ANOTHER Region holds — an AMI being a resource of one Region) and WHICH operation names it,
//! each answering the clause AWS words for the call it refuses. The other side of the rule is
//! asserted too: an image the account CAN see in this Region is served by every one of them.

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, IMAGE_PLATFORM_WINDOWS, INVALID_REQUEST, ImageSpec,
    PLATFORM_DETAILS_WINDOWS, USAGE_OPERATION_WINDOWS, WINDOWS_ROOT_DEVICE_NAME,
    WINDOWS_ROOT_VOLUME_SIZE,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements, error_code, error_message};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// Another Region, which holds one Windows AMI of this same account.
const OTHER_REGION: &str = "eu-west-1";

/// Another account, which keeps one private Windows AMI.
const PARTNER_ACCOUNT: &str = "111122223333";

/// The all-zero long-form AMI id every client reaches for as a placeholder: the mint counts
/// from one, so no image can ever be stored under it.
const ALL_ZERO_IMAGE_ID: &str = "ami-00000000000000000";

/// A long-form AMI id of the right printed shape that no image of this account is stored under.
const UNKNOWN_LONG_IMAGE_ID: &str = "ami-0ffffffffffffffff";

/// A SHORT-form AMI id — the retired eight-digit form, which EC2 still reads — that no image is
/// stored under.
const UNKNOWN_SHORT_IMAGE_ID: &str = "ami-1a2b3c4d";

/// The operations of the family, each with the clause it names itself by in a refusal: the
/// wording is spelled out here rather than taken from the emulator's own constants, so this
/// suite pins AWS's sentence and not the implementation's. The recorded refusal of the enable
/// carries `Can't enable EC2 Fast Launch. Image ID: <id> is not valid.`; the other two name
/// their own call in the same clause, the way the family's non-Windows refusals do.
const CALLS: [(&str, &str, &str); 3] = [
    ("EnableFastLaunch", "ImageId", "enable EC2 Fast Launch"),
    ("DisableFastLaunch", "ImageId", "disable EC2 Fast Launch"),
    (
        "DescribeFastLaunchImages",
        "ImageId.1",
        "describe EC2 Fast Launch images",
    ),
];

/// A Windows AMI as a register operation would store one, in the Region named.
fn windows_spec(name: &str, region: Option<&str>) -> ImageSpec {
    ImageSpec {
        name: name.to_string(),
        platform: Some(IMAGE_PLATFORM_WINDOWS.to_string()),
        platform_details: PLATFORM_DETAILS_WINDOWS.to_string(),
        usage_operation: USAGE_OPERATION_WINDOWS.to_string(),
        root_device_name: WINDOWS_ROOT_DEVICE_NAME.to_string(),
        root_volume_size: WINDOWS_ROOT_VOLUME_SIZE,
        region: region.map(str::to_string),
        ..ImageSpec::default()
    }
}

/// One call of the family, naming one image through the member that operation takes.
async fn api(
    router: &MultiServiceRouter,
    action: &str,
    member: &str,
    image_id: &str,
) -> (u16, String) {
    call(
        router,
        REGION,
        action,
        &[(member.to_string(), image_id.to_string())],
    )
    .await
}

/// How many fast launch configurations the store holds.
fn stored_count(engine: &engine::InMemoryEngine) -> usize {
    engine.state::<Ec2State>().lock().fast_launch_images.len()
}

/// RULE: an `ImageId` that resolves to no image the account can see here is refused
/// `InvalidRequest` with the family's sentence naming the call and the id, by every operation of
/// the family, and nothing is stored.
#[tokio::test]
async fn an_image_id_that_resolves_to_nothing_is_refused_as_an_invalid_fast_launch_request() {
    let (router, engine) = super::ec2_query::emulator();

    // (case, the id the row names)
    let rows: Vec<(&str, String)> = {
        let state = engine.state::<Ec2State>();
        let mut guard = state.lock();
        vec![
            (
                "the all-zero placeholder id",
                ALL_ZERO_IMAGE_ID.to_string(),
            ),
            (
                "a long-form id of the right shape nothing holds",
                UNKNOWN_LONG_IMAGE_ID.to_string(),
            ),
            (
                "a short-form id nothing holds",
                UNKNOWN_SHORT_IMAGE_ID.to_string(),
            ),
            (
                "a private Windows AMI of another account",
                guard.insert_image(ImageSpec {
                    owner_id: PARTNER_ACCOUNT.to_string(),
                    ..windows_spec("partner-private-windows", Some(REGION))
                }),
            ),
            (
                "a Windows AMI of the account that another Region holds",
                guard.insert_image(windows_spec("other-region-windows", Some(OTHER_REGION))),
            ),
        ]
    };

    for (case, image_id) in &rows {
        for (action, member, phrase) in CALLS {
            let expected = format!("Can't {phrase}. Image ID: {image_id} is not valid.");
            let (status, body) = api(&router, action, member, image_id).await;
            assert_eq!(
                status, 400,
                "case {case:?} on {action}: expected HTTP 400, got {status} with {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, INVALID_REQUEST,
                "case {case:?} on {action}: expected {INVALID_REQUEST}, got {code:?} in {body}"
            );
            let message = error_message(&body);
            assert_eq!(
                message, expected,
                "case {case:?} on {action}: expected {expected:?}, got {message:?}"
            );
            assert_eq!(
                stored_count(&engine),
                0,
                "case {case:?} on {action}: a refused request stores no configuration, got {body}"
            );
        }
    }
}

/// RULE, the other side: the refusal is about RESOLUTION — an image the account can see in the
/// Region it asked in is served by every operation of the family, so the sentence above cannot
/// be a blanket answer.
#[tokio::test]
async fn an_image_the_account_can_see_here_is_served_by_every_call_of_the_family() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = engine
        .state::<Ec2State>()
        .lock()
        .insert_image(windows_spec("fast-launch-windows", Some(REGION)));

    let case = "an enable of a Windows AMI of this Region";
    let (status, body) = api(&router, "EnableFastLaunch", "ImageId", &image_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the enable to be served, got {status} with {body}"
    );

    let case = "a describe naming that AMI";
    let (status, body) = api(&router, "DescribeFastLaunchImages", "ImageId.1", &image_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the report to be served, got {status} with {body}"
    );
    assert_eq!(
        elements(&body, "imageId"),
        vec![image_id.clone()],
        "case {case:?}: the report must carry the configuration the enable stored, got {body}"
    );

    let case = "a disable of that AMI";
    let (status, body) = api(&router, "DisableFastLaunch", "ImageId", &image_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the disable to be served, got {status} with {body}"
    );
}
