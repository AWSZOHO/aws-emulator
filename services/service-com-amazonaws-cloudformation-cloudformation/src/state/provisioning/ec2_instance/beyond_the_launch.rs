// SPDX-License-Identifier: CC0-1.0

//! The `AWS::EC2::Instance` properties `RunInstances` carries NO member for, each applied by
//! the call of the owning service that does apply it.
//!
//! ## The rule this module carries
//!
//! Every property a resource type publishes is applied through the API of the service that
//! owns the resource: as a member of the CREATE where that call has one
//! ([`super`] writes those), and as the FURTHER call that writes it where it has none — which
//! is this module. A property the provider declines to apply fails the resource
//! ([`super::refuse_unmapped_properties`]), and a failed resource takes the whole stack to
//! `ROLLBACK_COMPLETE`, so a template stating one of these four would get no estate at all and
//! no refusal from the owning service to act on.
//!
//! Source: AWS's CloudFormation resource reference for `AWS::EC2::Instance` read against
//! `RunInstances`'s own member list — these four are exactly the published properties that
//! call has no member for:
//!
//! * `SourceDestCheck` — "enable an instance launched into a VPC to perform NAT" — is an
//!   ATTRIBUTE of the instance, written by `ModifyInstanceAttribute` under its own
//!   `sourceDestCheck` member, which that call serves while the instance runs (it is a policy
//!   of the instance rather than part of the machine it runs as).
//! * `SsmAssociations` — "the SSM document and parameter values in AWS Systems Manager to
//!   associate with this instance" — is one State Manager association per entry, created by
//!   that service's own `CreateAssociation` for this instance and removed with it.
//! * `Volumes` — "the volumes to attach to the instance" — is one `AttachVolume` per entry.
//!   That call "attaches an Amazon EBS volume to a running or stopped instance", and
//!   `RunInstances` answers the instance `pending`, so the attach is made once Amazon EC2
//!   reports the instance running ([`super::readiness`]) and only for a volume it does not
//!   already report attached to it — the wait is polled, so the same declaration is applied
//!   once however often it is asked about.
//! * `PropagateTagsToVolumeOnCreation` — "assign the tags from the instance to all of the
//!   volumes attached to the instance at launch" — is the tag set the instance carries,
//!   written onto the volumes that launch created.
//!
//! Each call rides the same signed, in-process transport the launch itself does
//! ([`call_query`] for Amazon EC2's ec2Query wire, [`call_ssm`] for AWS Systems Manager's
//! awsJson one), so whatever the owning service refuses is the resource's own failure.

use serde_json::{Map, Value};

use super::{EC2_API_VERSION, EC2_INSTANCE, EC2_SIGNING_NAME};
use crate::state::provisioner::call_ssm;
use crate::state::provisioning::{call_query, xml_elements, Refusal};
use crate::state::StoredResource;

/// The published property that says whether Amazon EC2 checks that traffic the instance sends
/// or receives is addressed to it — the `sourceDestCheck` attribute, and the member
/// `ModifyInstanceAttribute` writes it under.
const SOURCE_DEST_CHECK: &str = "SourceDestCheck";

/// The published property that names the State Manager associations the instance is given.
const SSM_ASSOCIATIONS: &str = "SsmAssociations";

/// The members of one `SsmAssociations` entry, from the type's own `SsmAssociation` property
/// type: the document the association applies, and the parameter values it applies it with.
const DOCUMENT_NAME: &str = "DocumentName";
const ASSOCIATION_PARAMETERS: &str = "AssociationParameters";

/// The members of one `AssociationParameters` entry (the type's `AssociationParameter`
/// property type): the parameter's name and the values it is given.
const PARAMETER_KEY: &str = "Key";
const PARAMETER_VALUE: &str = "Value";

/// The published property that names the volumes the instance holds beside the ones its launch
/// creates, and the members of one of its entries (the type's `Volume` property type).
const VOLUMES: &str = "Volumes";
const VOLUME_DEVICE: &str = "Device";
const VOLUME_ID: &str = "VolumeId";

/// The published property that says whether the volumes the launch creates carry the
/// instance's tags.
const PROPAGATE_TAGS: &str = "PropagateTagsToVolumeOnCreation";

/// The AWS Systems Manager calls that make and unmake an association of one node.
const CREATE_ASSOCIATION: &str = "CreateAssociation";
const DELETE_ASSOCIATION: &str = "DeleteAssociation";

/// The error code that service answers for an association it does not hold
/// (`AssociationDoesNotExist`), which is the state a delete of one asks for.
const ASSOCIATION_DOES_NOT_EXIST: &str = "AssociationDoesNotExist";

/// Apply the declared properties that are applicable AS SOON AS the launch answers: the
/// instance's source/destination checking, the tags its launched volumes inherit, and the
/// State Manager associations it is given.
///
/// `tags` is the set the instance itself carries ([`super::create`] has just written it), so
/// the volumes that inherit it inherit exactly what the instance holds.
pub(super) async fn apply_at_launch(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    instance_id: &str,
    tags: &[(String, String)],
) -> Result<(), Refusal> {
    if let Some(enabled) = super::scalar(resource, SOURCE_DEST_CHECK) {
        call_query(
            ctx,
            EC2_SIGNING_NAME,
            region,
            EC2_API_VERSION,
            "ModifyInstanceAttribute",
            &[
                ("InstanceId".to_string(), instance_id.to_string()),
                (format!("{SOURCE_DEST_CHECK}.Value"), enabled),
            ],
        )
        .await?;
    }
    if propagates_tags_to_volumes(resource) && !tags.is_empty() {
        for volume_id in launched_volumes(ctx, region, instance_id).await? {
            super::tag_resource(ctx, region, &volume_id, tags).await?;
        }
    }
    for entry in entries_of(&resource.properties, SSM_ASSOCIATIONS) {
        let request = association_request(&entry, instance_id)?;
        call_ssm(ctx, region, CREATE_ASSOCIATION, &Value::Object(request)).await?;
    }
    Ok(())
}

/// Attach the volumes a declaration names to the instance Amazon EC2 now reports RUNNING, each
/// through the one call that attaches one.
///
/// A volume that service already reports attached to this instance is in the state the
/// declaration asks for, so it is left alone: the wait this is reached from is polled, and an
/// attach of a volume the instance already holds is refused
/// (`VolumeInUse`).
pub(super) async fn attach_declared_volumes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    declared: &Value,
    instance_id: &str,
) -> Result<(), Refusal> {
    for entry in entries_of(declared, VOLUMES) {
        let members = structure(&entry, VOLUMES)?;
        for member in members.keys() {
            if member != VOLUME_DEVICE && member != VOLUME_ID {
                return Err(unapplied_member(member, VOLUMES));
            }
        }
        let volume_id = required_member(members, VOLUME_ID, VOLUMES)?;
        let device = required_member(members, VOLUME_DEVICE, VOLUMES)?;
        if volume_is_attached(ctx, region, &volume_id, instance_id).await? {
            continue;
        }
        call_query(
            ctx,
            EC2_SIGNING_NAME,
            region,
            EC2_API_VERSION,
            "AttachVolume",
            &[
                ("InstanceId".to_string(), instance_id.to_string()),
                (VOLUME_ID.to_string(), volume_id),
                (VOLUME_DEVICE.to_string(), device),
            ],
        )
        .await?;
    }
    Ok(())
}

/// Remove the State Manager associations the stack gave this instance, before the instance
/// itself is terminated.
///
/// An association that service no longer holds ([`ASSOCIATION_DOES_NOT_EXIST`]) is already in
/// the state the delete asks for. The pair that addresses it is the document's name and the
/// node's id, which is how the association was created.
pub(super) async fn delete_associations(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    for entry in entries_of(&resource.properties, SSM_ASSOCIATIONS) {
        let members = structure(&entry, SSM_ASSOCIATIONS)?;
        let Ok(document_name) = required_member(members, DOCUMENT_NAME, SSM_ASSOCIATIONS) else {
            continue;
        };
        let request = serde_json::json!({
            "Name": document_name,
            "InstanceId": resource.physical_resource_id.clone(),
        });
        match call_ssm(ctx, region, DELETE_ASSOCIATION, &request).await {
            Ok(_) => {}
            Err(refusal) if refusal.code == ASSOCIATION_DOES_NOT_EXIST => {}
            Err(refusal) => return Err(refusal),
        }
    }
    Ok(())
}

/// The `CreateAssociation` request one `SsmAssociations` entry describes: the document it
/// names, the parameter values it applies it with, and the node it is for.
///
/// "The managed node ID" (`CreateAssociationRequest$InstanceId`) is the instance this
/// declaration belongs to, so the association that service creates is the one a read of that
/// node's associations reports. A member outside the entry's own two is REFUSED naming it,
/// rather than dropped: an association created with less than the declaration asked for is not
/// the association the template declared.
fn association_request(entry: &Value, instance_id: &str) -> Result<Map<String, Value>, Refusal> {
    let members = structure(entry, SSM_ASSOCIATIONS)?;
    let mut request = Map::new();
    for (member, value) in members {
        if value.is_null() {
            continue;
        }
        match member.as_str() {
            DOCUMENT_NAME => {
                request.insert("Name".to_string(), Value::String(super::member_text(value)));
            }
            ASSOCIATION_PARAMETERS => {
                request.insert("Parameters".to_string(), association_parameters(value)?);
            }
            other => return Err(unapplied_member(other, SSM_ASSOCIATIONS)),
        }
    }
    if !request.contains_key("Name") {
        return Err(missing_member(DOCUMENT_NAME, SSM_ASSOCIATIONS));
    }
    request.insert(
        "InstanceId".to_string(),
        Value::String(instance_id.to_string()),
    );
    Ok(request)
}

/// The `Parameters` map an entry's `AssociationParameters` describes: "the parameters for the
/// runtime configuration of the document" (`CreateAssociationRequest$Parameters`), which is a
/// map of a parameter's name to the values it is given — and that is exactly what the
/// `(Key, Value)` entries the property type publishes are.
fn association_parameters(declared: &Value) -> Result<Value, Refusal> {
    let mut parameters = Map::new();
    for entry in list_entries(declared) {
        let members = structure(&entry, ASSOCIATION_PARAMETERS)?;
        for member in members.keys() {
            if member != PARAMETER_KEY && member != PARAMETER_VALUE {
                return Err(unapplied_member(member, ASSOCIATION_PARAMETERS));
            }
        }
        let key = required_member(members, PARAMETER_KEY, ASSOCIATION_PARAMETERS)?;
        let Some(values) = members.get(PARAMETER_VALUE).filter(|values| !values.is_null()) else {
            return Err(missing_member(PARAMETER_VALUE, ASSOCIATION_PARAMETERS));
        };
        parameters.insert(
            key,
            Value::Array(
                list_entries(values)
                    .iter()
                    .map(|value| Value::String(super::member_text(value)))
                    .collect(),
            ),
        );
    }
    Ok(Value::Object(parameters))
}

/// Whether the declaration asks for the volumes its launch creates to carry the instance's
/// tags: the property states the one boolean it is, which a template may write as a boolean or
/// as the word.
fn propagates_tags_to_volumes(resource: &StoredResource) -> bool {
    super::scalar(resource, PROPAGATE_TAGS).is_some_and(|stated| stated.eq_ignore_ascii_case("true"))
}

/// The volumes Amazon EC2 reports attached to the instance — the ones its launch created, read
/// off that service rather than assumed, through the filter that service publishes for the
/// question ("`attachment.instance-id` - the ID of the instance the volume is attached to").
async fn launched_volumes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    instance_id: &str,
) -> Result<Vec<String>, Refusal> {
    let answered = call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "DescribeVolumes",
        &[
            (
                "Filter.1.Name".to_string(),
                "attachment.instance-id".to_string(),
            ),
            ("Filter.1.Value.1".to_string(), instance_id.to_string()),
        ],
    )
    .await?;
    let mut volumes: Vec<String> = Vec::new();
    for volume_id in xml_elements(&answered, "volumeId") {
        // The answer reports each volume's own id and the id again inside the attachment it
        // holds, so the same volume is named twice; it is tagged once.
        if !volume_id.is_empty() && !volumes.contains(&volume_id) {
            volumes.push(volume_id);
        }
    }
    Ok(volumes)
}

/// Whether Amazon EC2 already reports the volume `volume_id` attached to `instance_id` — the
/// state an attach of it would ask for.
async fn volume_is_attached(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    volume_id: &str,
    instance_id: &str,
) -> Result<bool, Refusal> {
    let answered = call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "DescribeVolumes",
        &[("VolumeId.1".to_string(), volume_id.to_string())],
    )
    .await?;
    Ok(xml_elements(&answered, "instanceId")
        .iter()
        .any(|held| held == instance_id))
}

/// The entries of the declared LIST property `property` of `properties`, in the order the
/// declaration states them.
///
/// A declaration that writes a single entry without the sequence syntax is the one-entry list
/// of itself, which is how CloudFormation reads a list property.
fn entries_of(properties: &Value, property: &str) -> Vec<Value> {
    match properties.get(property) {
        None | Some(Value::Null) => Vec::new(),
        Some(declared) => list_entries(declared),
    }
}

/// The entries one declared value is as a LIST, read the same way ([`entries_of`]).
fn list_entries(declared: &Value) -> Vec<Value> {
    match declared {
        Value::Null => Vec::new(),
        Value::Array(entries) => entries
            .iter()
            .filter(|entry| !entry.is_null())
            .cloned()
            .collect(),
        single => vec![single.clone()],
    }
}

/// One declared entry as the STRUCTURE its property type publishes, or the refusal of a
/// declaration that states something else in its place.
fn structure<'a>(entry: &'a Value, property: &str) -> Result<&'a Map<String, Value>, Refusal> {
    entry.as_object().ok_or_else(|| Refusal {
        code: "InvalidRequest".to_string(),
        message: format!(
            "a {property} entry of {EC2_INSTANCE} is a structure of the members its property \
             type publishes"
        ),
    })
}

/// The member `member` of one entry, which the call it travels to cannot be made without.
fn required_member(
    members: &Map<String, Value>,
    member: &str,
    property: &str,
) -> Result<String, Refusal> {
    members
        .get(member)
        .filter(|value| !value.is_null())
        .map(super::member_text)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| missing_member(member, property))
}

/// The refusal of an entry that states no value for a member its property type requires.
fn missing_member(member: &str, property: &str) -> Refusal {
    Refusal {
        code: "InvalidRequest".to_string(),
        message: format!("a {property} entry of {EC2_INSTANCE} requires the {member} member"),
    }
}

/// The refusal for a member of an entry this module does not apply, naming which member it
/// was — the per-member form of [`super::refuse_unmapped_properties`].
fn unapplied_member(member: &str, property: &str) -> Refusal {
    Refusal {
        code: "NotImplemented".to_string(),
        message: format!(
            "this emulator does not apply the {member} member of a {property} entry of \
             {EC2_INSTANCE}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A declared instance carrying `properties`, as the record the readers above take.
    fn declared(properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Node".to_string(),
            resource_type: EC2_INSTANCE.to_string(),
            physical_resource_id: "i-0123456789abcdef0".to_string(),
            attributes: Default::default(),
            metadata: None,
            properties,
            materialised: true,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// One `SsmAssociations` entry becomes the `CreateAssociation` request that creates the
    /// association for THIS node: the document under the member that call names it by, the
    /// `(Key, Value)` parameter entries as that call's own map of names to value lists, and
    /// the node's id — whichever form the declaration writes a single-entry list and a single
    /// value in.
    #[test]
    fn an_association_entry_becomes_the_create_the_document_and_node_name() {
        let rows: &[(&str, Value, Value)] = &[
            (
                "a document with no parameters",
                serde_json::json!({ "DocumentName": "AWS-UpdateSSMAgent" }),
                serde_json::json!({
                    "Name": "AWS-UpdateSSMAgent",
                    "InstanceId": "i-0123456789abcdef0",
                }),
            ),
            (
                "two parameters, each with a list of values",
                serde_json::json!({
                    "DocumentName": "AWS-ConfigureAWSPackage",
                    "AssociationParameters": [
                        { "Key": "action", "Value": ["Install"] },
                        { "Key": "name", "Value": ["AmazonCloudWatchAgent", "AWSSupport-EC2Rescue"] },
                    ],
                }),
                serde_json::json!({
                    "Name": "AWS-ConfigureAWSPackage",
                    "Parameters": {
                        "action": ["Install"],
                        "name": ["AmazonCloudWatchAgent", "AWSSupport-EC2Rescue"],
                    },
                    "InstanceId": "i-0123456789abcdef0",
                }),
            ),
            (
                "a single parameter entry and a single value, written without the list syntax",
                serde_json::json!({
                    "DocumentName": "AWS-RunShellScript",
                    "AssociationParameters": { "Key": "commands", "Value": "uptime" },
                }),
                serde_json::json!({
                    "Name": "AWS-RunShellScript",
                    "Parameters": { "commands": ["uptime"] },
                    "InstanceId": "i-0123456789abcdef0",
                }),
            ),
        ];
        for (case, entry, expected) in rows {
            let request = association_request(entry, "i-0123456789abcdef0")
                .unwrap_or_else(|refusal| panic!("case {case:?}: refused with {refusal:?}"));
            let request = Value::Object(request);
            assert_eq!(
                &request, expected,
                "case {case:?}: expected {expected:?}, got {request:?}"
            );
        }
    }

    /// An entry that states no document, a member the entry's property type does not publish,
    /// and a parameter entry missing one of its two members are each REFUSED naming what was
    /// wrong, rather than sent as an association the declaration did not ask for.
    #[test]
    fn an_association_entry_the_call_cannot_be_made_from_is_refused() {
        let rows: &[(&str, Value, &str)] = &[
            (
                "an entry naming no document",
                serde_json::json!({ "AssociationParameters": [] }),
                "requires the DocumentName member",
            ),
            (
                "an entry carrying a member the property type does not publish",
                serde_json::json!({ "DocumentName": "AWS-UpdateSSMAgent", "Schedule": "rate(1 day)" }),
                "does not apply the Schedule member",
            ),
            (
                "a parameter entry naming no key",
                serde_json::json!({
                    "DocumentName": "AWS-UpdateSSMAgent",
                    "AssociationParameters": [{ "Value": ["Install"] }],
                }),
                "requires the Key member",
            ),
            (
                "a parameter entry carrying no values",
                serde_json::json!({
                    "DocumentName": "AWS-UpdateSSMAgent",
                    "AssociationParameters": [{ "Key": "action" }],
                }),
                "requires the Value member",
            ),
            (
                "an entry written as something other than a structure",
                serde_json::json!("AWS-UpdateSSMAgent"),
                "is a structure of the members its property type publishes",
            ),
        ];
        for (case, entry, expected) in rows {
            let refused = association_request(entry, "i-0123456789abcdef0");
            let message = match &refused {
                Err(refusal) => refusal.message.clone(),
                Ok(request) => panic!("case {case:?}: expected a refusal, got {request:?}"),
            };
            assert!(
                message.contains(expected),
                "case {case:?}: expected a refusal saying {expected:?}, got {message:?}"
            );
        }
    }

    /// Whether the launch's volumes inherit the instance's tags is the one boolean the property
    /// states, read whichever way a template writes it — and a declaration that states none
    /// asks for no propagation at all.
    #[test]
    fn the_volume_tag_propagation_switch_is_read_as_the_boolean_it_is() {
        let rows: &[(&str, Value, bool)] = &[
            ("stated as the boolean true", serde_json::json!(true), true),
            ("stated as the word", serde_json::json!("true"), true),
            ("stated as the word in another case", serde_json::json!("True"), true),
            ("stated as the boolean false", serde_json::json!(false), false),
            ("stated as null", Value::Null, false),
        ];
        for (case, stated, expected) in rows {
            let resource = declared(serde_json::json!({ PROPAGATE_TAGS: stated }));
            let read = propagates_tags_to_volumes(&resource);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
        let resource = declared(serde_json::json!({}));
        let read = propagates_tags_to_volumes(&resource);
        assert!(
            !read,
            "case \"a declaration stating no such property\": expected false, got {read:?}"
        );
    }
}
