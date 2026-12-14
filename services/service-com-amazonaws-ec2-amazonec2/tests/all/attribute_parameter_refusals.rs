// SPDX-License-Identifier: CC0-1.0

//! How this service refuses an `attribute` PARAMETER naming a value the action cannot act on,
//! end to end over the wire it speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! The rule under test: the value of the member that names WHICH attribute of a resource a call
//! reads, resets or modifies is judged by the OPERATION, in EC2's own code and sentence for that
//! surface, and only once the resource the request names has been resolved — never by the
//! dispatch boundary's model-constraint walk, whose code is no EC2 code and whose message states
//! the whole modelled value set. Which sentence EC2 words is a fact of the surface
//! (`crate::service::attribute_parameter_refusals` holds the reading): the instance and volume
//! surfaces name the value the request sent, the AMI surface answers the generic invalid-request
//! refusal, and the reset of an Elastic IP address's attribute resolves the allocation and its
//! reverse DNS record first.
//!
//! So the rows below span that class rather than one recorded request: the attribute is
//! misspelled, mis-cased, borrowed from another resource's catalog, sent empty and left out
//! altogether, over five operations and three refusal wordings, beside the well-formed request
//! each operation still serves. No row is the specification.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use ec2::ops::types::{
    ADDRESS_ATTRIBUTE_NAME_VALUES, IMAGE_ATTRIBUTE_NAME_VALUES, INSTANCE_ATTRIBUTE_NAME_VALUES,
    RESET_IMAGE_ATTRIBUTE_NAME_VALUES, VOLUME_ATTRIBUTE_NAME_VALUES,
};
use ec2::state::{
    ADDRESS_ATTRIBUTE_DOMAIN_NAME, AddressPtrRecord, ComAmazonawsEc2Amazonec2State as Ec2State,
    INVALID_ALLOCATION_ID_NOT_FOUND, INVALID_PARAMETER_VALUE, INVALID_REQUEST, MISSING_PARAMETER,
    availability_zones_in_region,
};

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{child_text, document};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The AMI a launch below reads, in the form EC2 issues an image id in.
const LAUNCHABLE_AMI: &str = "ami-0123456789abcdef0";

/// The code the dispatch boundary's model-constraint walk answers, which EC2 itself never
/// returns: no row below may carry it.
const BOUNDARY_CONSTRAINT_CODE: &str = "ValidationError";

/// The clause the boundary's report states the whole modelled value set in — the leak this
/// rule is about, so no message below may carry it either.
const VALUE_SET_CLAUSE: &str = "enum value set";

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// One refusal row: the case, the action, its form fields, the EC2 code and the sentence.
type RefusalRow = (String, &'static str, Params, &'static str, String);

/// One accepted-or-missing row: the case, the action and its form fields.
type CallRow = (&'static str, &'static str, Params);

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// EC2's sentence for an `attribute` parameter the action cannot act on, naming the value the
/// request sent (`crate::state::unknown_attribute_parameter_value`).
fn unknown_attribute(attribute: &str) -> String {
    format!("Value ({attribute}) for parameter attribute is invalid. Unknown attribute.")
}

/// EC2's generic invalid-request sentence, which the AMI attribute surface answers for this
/// cause (`crate::state::attribute_request_is_invalid`).
const INVALID_REQUEST_MESSAGE: &str = "The request received was invalid.";

/// The resources the rows below name.
struct Seeded {
    router: MultiServiceRouter,
    /// A running instance of the account.
    instance_id: String,
    /// A volume of the account.
    volume_id: String,
    /// An AMI the account owns.
    image_id: String,
    /// An allocated Elastic IP address that carries NO reverse DNS record, and its public
    /// address — the one a refusal that found no record names.
    recordless_allocation: (String, String),
    /// An allocated Elastic IP address that DOES carry a reverse DNS record, so a reset of it
    /// gets past the record check and reaches the attribute.
    recorded_allocation: String,
}

/// Stand the emulator up and seed one of each resource the rows name.
async fn seeded() -> Seeded {
    let (router, engine) = super::ec2_query::emulator();

    let instance_id = minted(
        &router,
        "the launched instance",
        "RunInstances",
        &[
            p("ImageId", LAUNCHABLE_AMI),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
        "instanceId",
    )
    .await;

    let zone = availability_zones_in_region(REGION)[0].zone_name.clone();
    let volume_id = minted(
        &router,
        "the created volume",
        "CreateVolume",
        &[
            p("AvailabilityZone", zone),
            p("VolumeType", "gp3"),
            p("Size", "4"),
        ],
        "volumeId",
    )
    .await;

    // `RegisterImage` is still a scaffold, so the AMI is written through the store's own
    // writer — what a register operation calls — the way `super::image_attributes` seeds its
    // images.
    let image_id = engine
        .state::<Ec2State>()
        .lock()
        .insert_image(ec2::state::ImageSpec {
            name: "attribute-parameter-refusals".to_string(),
            description: "The AMI whose attribute reads are refused".to_string(),
            ..ec2::state::ImageSpec::default()
        });

    let recordless_allocation = allocate(&router, "the address with no record").await;
    let recorded = allocate(&router, "the address with a record").await;
    // A record IN EFFECT is the state an applied update leaves behind, which no implemented
    // writer of this service can leave within one call, so it is seeded straight into the store
    // the handler reads (the way `super::address_attribute_reset` seeds its report).
    seed_ptr_record(&engine, &recorded.0);

    Seeded {
        router,
        instance_id,
        volume_id,
        image_id,
        recordless_allocation,
        recorded_allocation: recorded.0,
    }
}

/// One call that must succeed, as the text of the `element` it minted — read from anywhere in
/// the envelope, since a launch reports its instance inside `instancesSet`.
async fn minted(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
    name: &str,
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    element(&body, name)
        .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in the {action} body {body}"))
}

/// Allocate one Elastic IP address, as `(allocation id, public address)`.
async fn allocate(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let (status, body) = call(router, REGION, "AllocateAddress", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from AllocateAddress, got {status} with body {body}"
    );
    let parsed = document(case, &body);
    let root = parsed.root_element();
    (
        child_text(root, "allocationId").unwrap_or_default(),
        child_text(root, "publicIp").unwrap_or_default(),
    )
}

/// Give `allocation_id` a reverse DNS record in effect.
fn seed_ptr_record(engine: &Arc<engine::InMemoryEngine>, allocation_id: &str) {
    engine
        .state::<Ec2State>()
        .lock()
        .address_ptr_records
        .insert(
            allocation_id.to_string(),
            AddressPtrRecord {
                ptr_record: Some("attribute-refusals.example.com".to_string()),
                pending_update: None,
            },
        );
}

/// Every attribute parameter this service refuses, each with the EC2 code and the exact
/// sentence the operation's own surface words for it.
#[tokio::test]
async fn an_attribute_the_action_cannot_act_on_is_refused_in_ec2s_own_words() {
    let seeded = seeded().await;
    let (recordless_allocation, recordless_address) = seeded.recordless_allocation.clone();

    // A member of each catalog, read off the generated value set rather than written here, so a
    // mis-cased or pluralised row is a misspelling OF a published value.
    let instance_attribute = INSTANCE_ATTRIBUTE_NAME_VALUES[0];
    let volume_attribute = VOLUME_ATTRIBUTE_NAME_VALUES[0];
    let image_attribute = IMAGE_ATTRIBUTE_NAME_VALUES[0];
    let reset_image_attribute = RESET_IMAGE_ATTRIBUTE_NAME_VALUES[0];
    let address_attribute = ADDRESS_ATTRIBUTE_NAME_VALUES[0];

    // (case, the action, its form fields, the EC2 code, the sentence)
    //
    // The rows differ along what makes the attribute unusable — a published value with a letter
    // added, a published value in another case, a member of ANOTHER resource's catalog, a value
    // sent empty — and along which surface answers it.
    let rows: Vec<RefusalRow> = vec![
        (
            "a published instance attribute, pluralised".to_string(),
            "DescribeInstanceAttribute",
            vec![
                p("InstanceId", seeded.instance_id.clone()),
                p("Attribute", format!("{instance_attribute}s")),
            ],
            INVALID_PARAMETER_VALUE,
            unknown_attribute(&format!("{instance_attribute}s")),
        ),
        (
            "a published instance attribute in upper case".to_string(),
            "DescribeInstanceAttribute",
            vec![
                p("InstanceId", seeded.instance_id.clone()),
                p("Attribute", instance_attribute.to_uppercase()),
            ],
            INVALID_PARAMETER_VALUE,
            unknown_attribute(&instance_attribute.to_uppercase()),
        ),
        (
            "an instance read asked for another resource's attribute".to_string(),
            "DescribeInstanceAttribute",
            vec![
                p("InstanceId", seeded.instance_id.clone()),
                p("Attribute", address_attribute),
            ],
            INVALID_PARAMETER_VALUE,
            unknown_attribute(address_attribute),
        ),
        (
            "an instance read whose attribute arrives empty".to_string(),
            "DescribeInstanceAttribute",
            vec![
                p("InstanceId", seeded.instance_id.clone()),
                p("Attribute", ""),
            ],
            INVALID_PARAMETER_VALUE,
            unknown_attribute(""),
        ),
        (
            "an instance reset of a pluralised attribute".to_string(),
            "ResetInstanceAttribute",
            vec![
                p("InstanceId", seeded.instance_id.clone()),
                p("Attribute", format!("{instance_attribute}s")),
            ],
            INVALID_PARAMETER_VALUE,
            unknown_attribute(&format!("{instance_attribute}s")),
        ),
        (
            "an instance modify of a pluralised attribute".to_string(),
            "ModifyInstanceAttribute",
            vec![
                p("InstanceId", seeded.instance_id.clone()),
                p("Attribute", format!("{instance_attribute}s")),
                p("Value", "whatever"),
            ],
            INVALID_PARAMETER_VALUE,
            unknown_attribute(&format!("{instance_attribute}s")),
        ),
        (
            "a volume read of a published attribute in another case".to_string(),
            "DescribeVolumeAttribute",
            vec![
                p("VolumeId", seeded.volume_id.clone()),
                p("Attribute", capitalised(volume_attribute)),
            ],
            INVALID_PARAMETER_VALUE,
            unknown_attribute(&capitalised(volume_attribute)),
        ),
        (
            "a volume read asked for another resource's attribute".to_string(),
            "DescribeVolumeAttribute",
            vec![
                p("VolumeId", seeded.volume_id.clone()),
                p("Attribute", address_attribute),
            ],
            INVALID_PARAMETER_VALUE,
            unknown_attribute(address_attribute),
        ),
        (
            "an AMI read of a pluralised attribute".to_string(),
            "DescribeImageAttribute",
            vec![
                p("ImageId", seeded.image_id.clone()),
                p("Attribute", format!("{image_attribute}s")),
            ],
            INVALID_REQUEST,
            INVALID_REQUEST_MESSAGE.to_string(),
        ),
        (
            "an AMI read of a published attribute in another case".to_string(),
            "DescribeImageAttribute",
            vec![
                p("ImageId", seeded.image_id.clone()),
                p("Attribute", capitalised(image_attribute)),
            ],
            INVALID_REQUEST,
            INVALID_REQUEST_MESSAGE.to_string(),
        ),
        (
            "an AMI reset of an attribute the action cannot reset".to_string(),
            "ResetImageAttribute",
            vec![
                p("ImageId", seeded.image_id.clone()),
                p("Attribute", format!("{reset_image_attribute}s")),
            ],
            INVALID_REQUEST,
            INVALID_REQUEST_MESSAGE.to_string(),
        ),
        (
            "an AMI reset whose attribute arrives empty".to_string(),
            "ResetImageAttribute",
            vec![p("ImageId", seeded.image_id.clone()), p("Attribute", "")],
            INVALID_REQUEST,
            INVALID_REQUEST_MESSAGE.to_string(),
        ),
        (
            // The allocation is resolved BEFORE the attribute: an address carrying no reverse
            // DNS record has nothing to reset however the attribute is spelled, which is the
            // precedence this rule is about.
            "an address reset of a pluralised attribute, no record in effect".to_string(),
            "ResetAddressAttribute",
            vec![
                p("AllocationId", recordless_allocation.clone()),
                p("Attribute", format!("{address_attribute}s")),
            ],
            INVALID_ALLOCATION_ID_NOT_FOUND,
            format!("No ptr record found for {recordless_address} ."),
        ),
        (
            "an address reset naming the published attribute, no record in effect".to_string(),
            "ResetAddressAttribute",
            vec![
                p("AllocationId", recordless_allocation.clone()),
                p("Attribute", address_attribute),
            ],
            INVALID_ALLOCATION_ID_NOT_FOUND,
            format!("No ptr record found for {recordless_address} ."),
        ),
        (
            // Past the record check, the attribute is what is left to refuse.
            "an address reset of a pluralised attribute, a record in effect".to_string(),
            "ResetAddressAttribute",
            vec![
                p("AllocationId", seeded.recorded_allocation.clone()),
                p("Attribute", format!("{address_attribute}s")),
            ],
            INVALID_PARAMETER_VALUE,
            unknown_attribute(&format!("{address_attribute}s")),
        ),
    ];

    for (case, action, params, expected_code, expected_message) in &rows {
        let (status, body) = call(&seeded.router, REGION, action, params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_ne!(
            code, BOUNDARY_CONSTRAINT_CODE,
            "case {case:?}: the boundary's model-constraint code is no EC2 code, got body {body}"
        );
        assert_eq!(
            code, *expected_code,
            "case {case:?}: expected the code {expected_code:?} from {action}, got {code:?} in \
             {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, *expected_message,
            "case {case:?}: expected the sentence {expected_message:?} from {action}, got \
             {message:?}"
        );
        assert!(
            !message.contains(VALUE_SET_CLAUSE),
            "case {case:?}: the refusal must not state the modelled value set, got {message:?}"
        );
    }
}

/// `value` with its first character upper-cased: a published catalog member in another case,
/// which EC2's attribute names being case-sensitive makes an unknown attribute.
fn capitalised(value: &str) -> String {
    let mut characters = value.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

/// The other half of the rule: dropping the boundary's judgement of the attribute costs the
/// covered operations nothing else — an attribute the catalog publishes is still SERVED, and a
/// request that names no attribute at all is still refused as the missing parameter it is,
/// because `@required` is untouched.
#[tokio::test]
async fn a_published_attribute_is_served_and_an_absent_one_is_still_missing() {
    let seeded = seeded().await;

    // (case, the action, its form fields) — each names an attribute its own catalog publishes.
    let served: Vec<CallRow> = vec![
        (
            "the instance read",
            "DescribeInstanceAttribute",
            vec![
                p("InstanceId", seeded.instance_id.clone()),
                p("Attribute", INSTANCE_ATTRIBUTE_NAME_VALUES[0]),
            ],
        ),
        (
            "the volume read",
            "DescribeVolumeAttribute",
            vec![
                p("VolumeId", seeded.volume_id.clone()),
                p("Attribute", VOLUME_ATTRIBUTE_NAME_VALUES[0]),
            ],
        ),
        (
            "the AMI reset",
            "ResetImageAttribute",
            vec![
                p("ImageId", seeded.image_id.clone()),
                p("Attribute", RESET_IMAGE_ATTRIBUTE_NAME_VALUES[0]),
            ],
        ),
        (
            "the address reset of a record in effect",
            "ResetAddressAttribute",
            vec![
                p("AllocationId", seeded.recorded_allocation.clone()),
                p("Attribute", ADDRESS_ATTRIBUTE_DOMAIN_NAME),
            ],
        ),
    ];
    for (case, action, params) in &served {
        let (status, body) = call(&seeded.router, REGION, action, params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: an attribute the catalog publishes must still be served by {action}, \
             got {status} with body {body}"
        );
    }

    // (case, the action, the form fields that name the resource and no attribute)
    let absent: Vec<CallRow> = vec![
        (
            "the instance read",
            "DescribeInstanceAttribute",
            vec![p("InstanceId", seeded.instance_id.clone())],
        ),
        (
            "the volume read",
            "DescribeVolumeAttribute",
            vec![p("VolumeId", seeded.volume_id.clone())],
        ),
        (
            "the AMI read",
            "DescribeImageAttribute",
            vec![p("ImageId", seeded.image_id.clone())],
        ),
        (
            "the AMI reset",
            "ResetImageAttribute",
            vec![p("ImageId", seeded.image_id.clone())],
        ),
        (
            "the address reset",
            "ResetAddressAttribute",
            vec![p("AllocationId", seeded.recorded_allocation.clone())],
        ),
    ];
    for (case, action, params) in &absent {
        let (status, body) = call(&seeded.router, REGION, action, params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from {action} for a request naming no attribute, \
             got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, MISSING_PARAMETER,
            "case {case:?}: an absent `@required` attribute is still the framework reader's \
             missing-parameter refusal, got {code:?} in {body}"
        );
    }
}
