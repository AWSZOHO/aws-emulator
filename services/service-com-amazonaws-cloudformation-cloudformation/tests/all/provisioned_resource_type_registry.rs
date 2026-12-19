// SPDX-License-Identifier: CC0-1.0

//! The registry record of a resource type this emulator PROVISIONS.
//!
//! The rule under test: **the CloudFormation extension registry of every account and Region
//! holds a public record for each resource type Amazon Web Services publishes that this
//! emulator provisions, whether or not that type publishes a return value of its own — so
//! `DescribeType` resolves a type a client is allowed to provision, and
//! `TypeNotFoundException` (404, `The type '<TypeName>' cannot be found.`) is reserved for a
//! name the registry holds nothing under.**
//!
//! Why it matters: tooling reads the registry BEFORE it issues a call (the AWS CLI and the AWS
//! CDK both do), so a type the emulator deploys inside a stack and reports as absent from the
//! registry fails that pre-check before the call is made.
//!
//! The rows differ along what the rule generalises over: which service publishes the type,
//! whether the type applies its document to a LIST of resources or to one, and — in the
//! refusal rows — a published namespace that carries no such type and a namespace the resource
//! reference publishes no types under at all.

use smithy_server_runtime::MultiServiceRouter;

use super::harness::{call, member, refusal, router, xml_text, REGION};

/// The registry's modelled 404 and the message it carries.
const NOT_FOUND_CODE: &str = "TypeNotFoundException";

fn not_found_message(type_name: &str) -> String {
    format!("The type '{type_name}' cannot be found.")
}

/// Resource types this emulator provisions that publish NO `Fn::GetAtt` attribute of their own
/// — the resource types whose whole content is the policy document they carry, which is exactly
/// the class a registry keyed on published RETURN VALUES leaves out.
///
/// Source: the "AWS resource and property types reference" of the CloudFormation User Guide
/// (the catalogue `state::resource_types::AWS_RESOURCE_TYPES` carries), narrowed to the types
/// `state::provisioning` really deploys in the service that owns them. `AWS::SQS::QueuePolicy`
/// is one of them; the rest are the same class under other services, none of which the recorded
/// case named.
const PROVISIONED_WITHOUT_RETURN_VALUES: &[&str] = &[
    "AWS::SQS::QueuePolicy",
    "AWS::SQS::QueueInlinePolicy",
    "AWS::SNS::TopicPolicy",
    "AWS::SNS::TopicInlinePolicy",
    "AWS::S3::BucketPolicy",
];

/// Names the registry holds nothing under: a type under a published namespace that publishes no
/// such resource, and a namespace the resource reference publishes nothing under at all.
const ABSENT_TYPES: &[&str] = &["AWS::SQS::NotAQueue", "AWS::NotAService::NotAType"];

async fn describe_type(router: &MultiServiceRouter, type_name: &str) -> (u16, String) {
    call(
        router,
        "DescribeType",
        &[member("Type", "RESOURCE"), member("TypeName", type_name)],
    )
    .await
}

/// The account-less ARN the registry publishes for a public extension:
/// `arn:aws:cloudformation:<region>::type/resource/<Type-Name>`, with each `::` of the type name
/// written as one `-`. Spelled from the published form rather than read from the crate.
fn public_type_arn(type_name: &str) -> String {
    format!(
        "arn:aws:cloudformation:{REGION}::type/resource/{name}",
        name = type_name.replace("::", "-"),
    )
}

#[tokio::test]
async fn a_resource_type_this_emulator_provisions_is_in_the_registry() {
    let router = router();
    for type_name in PROVISIONED_WITHOUT_RETURN_VALUES {
        let (status, body) = describe_type(&router, type_name).await;
        assert_eq!(
            status, 200,
            "case {type_name:?}: expected HTTP 200, got {status} with {body:?}"
        );
        // The public record of a type Amazon Web Services provides: it is `PUBLIC` and `LIVE`,
        // it is addressed by the account-less ARN such an extension carries, and it is reported
        // at its default version. "Extensions provided by Amazon Web Services are not assigned
        // a publisher ID", so it carries none.
        for (tag, expected) in [
            ("Type", Some("RESOURCE")),
            ("TypeName", Some(*type_name)),
            ("Visibility", Some("PUBLIC")),
            ("DeprecatedStatus", Some("LIVE")),
            ("IsDefaultVersion", Some("true")),
            ("PublisherId", None),
        ] {
            let actual = xml_text(&body, tag);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {type_name:?}: expected <{tag}> to be {expected:?}, got {actual:?} from \
                 {body:?}"
            );
        }
        assert_eq!(
            xml_text(&body, "Arn").as_deref(),
            Some(public_type_arn(type_name).as_str()),
            "case {type_name:?}: expected the account-less ARN of a public extension, got \
             {body:?}"
        );
    }
}

#[tokio::test]
async fn a_name_the_registry_holds_nothing_under_is_still_refused() {
    let router = router();
    for type_name in ABSENT_TYPES {
        let (status, body) = describe_type(&router, type_name).await;
        assert_eq!(
            status, 404,
            "case {type_name:?}: expected HTTP 404, got {status} with {body:?}"
        );
        assert_eq!(
            refusal(&body),
            (NOT_FOUND_CODE.to_string(), not_found_message(type_name)),
            "case {type_name:?}: expected the registry's own 404 naming the type, got {body:?}"
        );
    }
}
