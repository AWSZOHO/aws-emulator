// SPDX-License-Identifier: CC0-1.0

//! How EC2 NAMES the member a request gave in its parameter-dependency refusal, driven over
//! the wire the service actually speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! THE RULE: a request that names a value only meaningful together with another member the
//! request left out is refused `InvalidParameterDependency` (HTTP 400) with one sentence —
//! `The parameter <given> requires the parameter <left out> to be set.` — whose only
//! per-surface part is how it WRITES the member the request gave: the volume-create surface
//! writes it in square brackets, every other surface of this service writes it bare. Nothing
//! else of the request enters the sentence, and nothing is created for it.
//!
//! The rows span what the rule generalises over: WHICH surface answers (a volume create, an
//! image import, a snapshot import — the operations that take the key/encryption pair without
//! a stored source to name), the FORM the rejected member's value takes (a key id, a key ARN,
//! an alias), and HOW the request left the other member out (absent, or present and false).
//! None of those changes the sentence, so no row is the specification; the half of the rule
//! that is NOT a refusal — the pair given together — is asserted too, so the sentences cannot
//! come from a blanket refusal of the member.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::volume_lifecycle::{p, zone_name, REGION};

/// The error code EC2 answers a parameter that was given without the parameter it depends on.
const DEPENDENCY_CODE: &str = "InvalidParameterDependency";

/// The two members under test, as `CreateVolumeRequest$KmsKeyId` ("If KmsKeyId is specified,
/// the encrypted state must be true") and the same pair on the import operations declare them.
const GIVEN_MEMBER: &str = "KmsKeyId";
const LEFT_OUT_MEMBER: &str = "Encrypted";

/// Three of the four forms a key reference takes ("key ID, key alias, key ARN, alias ARN"),
/// spelled out here so no row depends on the handler's own reading of one.
const A_KEY_ID: &str = "1234abcd-12ab-34cd-56ef-1234567890ab";
const AN_ALIAS: &str = "alias/aws/ebs";

/// EC2's whole sentence, with the member the request gave written as `given_as_named` — the
/// text is spelled out here rather than imported from the service crate, so a wrong constant
/// in the implementation cannot make this suite pass.
fn dependency_sentence(given_as_named: &str) -> String {
    format!("The parameter {given_as_named} requires the parameter {LEFT_OUT_MEMBER} to be set.")
}

/// A key ARN of this endpoint's Region and account.
fn key_arn() -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:key/{A_KEY_ID}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One surface under test: the operation, the parameters it needs BESIDE the pair, and how it
/// writes the member the request gave.
type Surface = (&'static str, Vec<(String, String)>, String);

/// The parameters each operation under test needs BESIDE the pair, and how it writes the
/// member the request gave.
///
/// RECORDED: the volume create brackets that member, the imports name it bare — one fact per
/// surface, which is why it is a row of this table rather than a branch in the sentence.
fn surfaces() -> Vec<Surface> {
    vec![
        (
            "CreateVolume",
            vec![p("AvailabilityZone", zone_name(0)), p("Size", "8")],
            format!("[{GIVEN_MEMBER}]"),
        ),
        ("ImportImage", Vec::new(), GIVEN_MEMBER.to_string()),
        ("ImportSnapshot", Vec::new(), GIVEN_MEMBER.to_string()),
    ]
}

#[tokio::test]
async fn the_parameter_dependency_sentence_names_the_given_member_as_its_surface_does() {
    let router = emulator();
    let key_arn = key_arn();

    for (action, beside, given_as_named) in surfaces() {
        let expected = dependency_sentence(&given_as_named);
        for key in [A_KEY_ID, key_arn.as_str(), AN_ALIAS] {
            for (how, left_out) in [
                ("with the encryption member absent", None),
                ("with the encryption member false", Some("false")),
            ] {
                let case = format!("{action} naming the key {key:?} {how}");
                let mut params = beside.clone();
                params.push(p(GIVEN_MEMBER, key));
                if let Some(value) = left_out {
                    params.push(p(LEFT_OUT_MEMBER, value));
                }
                let (status, body) = call(&router, REGION, action, &params).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: a parameter dependency is a 400, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    DEPENDENCY_CODE,
                    "case {case:?}: expected {DEPENDENCY_CODE}, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    expected,
                    "case {case:?}: expected {expected:?}, got {body}"
                );
            }
        }
    }

    // Nothing was created by any of the refused calls: the refusal is about the request.
    let (status, body) = call(&router, REGION, "DescribeVolumes", &[]).await;
    assert_eq!(
        status, 200,
        "DescribeVolumes must answer 200, got {status} with {body}"
    );
    assert!(
        element(&body, "volumeId").is_none(),
        "a refused CreateVolume must leave no volume behind, got {body}"
    );

    // The other half of the rule: the pair given TOGETHER is served, so the sentence belongs to
    // the member that was left out rather than to the member that was given.
    let (status, body) = call(
        &router,
        REGION,
        "CreateVolume",
        &[
            p("AvailabilityZone", zone_name(0)),
            p("Size", "8"),
            p(GIVEN_MEMBER, A_KEY_ID),
            p(LEFT_OUT_MEMBER, "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the pair given together is served, got {status} with {body}"
    );
    assert_eq!(
        element(&body, "kmsKeyId").as_deref(),
        Some(A_KEY_ID),
        "the stored volume carries the key it was created under, got {body}"
    );
}
