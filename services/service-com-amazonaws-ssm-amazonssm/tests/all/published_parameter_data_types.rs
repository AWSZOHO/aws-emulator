// SPDX-License-Identifier: CC0-1.0

//! What a published parameter's `DataType` says about its VALUE, end to end over the front
//! door.
//!
//! RULE under test: "the data type of the parameter, such as `text`, `aws:ec2:image`, or
//! `json`. The default is `text`" (`smithy_query(query="doc", shape="Parameter",
//! member="DataType")`) — so a parameter AWS publishes whose value is the IDENTIFIER OF A
//! RESOURCE carries that resource's data type, and one whose value is a fact published beside
//! it carries the default. The identifier this catalog publishes today is an Amazon EC2 image
//! id, which is the data type whose value "is in the required format … and that the specified
//! AMI is available in your Amazon Web Services account"
//! (`smithy_query(query="doc", shape="PutParameterRequest", member="DataType")`): a client
//! branches on the member to decide whether a value has to be revalidated against the image
//! catalog, so a published AMI alias reported as free text cannot be told apart from a plain
//! string parameter.
//!
//! Every case goes through the wire a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body for Parameter Store, and an
//! `ec2Query` form POST for the Amazon EC2 read that proves the image-typed value names an
//! image that service really serves (`OPERATIONS.md`, "Wire protocol"). Nothing reaches into a
//! state struct; the harness is this crate's own ([`super::public_parameter_catalog`]).
//!
//! The rows span what the rule generalises over — which service publishes the name (the Amazon
//! Linux and Windows AMI aliases, a container host's recommended-image hierarchy, a
//! Bottlerocket build, a Canonical Ubuntu build), which name form it publishes it under (an
//! alias leaf, an `image_id` leaf, an `ami-id` leaf) and whether the value is an identifier or
//! a fact — and the catalog-wide suite reads the rule off the whole published hierarchy rather
//! than off this table, so the two cannot disagree about what is published.

use serde_json::json;

use super::parameter_store::call;
use super::public_parameter_catalog::{
    describe_image, element, emulator, is_ami_id, names, published_data_type, read_published,
    recursive_listing, PUBLISHED_DATA_TYPE, PUBLISHED_IMAGE_DATA_TYPE, PUBLISHED_TYPE,
};

/// The hierarchy AWS publishes its own parameters in, as a client writes it.
const PUBLISHED_ROOT: &str = "/aws";

/// One published name to read, and what its value IS.
struct Published {
    /// What it is, for a case label.
    case: &'static str,
    /// The published name.
    name: &'static str,
    /// Whether its value is the identifier of an image rather than a fact published beside
    /// one.
    names_an_image: bool,
}

/// The published names the table below reads.
///
/// SOURCE: the namespaces this emulator's published catalog holds — the AMI aliases AWS
/// publishes an operating system's current build under (Amazon EC2 User Guide, "Use a Systems
/// Manager parameter instead of an AMI ID"), the `image_id` leaf and the facts published beside
/// it in a service's recommended-image hierarchy (Amazon ECS Developer Guide, "Retrieve Amazon
/// ECS-optimized AMI metadata"), and the Global Infrastructure reference data published in the
/// same hierarchy by nothing that owns an image at all.
const PUBLISHED: &[Published] = &[
    Published {
        case: "the Amazon Linux 2023 alias for 64-bit x86",
        name: "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64",
        names_an_image: true,
    },
    Published {
        case: "the same family on 64-bit Arm",
        name: "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64",
        names_an_image: true,
    },
    Published {
        case: "a Windows Server alias",
        name: "/aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base",
        names_an_image: true,
    },
    Published {
        case: "the image_id leaf of a container host's recommended-image hierarchy",
        name: "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id",
        names_an_image: true,
    },
    Published {
        case: "a Bottlerocket build's image_id leaf",
        name: "/aws/service/bottlerocket/aws-ecs-2/arm64/latest/image_id",
        names_an_image: true,
    },
    Published {
        case: "the ami-id leaf of a Canonical Ubuntu build",
        name: "/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp2/\
               ami-id",
        names_an_image: true,
    },
    // The contrast: published values that are FACTS, in a hierarchy that publishes an image
    // beside them and in one that publishes no image at all.
    Published {
        case: "the operating system a recommended image is built on",
        name: "/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/os",
        names_an_image: false,
    },
    Published {
        case: "the long name of a Region, published by nothing that owns an image",
        name: "/aws/service/global-infrastructure/regions/us-west-2/longName",
        names_an_image: false,
    },
];

/// RULE: each published name reports the data type of what its value IS — the image data type
/// for an identifier, the default for a fact — through the single read, and the metadata read
/// of the same name reports that very data type, so the two readers cannot disagree.
#[tokio::test]
async fn a_published_name_reports_the_data_type_of_its_value() {
    let router = emulator();

    for row in PUBLISHED {
        let case = row.case;
        let parameter = read_published(&router, row.name).await;
        let value = parameter["Value"].as_str().unwrap_or_default().to_string();
        let expected = if row.names_an_image {
            PUBLISHED_IMAGE_DATA_TYPE
        } else {
            PUBLISHED_DATA_TYPE
        };
        assert_eq!(
            is_ami_id(&value),
            row.names_an_image,
            "case {case:?}: expected {} an AMI id, got {value:?}",
            if row.names_an_image {
                "the value to be"
            } else {
                "the value not to be"
            }
        );
        assert_eq!(
            parameter["DataType"].as_str(),
            Some(expected),
            "case {case:?}: expected DataType {expected}, got {parameter}"
        );
        assert_eq!(
            parameter["Type"].as_str(),
            Some(PUBLISHED_TYPE),
            "case {case:?}: expected Type {PUBLISHED_TYPE}, got {parameter}"
        );

        // The metadata read reports no value, so its data type is the only thing that says
        // what the name resolves to: it must be the same one.
        let (status, described) = call(
            &router,
            "DescribeParameters",
            &json!({
                "ParameterFilters": [
                    { "Key": "Name", "Option": "Equals", "Values": [row.name] }
                ]
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeParameters, got {status} with \
             {described}"
        );
        let entries = described["Parameters"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            entries.len(),
            1,
            "case {case:?}: expected the published name to be described once, got {described}"
        );
        assert_eq!(
            entries[0]["DataType"].as_str(),
            Some(expected),
            "case {case:?}: expected the metadata read to report DataType {expected}, got {}",
            entries[0]
        );
    }
}

/// RULE, read off the CATALOG rather than off the table above: every published parameter whose
/// value is an image id carries the image data type and every other one carries the default —
/// so no published name of any namespace is reported as free text where its value is an
/// identifier, and none is reported as an image where its value is a fact.
#[tokio::test]
async fn the_whole_catalog_types_its_identifiers_and_its_facts() {
    let router = emulator();
    let catalog = recursive_listing(&router, "the whole published catalog", PUBLISHED_ROOT).await;
    assert!(
        catalog.len() > 1,
        "the catalog must publish more than one name for this to span, got {:?}",
        names(&catalog)
    );

    let mut images = 0_usize;
    let mut facts = 0_usize;
    for parameter in &catalog {
        let name = parameter["Name"].as_str().unwrap_or_default().to_string();
        let value = parameter["Value"].as_str().unwrap_or_default().to_string();
        let case = format!("published name {name}");
        let expected = published_data_type(&value);
        if is_ami_id(&value) {
            images += 1;
        } else {
            facts += 1;
        }
        assert_eq!(
            parameter["DataType"].as_str(),
            Some(expected),
            "case {case:?}: expected DataType {expected} for value {value:?}, got {parameter}"
        );
    }
    assert!(
        images > 0 && facts > 0,
        "the catalog must publish both identifiers and facts for this to be a contrast, got \
         {images} identifiers and {facts} facts"
    );
}

/// RULE: the image data type is a claim about the value — the id "is available in your Amazon
/// Web Services account" — so every value published under it names an image Amazon EC2 itself
/// serves, read through that service's own front door.
#[tokio::test]
async fn every_image_typed_value_names_an_image_ec2_serves() {
    let router = emulator();

    for row in PUBLISHED.iter().filter(|row| row.names_an_image) {
        let case = row.case;
        let parameter = read_published(&router, row.name).await;
        let image_id = parameter["Value"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            parameter["DataType"].as_str(),
            Some(PUBLISHED_IMAGE_DATA_TYPE),
            "case {case:?}: expected DataType {PUBLISHED_IMAGE_DATA_TYPE}, got {parameter}"
        );

        let (status, body) = describe_image(&router, &image_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeImages for {image_id}, got {status} \
             with {body}"
        );
        assert_eq!(
            element(&body, "imageId").as_deref(),
            Some(image_id.as_str()),
            "case {case:?}: expected the described image to be {image_id}, got {body}"
        );
    }
}
