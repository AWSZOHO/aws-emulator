// SPDX-License-Identifier: CC0-1.0

//! The AWS TRANSFER FAMILY resources a stack declares beside the server: the imported
//! CERTIFICATE of an `AWS::Transfer::Certificate`, the AS2 PROFILE of an
//! `AWS::Transfer::Profile`, the WORKFLOW of an `AWS::Transfer::Workflow` and the AS2/SFTP
//! CONNECTOR of an `AWS::Transfer::Connector` — each created in Transfer Family itself,
//! read back through that service's own describe and removed by its own delete.
//!
//! One file of [`super`]'s per-type arms, dispatched to by its `Provisioner::TransferResource`
//! variant, which carries which of the four the declaration is.
//!
//! ## Why they are really created
//!
//! `Ref` on one of these four returns the identifier Transfer Family ASSIGNED it — the
//! `CertificateId`, `ProfileId`, `WorkflowId` or `ConnectorId` — which is the handle every
//! later call of that service on the resource takes, and the value the stack publishes
//! through an output or another resource's property. A profile's `CertificateIds` names the
//! certificate beside it, a connector's AS2 configuration names the local and partner
//! profiles, and a server's `WorkflowDetails` names the workflow: each of those is the id the
//! owning service minted. A stack that reported one created while nothing created it
//! publishes an id no Transfer Family API accepts — `ListCertificates`, `ListProfiles`,
//! `ListWorkflows` and `ListConnectors` report nothing for it and every describe answers
//! `ResourceNotFoundException` — so the stack completes and the client is broken. Creating
//! each resource where it belongs is what makes the published id one that service answers
//! for.
//!
//! ## The identifier is the service's, the properties are the declaration's
//!
//! None of the four creates takes an identifier: each answers the one it assigned. No name
//! CloudFormation decides could stand in for such an id, so the identifier in force is the
//! one the create answered — it IS the resource's physical id
//! ([`super::super::template::identity_is_service_assigned`] names all four), and the
//! id-shaped stand-in the naming rules computed is only what a reference resolved against
//! until then.
//!
//! Each type's properties ARE the members of its own create, named and shaped identically on
//! both sides ([`CERTIFICATE_PROPERTIES`] and the three sets beside it), so the evaluated
//! property document IS the request. `Tags` is the one member rebuilt rather than carried:
//! the resource carries the tags CloudFormation gives it beside the declared ones
//! ([`tags_of`]), as the `[{Key, Value}]` list that model's own `Tag` shape spells. The two
//! certificate DATES are the other: they are modelled timestamps, which an `awsJson1_1`
//! request carries as seconds since the epoch while a template writes them as ISO-8601 text
//! ([`epoch_seconds`]).
//!
//! ## A refusal fails the resource
//!
//! Everything about these resources is the owning service's to decide — whether a
//! certificate's material parses, whether a profile's `CertificateIds` resolve, whether a
//! connector's `TrustedHostKeys` carry an algorithm its security policy enables. A create
//! that service refuses is reported as the resource's failure, which rolls the stack back,
//! rather than recorded as a resource whose id resolves to nothing.

use super::*;

/// Which of the four Transfer Family types one declaration is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Resource {
    /// `AWS::Transfer::Certificate`, imported through `ImportCertificate`.
    Certificate,
    /// `AWS::Transfer::Profile`, created through `CreateProfile`.
    Profile,
    /// `AWS::Transfer::Workflow`, created through `CreateWorkflow`.
    Workflow,
    /// `AWS::Transfer::Connector`, created through `CreateConnector`.
    Connector,
}

/// The four type names, which live here beside the arms that provision them so this
/// catalogue and the return-value catalogue cannot name the same type differently.
pub(in crate::state) const TRANSFER_CERTIFICATE: &str = "AWS::Transfer::Certificate";
pub(in crate::state) const TRANSFER_PROFILE: &str = "AWS::Transfer::Profile";
pub(in crate::state) const TRANSFER_WORKFLOW: &str = "AWS::Transfer::Workflow";
pub(in crate::state) const TRANSFER_CONNECTOR: &str = "AWS::Transfer::Connector";

/// Which of the four `resource_type` names, or `None` for a type that is not one of them.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        TRANSFER_CERTIFICATE => Some(Resource::Certificate),
        TRANSFER_PROFILE => Some(Resource::Profile),
        TRANSFER_WORKFLOW => Some(Resource::Workflow),
        TRANSFER_CONNECTOR => Some(Resource::Connector),
        _ => None,
    }
}

/// The `Fn::GetAtt` attribute every one of the four publishes for the identifier Transfer
/// Family assigned, which is also what that type's `Ref` returns.
pub(in crate::state) const CERTIFICATE_ID_ATTRIBUTE: &str = "CertificateId";
pub(in crate::state) const PROFILE_ID_ATTRIBUTE: &str = "ProfileId";
pub(in crate::state) const WORKFLOW_ID_ATTRIBUTE: &str = "WorkflowId";
pub(in crate::state) const CONNECTOR_ID_ATTRIBUTE: &str = "ConnectorId";

/// The `Fn::GetAtt` attribute each one publishes for the ARN Transfer Family built around
/// that identifier.
pub(in crate::state) const ARN_ATTRIBUTE: &str = "Arn";

/// The resource paths Transfer Family's own ARN templates mint these under
/// (`aws.api#arn`: `certificate/{CertificateId}`, `profile/{ProfileId}`,
/// `workflow/{WorkflowId}`, `connector/{ConnectorId}`).
pub(in crate::state) const CERTIFICATE_ARN_PATH: &str = "certificate";
pub(in crate::state) const PROFILE_ARN_PATH: &str = "profile";
pub(in crate::state) const WORKFLOW_ARN_PATH: &str = "workflow";
pub(in crate::state) const CONNECTOR_ARN_PATH: &str = "connector";

/// How many characters of the identifier Transfer Family assigns follow its prefix: 17, for
/// every one of these resources (`CertificateId` `^cert-([0-9a-f]{17})$`, `ProfileId`
/// `^p-([0-9a-f]{17})$`, `WorkflowId` `^w-([a-z0-9]{17})$`, `ConnectorId`
/// `^c-([0-9a-f]{17})$`, each in Transfer Family's own model).
pub(in crate::state) const TRANSFER_ASSIGNED_ID_DIGITS: usize = 17;

/// The prefix each of those identifiers opens with, from the same patterns.
pub(in crate::state) const CERTIFICATE_ID_PREFIX: &str = "cert";
pub(in crate::state) const PROFILE_ID_PREFIX: &str = "p";
pub(in crate::state) const WORKFLOW_ID_PREFIX: &str = "w";
pub(in crate::state) const CONNECTOR_ID_PREFIX: &str = "c";

impl Resource {
    /// The operation that creates one of these resources, as Transfer Family's own model
    /// names it. A certificate is IMPORTED — that service takes the material rather than
    /// issuing anything — which is the create of the `AWS::Transfer::Certificate` type.
    fn create_operation(self) -> &'static str {
        match self {
            Self::Certificate => "ImportCertificate",
            Self::Profile => "CreateProfile",
            Self::Workflow => "CreateWorkflow",
            Self::Connector => "CreateConnector",
        }
    }

    /// The operation that reads one back, and the output member it answers the resource's
    /// description under.
    fn describe_operation(self) -> (&'static str, &'static str) {
        match self {
            Self::Certificate => ("DescribeCertificate", "Certificate"),
            Self::Profile => ("DescribeProfile", "Profile"),
            Self::Workflow => ("DescribeWorkflow", "Workflow"),
            Self::Connector => ("DescribeConnector", "Connector"),
        }
    }

    /// The operation that removes one.
    fn delete_operation(self) -> &'static str {
        match self {
            Self::Certificate => "DeleteCertificate",
            Self::Profile => "DeleteProfile",
            Self::Workflow => "DeleteWorkflow",
            Self::Connector => "DeleteConnector",
        }
    }

    /// The member the create answers the assigned identifier in, which is also the member
    /// every later call on the resource addresses it by — and the attribute the type
    /// publishes it as, the two being the same name.
    pub(in crate::state) fn id_member(self) -> &'static str {
        match self {
            Self::Certificate => CERTIFICATE_ID_ATTRIBUTE,
            Self::Profile => PROFILE_ID_ATTRIBUTE,
            Self::Workflow => WORKFLOW_ID_ATTRIBUTE,
            Self::Connector => CONNECTOR_ID_ATTRIBUTE,
        }
    }

    /// The prefix and the resource path of this resource's identifier and ARN.
    pub(in crate::state) fn id_prefix(self) -> &'static str {
        match self {
            Self::Certificate => CERTIFICATE_ID_PREFIX,
            Self::Profile => PROFILE_ID_PREFIX,
            Self::Workflow => WORKFLOW_ID_PREFIX,
            Self::Connector => CONNECTOR_ID_PREFIX,
        }
    }

    pub(in crate::state) fn arn_path(self) -> &'static str {
        match self {
            Self::Certificate => CERTIFICATE_ARN_PATH,
            Self::Profile => PROFILE_ARN_PATH,
            Self::Workflow => WORKFLOW_ARN_PATH,
            Self::Connector => CONNECTOR_ARN_PATH,
        }
    }

    /// The declared properties this layer carries onto the create.
    fn properties(self) -> &'static [&'static str] {
        match self {
            Self::Certificate => CERTIFICATE_PROPERTIES,
            Self::Profile => PROFILE_PROPERTIES,
            Self::Workflow => WORKFLOW_PROPERTIES,
            Self::Connector => CONNECTOR_PROPERTIES,
        }
    }

    /// The members the describe answers under the property's own name AND in the property's
    /// own shape, which is what a drift comparison can read as the resource's ACTUAL
    /// configuration.
    fn reported_properties(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Certificate => CERTIFICATE_REPORTED_PROPERTIES,
            Self::Profile => PROFILE_REPORTED_PROPERTIES,
            Self::Workflow => WORKFLOW_REPORTED_PROPERTIES,
            Self::Connector => CONNECTOR_REPORTED_PROPERTIES,
        }
    }
}

/// The `Tags` property every one of the four publishes, which each create takes under the
/// same member name as the `[{Key, Value}]` list that model's `Tag` shape spells.
const TAGS_PROPERTY: &str = "Tags";

/// `AWS::Transfer::Certificate`'s properties, which are `ImportCertificate`'s own members:
/// the certificate material, its chain and private key, the window it is active in, the
/// description and what the certificate is used for.
const CERTIFICATE_PROPERTIES: &[&str] = &[
    "ActiveDate",
    "Certificate",
    "CertificateChain",
    "Description",
    "InactiveDate",
    "PrivateKey",
    TAGS_PROPERTY,
    "Usage",
];

/// The two certificate properties that are modelled TIMESTAMPS (`CertDate`), which a
/// template writes as ISO-8601 text and an `awsJson1_1` request carries as seconds since the
/// epoch.
const CERTIFICATE_DATE_PROPERTIES: &[&str] = &["ActiveDate", "InactiveDate"];

/// `AWS::Transfer::Profile`'s properties, which are `CreateProfile`'s own members.
const PROFILE_PROPERTIES: &[&str] = &["As2Id", "CertificateIds", "ProfileType", TAGS_PROPERTY];

/// `AWS::Transfer::Workflow`'s properties, which are `CreateWorkflow`'s own members.
const WORKFLOW_PROPERTIES: &[&str] = &["Description", "OnExceptionSteps", "Steps", TAGS_PROPERTY];

/// `AWS::Transfer::Connector`'s properties, which are `CreateConnector`'s own members.
const CONNECTOR_PROPERTIES: &[&str] = &[
    "AccessRole",
    "As2Config",
    "LoggingRole",
    "SecurityPolicyName",
    "SftpConfig",
    TAGS_PROPERTY,
    "Url",
];

/// What `DescribeCertificate` reports back as the certificate's ACTUAL configuration, as
/// `(property, member)` pairs.
///
/// Only the members a description answers under the property's own name and in the
/// property's own shape are here. The certificate MATERIAL is not: `DescribedCertificate`
/// reports the certificate's own body and its chain, which are `@sensitive` members a
/// description may redact, and the private key is never reported at all — so comparing them
/// against the declaration would read as drift the declaration never asked for. The two
/// dates are not either: the wire carries a timestamp as a number while the declaration
/// writes text, and a property the actual document does not carry in the declaration's own
/// shape is not evidence of anything ([`super::drift`]).
const CERTIFICATE_REPORTED_PROPERTIES: &[(&str, &str)] =
    &[("Description", "Description"), ("Usage", "Usage")];

/// The same for a profile: the AS2 identifier, which side of the exchange the profile is,
/// and the certificates it names.
const PROFILE_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("As2Id", "As2Id"),
    ("CertificateIds", "CertificateIds"),
    ("ProfileType", "ProfileType"),
];

/// The same for a workflow: its description and the two step lists, each reported in the
/// shape the declaration states them in.
const WORKFLOW_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("Description", "Description"),
    ("OnExceptionSteps", "OnExceptionSteps"),
    ("Steps", "Steps"),
];

/// The same for a connector: the roles, the partner endpoint and the security policy.
///
/// The two CONFIGURATION structures are not here: a description reports them with every
/// documented default already materialised, so comparing one against a declaration that
/// names only some of their members would read as drift the declaration never asked for —
/// the reading [`TRANSFER_SERVER_REPORTED_PROPERTIES`] gives a server's own structured
/// members.
const CONNECTOR_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("AccessRole", "AccessRole"),
    ("LoggingRole", "LoggingRole"),
    ("SecurityPolicyName", "SecurityPolicyName"),
    ("Url", "Url"),
];

/// Create the certificate, profile, workflow or connector the declaration asks for, so a
/// client that deployed the stack reads the resource back through Transfer Family's own
/// describe and finds it in that service's own listing — rather than holding an identifier
/// nothing resolves.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, resource_kind.properties())?;
    let mut request = Map::new();
    if let Some(properties) = resource.properties.as_object() {
        for (property, value) in properties {
            if property == TAGS_PROPERTY {
                continue;
            }
            let carried = match value.as_str() {
                // A declared instant travels as the number the wire carries a timestamp as;
                // text that is no instant is passed on as written, so the owning service
                // answers for it rather than this layer silently dropping the member.
                Some(text) if CERTIFICATE_DATE_PROPERTIES.contains(&property.as_str()) => {
                    epoch_seconds(text).unwrap_or_else(|| value.clone())
                }
                _ => value.clone(),
            };
            request.insert(property.clone(), carried);
        }
    }
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(
            TAGS_PROPERTY.to_string(),
            tags_as_list(&tags, UPPER_CASED_TAG),
        );
    }
    let operation = resource_kind.create_operation();
    let answered = call_transfer(ctx, region, operation, &Value::Object(request)).await?;
    let id_member = resource_kind.id_member();
    let Some(assigned) = reported_text(&answered, id_member) else {
        // The create answered 2xx without the identifier its output models. Nothing
        // addresses one of these resources by an identity nothing assigned, so this is
        // reported as a failure rather than recorded as a resource with a physical id this
        // module invented.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{operation} answered no {id_member}"),
        });
    };
    let mut attributes = BTreeMap::new();
    attributes.insert(
        ARN_ATTRIBUTE.to_string(),
        transfer_resource_arn(region, resource_kind, &assigned),
    );
    attributes.insert(id_member.to_string(), assigned.clone());
    Ok(Created {
        physical_resource_id: Some(assigned),
        attributes,
    })
}

/// The ARN Transfer Family builds around an assigned identifier: that service's own
/// namespace, the Region the stack belongs to, the one account id this emulator mints, and
/// the resource path its `aws.api#arn` template states.
pub(in crate::state) fn transfer_resource_arn(
    region: &str,
    resource_kind: Resource,
    assigned: &str,
) -> String {
    ::emulator_server::emulator_arn(
        TRANSFER_SIGNING_NAME,
        region,
        &format!("{}/{assigned}", resource_kind.arn_path()),
    )
}

/// Delete the resource a stack created, addressed by the identifier Transfer Family assigned
/// it — this resource's physical id.
///
/// One that service no longer resolves the id to is already in the state the delete asks
/// for, judged on its not-found CODE and never on a message.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = resource_handle(resource_kind, physical_resource_id);
    match call_transfer(ctx, region, resource_kind.delete_operation(), &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == TRANSFER_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as Transfer Family reports it, for drift detection. One it
/// no longer resolves the id to was deleted, which is the `DELETED` drift status.
pub(super) async fn describe(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let (operation, member) = resource_kind.describe_operation();
    let request = resource_handle(resource_kind, physical_resource_id);
    match call_transfer(ctx, region, operation, &request).await {
        Ok(answered) => Ok(Some(reported_as_properties(
            answered.get(member).unwrap_or(&Value::Null),
            resource_kind.reported_properties(),
        ))),
        Err(refusal) if refusal.code == TRANSFER_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The request a call on ONE of these resources is addressed by: the single member that call
/// takes, carrying the identifier Transfer Family assigned.
fn resource_handle(resource_kind: Resource, assigned: &str) -> Value {
    let mut request = Map::new();
    request.insert(
        resource_kind.id_member().to_string(),
        Value::String(assigned.to_string()),
    );
    Value::Object(request)
}
