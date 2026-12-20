// SPDX-License-Identifier: CC0-1.0

//! What `CreateModel` does with the CONTAINER IMAGE each of its containers names — driven end
//! to end over the real wire path, with SageMaker, Amazon ECR and IAM mounted on ONE shared
//! engine the way the production router mounts every service, so what is asserted is what a
//! client sees.
//!
//! THE RULE UNDER TEST: before a hosting registration stores anything it resolves each
//! container's image in the Amazon ECR registry the path addresses and settles the pull its
//! execution role would make of it — so an image the repository holding it answers to nothing
//! for is refused 400 `ValidationException` with `Requested image <image> not found.`, and an
//! image no document in force lets that role pull is refused 400 `ValidationException` with
//! `Role <role> cannot pull <image>. Ensure that the role exists and the image was granted pull
//! permission.`; in both cases NOTHING is created, so `DescribeModel` on the refused name
//! answers `Could not find model "<name>".`. Only what the registry and the documents ANSWERED
//! refuses: an image that is there and a pull nothing withholds are registered and read back.
//!
//! The rows span what the rule generalises over: how the reference names the image inside the
//! repository (a tag the repository holds, a tag it does not, a digest nothing was pushed
//! under), which registry the path addresses (this account's, another account's, none at all),
//! whether this registry holds the repository, WHERE the grant that permits the pull comes from
//! (the role's own identity policy, the repository's own resource-based policy, neither, or an
//! explicit `Deny` in the repository's policy beside an identity allow), whether a role is named
//! at all, and which container of a multi-container model carries the offending image.

use serde_json::{json, Value};

use crate::image_digest_from_registry::{registry, Emulator, ACCOUNT, REGION};
use crate::model_artifact_admission::{error_code, message};

/// The service principal a SageMaker execution role's trust document admits.
const SERVICE_PRINCIPAL: &str = service_com_amazonaws_sagemaker_sagemaker::state::SERVICE_PRINCIPAL;

/// IAM's own `awsQuery` version, as a client sends it.
const IAM_VERSION: &str = "2010-05-08";

/// The repository the role's identity policy names and the image under test is pushed to.
const HELD: &str = "inference";

/// A repository the role's identity policy does NOT name, holding an image of its own.
const OUT_OF_SCOPE: &str = "outside";

/// A repository the role's identity policy names and whose own policy explicitly DENIES the
/// role the pull.
const DENIED: &str = "denied";

/// A repository the role's identity policy does not name and whose own policy ALLOWS the role
/// the pull, which is the other document a pull may be granted by.
const SHARED: &str = "shared";

/// The tag every repository above holds its image under.
const HELD_TAG: &str = "v1";

/// A well-formed content digest nothing is pushed under, so a reference pinning it names no
/// image of a repository that is here.
fn unpushed_digest() -> String {
    format!("sha256:{}", "0123abcd".repeat(8))
}

/// The pull actions a client grants a SageMaker execution role on a repository: the manifest,
/// the layer download and the layer availability check Amazon ECR documents a pull as making.
fn pull_actions() -> Value {
    json!([
        "ecr:BatchCheckLayerAvailability",
        "ecr:GetDownloadUrlForLayer",
        "ecr:BatchGetImage",
    ])
}

/// The ARN a repository of this account's registry carries.
fn repository_arn(name: &str) -> String {
    format!("arn:aws:ecr:{REGION}:{ACCOUNT}:repository/{name}")
}

/// The ARN a role of this account carries.
fn role_arn(role_name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{role_name}")
}

/// A trust document admitting `principal` to assume the role.
fn trust_for(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// A repository policy with one statement over the pull actions: no `Resource` element, which
/// is what Amazon ECR holds for a repository's own policy.
fn repository_policy(effect: &str, principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": { "AWS": principal },
            "Action": pull_actions(),
        }],
    })
    .to_string()
}

/// A `PrimaryContainer` naming `image`.
fn container(image: &str) -> Value {
    json!({ "Image": image })
}

/// What a row expects of the registration.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Expected {
    /// The registration is served and reads back.
    Registered,
    /// The registration is refused because the registry answers to nothing for the image.
    NotFound,
    /// The registration is refused because no document in force permits the role the pull.
    NotAuthorized,
}

/// One row: the image a model's container names, whether the registration names the execution
/// role, and what the registration must answer.
struct Row {
    case: &'static str,
    /// The image the primary container names.
    image: String,
    /// Whether the registration names the execution role under test.
    with_role: bool,
    expected: Expected,
}

/// The table (the module docs state what the rows span).
fn rows() -> Vec<Row> {
    let registry = registry();
    vec![
        Row {
            case: "the tag the repository holds, with the role granted the pull on it",
            image: format!("{registry}/{HELD}:{HELD_TAG}"),
            with_role: true,
            expected: Expected::Registered,
        },
        Row {
            case: "a tag the repository does not hold",
            image: format!("{registry}/{HELD}:candidate"),
            with_role: true,
            expected: Expected::NotFound,
        },
        Row {
            case: "a digest nothing was pushed under",
            image: format!("{registry}/{HELD}@{}", unpushed_digest()),
            with_role: true,
            expected: Expected::NotFound,
        },
        Row {
            case: "a tag the repository does not hold, with no execution role named",
            image: format!("{registry}/{HELD}:candidate"),
            with_role: false,
            expected: Expected::NotFound,
        },
        Row {
            case: "an image in a repository the role's policy does not name",
            image: format!("{registry}/{OUT_OF_SCOPE}:{HELD_TAG}"),
            with_role: true,
            expected: Expected::NotAuthorized,
        },
        Row {
            case: "a repository policy denying the role beside an identity allow",
            image: format!("{registry}/{DENIED}:{HELD_TAG}"),
            with_role: true,
            expected: Expected::NotAuthorized,
        },
        Row {
            case: "a repository policy allowing the role, with no identity grant on it",
            image: format!("{registry}/{SHARED}:{HELD_TAG}"),
            with_role: true,
            expected: Expected::Registered,
        },
        Row {
            case: "an image in a repository the role may not pull, with no role named",
            image: format!("{registry}/{OUT_OF_SCOPE}:{HELD_TAG}"),
            with_role: false,
            expected: Expected::Registered,
        },
        Row {
            case: "a repository this registry does not hold at all",
            image: format!("{registry}/never-pushed:{HELD_TAG}"),
            with_role: true,
            expected: Expected::Registered,
        },
        Row {
            case: "another account's registry",
            image: format!("210987654321.dkr.ecr.{REGION}.amazonaws.com/{HELD}:candidate"),
            with_role: true,
            expected: Expected::Registered,
        },
        Row {
            case: "a registry that is no Amazon ECR registry",
            image: format!("registry.example.com/{HELD}:candidate"),
            with_role: true,
            expected: Expected::Registered,
        },
        Row {
            case: "a bare repository naming no registry at all",
            image: format!("{HELD}:candidate"),
            with_role: true,
            expected: Expected::Registered,
        },
    ]
}

/// Hold `role_name` in IAM with `document` as its inline permissions policy, and answer its ARN.
async fn given_role(emulator: &Emulator, case: &str, role_name: &str, document: &Value) -> String {
    emulator
        .query(
            case,
            "iam",
            IAM_VERSION,
            "CreateRole",
            &[
                ("RoleName", role_name.to_string()),
                ("AssumeRolePolicyDocument", trust_for(SERVICE_PRINCIPAL)),
            ],
        )
        .await;
    emulator
        .query(
            case,
            "iam",
            IAM_VERSION,
            "PutRolePolicy",
            &[
                ("RoleName", role_name.to_string()),
                ("PolicyName", "ecr-pull".to_string()),
                ("PolicyDocument", document.to_string()),
            ],
        )
        .await;
    role_arn(role_name)
}

/// Push one image to each repository the table reads, and attach the two repository policies the
/// rows vary the grant's source with.
async fn given_registry(emulator: &Emulator, case: &str, role: &str) {
    for repository in [HELD, OUT_OF_SCOPE, DENIED, SHARED] {
        emulator
            .push_image(case, repository, HELD_TAG, repository)
            .await;
    }
    for (repository, effect) in [(DENIED, "Deny"), (SHARED, "Allow")] {
        let (status, answered) = emulator
            .ecr_call(
                "SetRepositoryPolicy",
                &json!({
                    "repositoryName": repository,
                    "policyText": repository_policy(effect, role),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the {effect} policy of {repository} must be stored, got {status} \
             with {answered}"
        );
        // The policy is in force only once the registry reports it, which is what the client
        // confirming a propagation looks at.
        let read = emulator
            .ecr(
                case,
                "GetRepositoryPolicy",
                &json!({ "repositoryName": repository }),
            )
            .await;
        let held = read.get("policyText").and_then(Value::as_str).unwrap_or("");
        assert!(
            held.contains(role) && held.contains(effect),
            "case {case:?}: GetRepositoryPolicy must report the {effect} for {role}, got {read}"
        );
    }
}

/// RULE: a hosting registration resolves each container's image in the Amazon ECR registry its
/// path addresses and settles the pull its execution role would make of it before anything is
/// stored — refusing an image the repository holding it answers to nothing for, and one no
/// document in force lets that role pull, and registering everything neither the registry nor
/// the documents refuse.
#[tokio::test]
async fn create_model_resolves_and_authorizes_each_container_image() {
    let emulator = Emulator::new();
    let identity = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": pull_actions(),
            "Resource": [repository_arn(HELD), repository_arn(DENIED)],
        }],
    });
    let role = given_role(&emulator, "the role under test", "pullrole", &identity).await;
    given_registry(&emulator, "the registry under test", &role).await;

    for (index, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            image,
            with_role,
            expected,
        } = row;
        let name = format!("imagemodel{index}");
        let mut body = json!({ "ModelName": name, "PrimaryContainer": container(&image) });
        if with_role {
            body["ExecutionRoleArn"] = json!(role);
        }
        let (status, answered) = emulator.sagemaker_as("AKIDEXAMPLE", "CreateModel", &body).await;
        let (read_status, read) = emulator
            .sagemaker_as("AKIDEXAMPLE", "DescribeModel", &json!({ "ModelName": name }))
            .await;

        let expected_message = match expected {
            Expected::Registered => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: nothing the registry or the documents answered withholds \
                     this pull, so the registration must be served, got {status} with {answered}"
                );
                let minted = format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model/{name}");
                assert_eq!(
                    answered.get("ModelArn").and_then(Value::as_str),
                    Some(minted.as_str()),
                    "case {case:?}: the answer must carry the minted ModelArn, got {answered}"
                );
                assert_eq!(
                    read_status, 200,
                    "case {case:?}: the served registration must read back, got {read_status} \
                     with {read}"
                );
                assert_eq!(
                    read.pointer("/PrimaryContainer/Image").and_then(Value::as_str),
                    Some(image.as_str()),
                    "case {case:?}: DescribeModel must report the image the create named, got \
                     {read}"
                );
                continue;
            }
            Expected::NotFound => format!("Requested image {image} not found."),
            Expected::NotAuthorized => format!(
                "Role {role} cannot pull {image}. Ensure that the role exists and the image was \
                 granted pull permission."
            ),
        };
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?}: the registration must be refused, got {status} with {answered}"
        );
        assert_eq!(
            message(&answered),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {:?}",
            message(&answered)
        );
        assert_eq!(
            (read_status, message(&read).as_str()),
            (400, format!("Could not find model \"{name}\".").as_str()),
            "case {case:?}: a refused registration must store nothing, got {read_status} with \
             {read}"
        );
    }
}

/// RULE: the refusal names the FIRST container image of the request the registry or the
/// documents answer against, in the order the request carries them — so a pipeline whose later
/// container names an image that is not there is refused for that image, and a pipeline whose
/// every image resolves is registered.
#[tokio::test]
async fn a_pipeline_is_refused_for_the_first_image_that_does_not_resolve() {
    let emulator = Emulator::new();
    let identity = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": pull_actions(),
            "Resource": [repository_arn(HELD), repository_arn(DENIED)],
        }],
    });
    let role = given_role(&emulator, "the pipeline role", "pipelinerole", &identity).await;
    given_registry(&emulator, "the pipeline registry", &role).await;
    let registry = registry();
    let held = format!("{registry}/{HELD}:{HELD_TAG}");
    let absent = format!("{registry}/{HELD}:candidate");
    let unpullable = format!("{registry}/{OUT_OF_SCOPE}:{HELD_TAG}");

    // (case, the images the containers name, the image the refusal must name)
    let rows: Vec<(&str, Vec<&String>, Option<&String>)> = vec![
        ("every image resolves", vec![&held, &held], None),
        ("the second image is not there", vec![&held, &absent], Some(&absent)),
        (
            "the second image is one the role may not pull",
            vec![&held, &unpullable],
            Some(&unpullable),
        ),
        (
            "both later images fail, the first of them is named",
            vec![&held, &absent, &unpullable],
            Some(&absent),
        ),
    ];

    for (index, (case, images, offending)) in rows.into_iter().enumerate() {
        let name = format!("pipelinemodel{index}");
        let body = json!({
            "ModelName": name,
            "ExecutionRoleArn": role,
            "Containers": images.iter().map(|image| container(image)).collect::<Vec<Value>>(),
        });
        let (status, answered) = emulator.sagemaker_as("AKIDEXAMPLE", "CreateModel", &body).await;
        let Some(offending) = offending else {
            assert_eq!(
                status, 200,
                "case {case:?}: every image resolves, so the registration must be served, got \
                 {status} with {answered}"
            );
            continue;
        };
        assert_eq!(
            status, 400,
            "case {case:?}: the registration must be refused, got {status} with {answered}"
        );
        let answered_message = message(&answered);
        assert!(
            answered_message.contains(offending.as_str()),
            "case {case:?}: the refusal must name {offending:?}, got {answered_message:?}"
        );
        let (read_status, read) = emulator
            .sagemaker_as("AKIDEXAMPLE", "DescribeModel", &json!({ "ModelName": name }))
            .await;
        assert_eq!(
            (read_status, message(&read).as_str()),
            (400, format!("Could not find model \"{name}\".").as_str()),
            "case {case:?}: a refused registration must store nothing, got {read_status} with \
             {read}"
        );
    }
}
