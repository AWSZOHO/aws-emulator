// SPDX-License-Identifier: CC0-1.0

//! What the IaC generator does with a resource definition naming a resource type the extension
//! registry holds no record for, end to end over the awsQuery wire.
//!
//! RULE: every resource of a generated template is acted on through its type's own resource
//! provider ("the type of the resource, such as `AWS::DynamoDB::Table`. For the list of
//! supported resources, see Resource type support for imports and drift detection",
//! `ResourceDefinition$ResourceType`), so a request naming a type the registry holds no record
//! for is REFUSED at the call that named it, and nothing is created or changed; a type the
//! registry does hold is taken.
//!
//! Why a client cares: accepted, the request answers a generated-template id for a template
//! nothing could ever import — the fault surfaces much later, far from the call that caused it,
//! and a caller is meanwhile told it may import resources of a type that does not exist.
//!
//! The rows span what the rule generalises over: a namespace the registry publishes types under
//! with a resource segment it does not (`AWS::`), a namespace it publishes NO type under, a
//! third party's namespace whose catalogue it does hold (so the refusal is about the NAME rather
//! than the publisher), and the position of the offending definition in the list. The accepted
//! rows span the three kinds of record the registry holds a resource type under: a type Amazon
//! Web Services provides, one it provides that no provider stands behind, and a third party's
//! published extension.
//!
//! Both operations that take resource definitions are asserted — `CreateGeneratedTemplate` and
//! `UpdateGeneratedTemplate`'s `AddResources` — because the rule is the surface's rather than
//! one call's.

use service_com_amazonaws_cloudformation_cloudformation::state::generated_template as generated;
use service_com_amazonaws_cloudformation_cloudformation::state::registry;

use crate::generated_templates::{
    create_generated_template, describe_generated_template, error_code, listed_members,
    ListedResource,
};
use crate::stack_lifecycle::{call, member, router, xml_text, xml_texts};

/// The awsQuery code CloudFormation refuses a request whose members describe something it will
/// not act on with.
const VALIDATION_ERROR: &str = "ValidationError";

/// A resource definition naming a type the registry DOES hold a record for, used to fill the
/// positions around the offending one.
const REGISTERED: ListedResource = ListedResource {
    resource_type: "AWS::SNS::Topic",
    logical_resource_id: "Topic",
    identifier_key: "TopicArn",
    identifier_value: "arn:aws:sns:us-east-1:000000000000:a-topic",
};

/// One refused request: the type it names and where in the list it names it.
struct Refused {
    case: &'static str,
    /// The generated template's name, which no record must hold afterwards.
    name: &'static str,
    resource_type: &'static str,
    /// How many registered definitions the request lists BEFORE the offending one.
    before: usize,
}

const REFUSED: &[Refused] = &[
    Refused {
        case: "a resource segment the AWS namespace publishes no type under",
        name: "iac-unknown-aws-type",
        resource_type: "AWS::DynamoDB::Tabel",
        before: 0,
    },
    Refused {
        case: "a namespace the registry publishes no type under at all",
        name: "iac-unknown-namespace",
        resource_type: "Acme::Widgets::Widget",
        before: 0,
    },
    Refused {
        case: "a name under a third party's namespace the registry does hold a catalogue for",
        name: "iac-unknown-third-party-name",
        resource_type: "AWSQS::EKS::Nodegroup",
        before: 0,
    },
    Refused {
        case: "an offending definition past a registered one",
        name: "iac-unknown-second-definition",
        resource_type: "Acme::Widgets::Gadget",
        before: 1,
    },
];

/// The request members for one refused row: the registered definitions it lists first, then the
/// one naming the type the registry does not hold.
fn refused_members(row: &Refused) -> Vec<(String, String)> {
    let mut members: Vec<(String, String)> = Vec::new();
    for position in 0..row.before {
        members.extend(listed_members(position, &REGISTERED));
    }
    let offending = ListedResource {
        resource_type: row.resource_type,
        logical_resource_id: "Unknown",
        identifier_key: "Id",
        identifier_value: "an-identifier",
    };
    members.extend(listed_members(row.before, &offending));
    members
}

#[tokio::test]
async fn a_generated_template_naming_an_unregistered_resource_type_is_refused() {
    for row in REFUSED {
        let case = row.case;
        let router = router();
        let (status, body) =
            create_generated_template(&router, row.name, &refused_members(row)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the call to be refused, got {status} {body}"
        );
        assert_eq!(
            error_code(case, &body),
            VALIDATION_ERROR,
            "case {case:?}: expected {VALIDATION_ERROR}, got {body}"
        );
        let expected = generated::unsupported_resource_type(row.resource_type);
        assert_eq!(
            xml_text(&body, "Message").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the refusal to name the unsupported type ({expected:?}), got \
             {body}"
        );

        // Nothing was created: the name the refused call asked for addresses no record.
        let (status, described) = describe_generated_template(&router, row.name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the refused name to address no generated template, got \
             {status} {described}"
        );
    }
}

#[tokio::test]
async fn an_update_adding_an_unregistered_resource_type_is_refused() {
    let case = "AddResources naming a type the registry does not hold";
    let name = "iac-update-unknown-type";
    let router = router();
    let (status, body) =
        create_generated_template(&router, name, &listed_members(0, &REGISTERED)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the record under test must be created, got {status} {body}"
    );

    let unknown = "Acme::Widgets::Widget";
    let added = ListedResource {
        resource_type: unknown,
        logical_resource_id: "Unknown",
        identifier_key: "Id",
        identifier_value: "an-identifier",
    };
    let mut members = vec![member("GeneratedTemplateName", name)];
    for (key, value) in listed_members(0, &added) {
        members.push((key.replace("Resources.member", "AddResources.member"), value));
    }
    let (status, body) = call(&router, "UpdateGeneratedTemplate", &members).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the update to be refused, got {status} {body}"
    );
    assert_eq!(
        xml_text(&body, "Message").as_deref(),
        Some(generated::unsupported_resource_type(unknown).as_str()),
        "case {case:?}: expected the refusal to name the unsupported type, got {body}"
    );

    // The record is left as it was: the refused definition is in none of its resources.
    let (status, described) = describe_generated_template(&router, name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the record must still be readable, got {status} {described}"
    );
    assert!(
        !xml_texts(&described, "ResourceType").contains(&unknown.to_string()),
        "case {case:?}: expected the refused definition to be in none of the record's resources, \
         got {described}"
    );
}

#[tokio::test]
async fn every_kind_of_registered_resource_type_is_taken() {
    // One row per kind of record the registry holds a resource type under: a type Amazon Web
    // Services provides and a provider stands behind, one it provides that CloudFormation serves
    // itself inside the stack that declares it, and a third party's published extension
    // (`registry::PUBLIC_EXTENSION_CATALOG`).
    let rows: &[(&str, &str)] = &[
        ("a type a resource provider stands behind", "AWS::SNS::Topic"),
        (
            "a type CloudFormation serves itself",
            "AWS::CloudFormation::WaitConditionHandle",
        ),
        (
            "a third party's published extension",
            registry::AWSQS_EKS_CLUSTER,
        ),
    ];
    for (index, (case, resource_type)) in rows.iter().enumerate() {
        let router = router();
        let name = format!("iac-registered-{index}");
        let listed = ListedResource {
            resource_type,
            logical_resource_id: "Covered",
            identifier_key: "Id",
            identifier_value: "an-identifier",
        };
        let (status, body) =
            create_generated_template(&router, &name, &listed_members(0, &listed)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a request naming {resource_type} to be taken, got {status} \
             {body}"
        );
        let (status, described) = describe_generated_template(&router, &name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the record must be readable, got {status} {described}"
        );
        assert!(
            xml_texts(&described, "ResourceType").contains(&(*resource_type).to_string()),
            "case {case:?}: expected the record to cover {resource_type}, got {described}"
        );
    }
}
