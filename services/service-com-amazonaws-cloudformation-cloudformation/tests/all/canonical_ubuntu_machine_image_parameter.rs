// SPDX-License-Identifier: CC0-1.0

//! A stack whose machine image comes from the PUBLISHED Canonical Ubuntu Systems Manager
//! parameter, end to end over the awsQuery wire.
//!
//! RULE: a template parameter declared `AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>`
//! carries the NAME of a Parameter Store parameter, which CloudFormation reads before it
//! creates any resource — so a path AWS's own `/aws/service` hierarchy publishes resolves to
//! the AMI id published there and the stack deploys from it, while only a path nothing
//! publishes leaves the deployment with no value and is refused ("Unable to fetch parameters
//! [" … "] from parameter store for this account.", whose variable part is the path the
//! template named). The id the parameter resolves to is an image Amazon EC2 itself serves, so
//! the instance the stack creates reports exactly it.
//!
//! The rows differ along what the rule generalises over: the published release, which of the
//! two tokens the path names it by (its version number and its codename), the architecture and
//! the root-device form — and, for the refusal, HOW a path misses the catalog. The resolved
//! AMI ids are never written here: each is read off the parameter the deployment itself read,
//! and the image off Amazon EC2's own describe.
//!
//! Three services have to agree for any of it, all mounted on the one engine this crate's
//! harness builds: CloudFormation resolves the template parameter, AWS Systems Manager answers
//! the published path, and Amazon EC2 serves the image and the launch.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::create_creating_change_set;
use crate::stack_lifecycle::{
    create_stack, describe_stack, ec2, is_service_assigned_id, router_with_engine,
    wait_for_the_transition, xml_blocks, xml_text, xml_texts,
};

/// The logical id of the instance every template below declares.
const INSTANCE: &str = "TheInstance";

/// The logical id of its image parameter.
const IMAGE_PARAMETER: &str = "ImageId";

/// How many reads a row gives a stack to reach its terminal status in: a stack is owed that
/// status once the services that own its resources report them ready, which only a read asks
/// them about, so a client polls — which is what this is.
const POLL_ATTEMPTS: usize = 20;

/// The published path a Canonical Ubuntu server build's id is read from:
/// `/aws/service/canonical/ubuntu/server/<release>/stable/current/<architecture>/hvm/<root
/// device>/ami-id`, where `release` is either token the release is published under.
///
/// SOURCE: the path form Canonical publishes an Ubuntu AMI id under, which is what
/// `MachineImage.fromSsmParameter` and an `AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>`
/// template parameter name.
fn ubuntu_image_path(release: &str, architecture: &str, root_device: &str) -> String {
    format!(
        "/aws/service/canonical/ubuntu/server/{release}/stable/current/{architecture}/hvm/\
         {root_device}/ami-id"
    )
}

/// One published path to deploy from.
struct Row {
    case: &'static str,
    /// The release token the path names the release by.
    release: &'static str,
    /// The architecture token the path carries.
    architecture: &'static str,
    /// The root-device form the path carries.
    root_device: &'static str,
    /// An instance type of the architecture that path names: an instance runs the machine code
    /// its AMI holds, so a launch from a 64-bit Arm image names an Arm instance type.
    instance_type: &'static str,
}

/// The rows: the release a template pins by number, the same release pinned by codename, and a
/// newer release on the other architecture and the other root-device form.
const ROWS: &[Row] = &[
    Row {
        case: "the release pinned by its version number, 64-bit x86",
        release: "22.04",
        architecture: "amd64",
        root_device: "ebs-gp2",
        instance_type: "t3.micro",
    },
    Row {
        case: "the same release pinned by its codename",
        release: "jammy",
        architecture: "amd64",
        root_device: "ebs-gp2",
        instance_type: "t3.micro",
    },
    Row {
        case: "a newer release on 64-bit Arm and the current SSD form",
        release: "24.04",
        architecture: "arm64",
        root_device: "ebs-gp3",
        instance_type: "t4g.micro",
    },
];

/// The template a row deploys: an instance whose `ImageId` is a `Ref` to the SSM-typed
/// parameter, so the instance is created from the value Parameter Store holds rather than from
/// the path that addressed it.
fn template(path: &str, instance_type: &str) -> String {
    let declared: Value = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            IMAGE_PARAMETER: {
                "Type": "AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>",
                "Default": path,
            }
        },
        "Resources": {
            INSTANCE: {
                "Type": "AWS::EC2::Instance",
                "Properties": {
                    "ImageId": { "Ref": IMAGE_PARAMETER },
                    "InstanceType": instance_type,
                }
            }
        },
        "Outputs": {
            "InstanceId": { "Value": { "Ref": INSTANCE } }
        }
    });
    declared.to_string()
}

/// Read a stack until it reports a status no longer in progress, answering that read's body.
async fn poll_to_terminal(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let mut described = String::new();
    for _ in 0..POLL_ATTEMPTS {
        wait_for_the_transition().await;
        let (status, body) = describe_stack(router, stack_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks must answer 200, got {status} {body}"
        );
        described = body;
        if !xml_text(&described, "StackStatus")
            .unwrap_or_default()
            .ends_with("_IN_PROGRESS")
        {
            break;
        }
    }
    described
}

/// What the stack reports for its one parameter: `(ParameterValue, ResolvedValue)`.
fn reported_parameter(case: &str, described: &str) -> (String, String) {
    let block = xml_blocks(described, "Parameters")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the stack reports its parameters: {described}"));
    let entry = xml_blocks(&block, "member")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the stack reports one parameter: {described}"));
    (
        xml_text(&entry, "ParameterValue").unwrap_or_default(),
        xml_text(&entry, "ResolvedValue").unwrap_or_default(),
    )
}

/// RULE: every published Canonical Ubuntu path resolves, so the stack reaches
/// `CREATE_COMPLETE`, reports the path as its parameter's value and the AMI id as its resolved
/// value, and the instance Amazon EC2 holds for it runs exactly that image.
#[tokio::test]
async fn a_published_ubuntu_image_path_deploys_the_image_it_resolves_to() {
    let (router, _engine) = router_with_engine();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let path = ubuntu_image_path(row.release, row.architecture, row.root_device);
        let stack_name = format!("ubuntu-image-row-{index}");
        let (status, body) = create_stack(
            &router,
            &stack_name,
            &template(&path, row.instance_type),
            &[],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must accept the template, got {status} {body}"
        );

        let described = poll_to_terminal(&router, case, &stack_name).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to deploy from {path}, got {described}"
        );

        let (value, resolved) = reported_parameter(case, &described);
        assert_eq!(
            value, path,
            "case {case:?}: the stack reports the path it addressed, got {value:?}"
        );
        assert!(
            is_service_assigned_id(&resolved, "ami"),
            "case {case:?}: expected the path to resolve to an AMI id, got {resolved:?}"
        );

        // The instance the stack created runs that very image, read off Amazon EC2 itself —
        // which is what makes the resolved id an AMI the account can really launch.
        let instance_id = xml_texts(&described, "OutputValue")
            .into_iter()
            .next()
            .unwrap_or_default();
        assert!(
            is_service_assigned_id(&instance_id, "i"),
            "case {case:?}: expected the stack to publish an instance id, got {instance_id:?}"
        );
        let (read_status, reported) =
            ec2(&router, "DescribeInstances", &[("InstanceId.1", &instance_id)]).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: expected Amazon EC2 to hold {instance_id}, got {read_status} \
             {reported}"
        );
        assert_eq!(
            xml_text(&reported, "imageId").as_deref(),
            Some(resolved.as_str()),
            "case {case:?}: expected the instance to run the resolved image, got {reported}"
        );

        // And the image itself is one Amazon EC2 describes, of the architecture the path named.
        let (image_status, image) =
            ec2(&router, "DescribeImages", &[("ImageId.1", &resolved)]).await;
        assert_eq!(
            image_status, 200,
            "case {case:?}: expected DescribeImages to serve {resolved}, got {image_status} \
             {image}"
        );
        let architecture = if row.architecture == "arm64" {
            "arm64"
        } else {
            "x86_64"
        };
        assert_eq!(
            xml_text(&image, "architecture").as_deref(),
            Some(architecture),
            "case {case:?}: expected the image of the architecture the path names, got {image}"
        );
    }
}

/// RULE (the contrast the refusal is about): a change set — the planning call CloudFormation
/// resolves an SSM-typed parameter in before it writes anything — is refused only for a path
/// nothing publishes, and its sentence names that path; a published path is planned without
/// complaint.
#[tokio::test]
async fn only_an_unpublished_path_is_refused_by_the_plan() {
    let (router, _engine) = router_with_engine();

    let published = ubuntu_image_path("22.04", "amd64", "ebs-gp2");
    let (status, body) = create_creating_change_set(
        &router,
        "ubuntu-image-plan",
        "ubuntu-image-change-set",
        &template(&published, "t3.micro"),
    )
    .await;
    assert_eq!(
        status, 200,
        "a published path must be planned without complaint, got {status} {body}"
    );

    // Every form a path that publishes nothing takes: an unreleased version number, a codename
    // of no release, an architecture no build is published for, and a root-device form that
    // release is not published for.
    let rows: &[(&str, String)] = &[
        (
            "a release Canonical never published",
            ubuntu_image_path("37.04", "amd64", "ebs-gp2"),
        ),
        (
            "a codename of no release",
            ubuntu_image_path("fictional", "amd64", "ebs-gp2"),
        ),
        (
            "an architecture no build of that release is published for",
            ubuntu_image_path("22.04", "sparc64", "ebs-gp2"),
        ),
        (
            "a root-device form that release is not published for",
            ubuntu_image_path("20.04", "amd64", "ebs-gp3"),
        ),
    ];

    for (index, (case, path)) in rows.iter().enumerate() {
        let stack_name = format!("ubuntu-image-absent-{index}");
        let (status, body) = create_creating_change_set(
            &router,
            &stack_name,
            &format!("ubuntu-image-absent-set-{index}"),
            &template(path, "t3.micro"),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a path nothing publishes must be refused, got {status} {body}"
        );
        let expected =
            format!("Unable to fetch parameters [{path}] from parameter store for this account.");
        assert!(
            body.contains(&expected),
            "case {case:?}: expected the refusal {expected:?}, got {body}"
        );
        // The refused plan created no stack.
        let (described_status, described) = describe_stack(&router, &stack_name).await;
        assert_eq!(
            described_status, 400,
            "case {case:?}: the refused plan must have created no stack, got \
             {described_status} {described}"
        );
    }
}
