// SPDX-License-Identifier: CC0-1.0

//! Which RESOURCES of this account a served call addressed, as the record of that call
//! names them: the pairs CloudTrail reports in an event's `Resources`, which a lookup by
//! `ResourceName` or `ResourceType` selects an event by.
//!
//! A record names the resource a call acted on so that a client asking "what happened to
//! this role" finds it by resource lookup, and so that tooling grouping events by affected
//! resource sees every call that touched one. Which resource a call addressed is a function
//! of the request alone — the identifier member it carried — so it is read here, once for
//! the whole service, rather than per handler: an operation that names its own resource
//! names it the same way its neighbour does, and an operation nobody remembered to edit
//! would name none at all.
//!
//! Two readings, and nothing else:
//!
//! * the identifier MEMBER a request carries, whose name alone says which kind of resource
//!   its value names ([`IDENTIFIER_MEMBERS`]) — with the two creates whose member name is
//!   the operation's fact rather than the member's ([`NAMED_BY_OPERATION`]);
//! * the resource ARN a request carries ([`ARN_MEMBERS`]), whose own resource type says
//!   which kind it names ([`crate::state::iam_arn_resource`]), so a caller that addresses a
//!   resource by ARN and one that addresses it by name are recorded as the same resource.
//!
//! An identifier that names no IAM resource of a known kind contributes nothing rather than
//! a resource built from a value this service does not recognise.
//!
//! Both readings are taken over the document the record ALREADY carries, so a member whose
//! value this service's records withhold ([`super::management_events::OMITTED_MEMBERS`]) is
//! not there to be read: no value a record leaves out can reach a resource entry.

use ::service_common::management_events::{recorded_member_name, AuditedResource};

/// A kind of IAM resource a call can address, with the name AWS publishes for that resource
/// type — the name a record's `ResourceType` carries and a lookup filters on.
///
/// The set is the resources IAM itself mints an ARN for in this crate (`crate::state`'s
/// `role_arn`, `user_arn`, `group_arn`, `policy_arn`, `instance_profile_arn`,
/// `server_certificate_arn`, `virtual_mfa_device_arn`, `saml_provider_arn` and
/// `open_id_connect_provider_arn`): a call addresses a resource of this service only where
/// this service holds one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IamResource {
    /// An IAM role.
    Role,
    /// An IAM user.
    User,
    /// An IAM user group.
    Group,
    /// An EC2 instance profile.
    InstanceProfile,
    /// An uploaded server certificate.
    ServerCertificate,
    /// A virtual MFA device.
    VirtualMfaDevice,
    /// A customer managed policy — the standalone policy object a `PolicyArn` names, as
    /// against the inline policy a `PolicyName` names inside one entity, which is no
    /// resource of its own.
    ManagedPolicy,
    /// A SAML 2.0 identity provider.
    SamlProvider,
    /// An OpenID Connect identity provider.
    OidcProvider,
}

impl IamResource {
    /// Every kind, for the walk that resolves an ARN's own resource type to one of them.
    const ALL: &'static [Self] = &[
        Self::Role,
        Self::User,
        Self::Group,
        Self::InstanceProfile,
        Self::ServerCertificate,
        Self::VirtualMfaDevice,
        Self::ManagedPolicy,
        Self::SamlProvider,
        Self::OidcProvider,
    ];

    /// The `ResourceType` a record names this kind by: the resource-type name AWS publishes
    /// for this IAM resource — the name a CloudFormation template declares a resource of
    /// this kind by — in the `AWS::IAM::<kind>` form every resource type of this service
    /// carries. The two policy types are distinct there and are distinct here: a standalone
    /// managed policy is `AWS::IAM::ManagedPolicy`, while `AWS::IAM::Policy` is the INLINE
    /// policy embedded in one entity, which no record of this service names as a resource.
    pub(crate) const fn resource_type(self) -> &'static str {
        match self {
            Self::Role => "AWS::IAM::Role",
            Self::User => "AWS::IAM::User",
            Self::Group => "AWS::IAM::Group",
            Self::InstanceProfile => "AWS::IAM::InstanceProfile",
            Self::ServerCertificate => "AWS::IAM::ServerCertificate",
            Self::VirtualMfaDevice => "AWS::IAM::VirtualMFADevice",
            Self::ManagedPolicy => "AWS::IAM::ManagedPolicy",
            Self::SamlProvider => "AWS::IAM::SAMLProvider",
            Self::OidcProvider => "AWS::IAM::OIDCProvider",
        }
    }

    /// The resource TYPE word this kind's ARN carries, as the builders in `crate::state`
    /// write it.
    const fn arn_resource_type(self) -> &'static str {
        match self {
            Self::Role => "role",
            Self::User => "user",
            Self::Group => "group",
            Self::InstanceProfile => "instance-profile",
            Self::ServerCertificate => "server-certificate",
            Self::VirtualMfaDevice => "mfa",
            Self::ManagedPolicy => "policy",
            Self::SamlProvider => "saml-provider",
            Self::OidcProvider => "oidc-provider",
        }
    }

    /// Whether the WHOLE body of this kind's ARN is the resource's name.
    ///
    /// True for the two identity providers, whose ARN carries no path at all and whose name
    /// may itself hold a `/` — an OIDC provider is named by its issuer's host and path. For
    /// every other kind the body is the resource's path followed by its friendly name, so
    /// the name is the part after the last separator.
    const fn named_by_its_whole_arn_body(self) -> bool {
        matches!(self, Self::SamlProvider | Self::OidcProvider)
    }

    /// The resource `body` — the part of an ARN after its resource type — names: the whole
    /// body, or the friendly name at the end of a path.
    fn name_in_arn_body(self, body: &str) -> &str {
        if self.named_by_its_whole_arn_body() {
            body
        } else {
            body.rsplit('/').next().unwrap_or(body)
        }
    }
}

/// The identifier members whose NAME alone says which kind of resource their value names,
/// each with that kind.
///
/// Every one is the friendly name of the resource it names, as the model spells the member
/// (`smithy_query(query="operation", operation="CreateRole,CreateUser,CreateGroup,CreateInstanceProfile,UploadServerCertificate,CreateVirtualMFADevice")`
/// reports these as the identifier member of those requests). The member alone decides the
/// kind, so each row holds for EVERY operation that carries a member of that name — the
/// create that mints the resource, every read of it, every change to it and its delete.
const IDENTIFIER_MEMBERS: &[(&str, IamResource)] = &[
    ("RoleName", IamResource::Role),
    ("UserName", IamResource::User),
    ("GroupName", IamResource::Group),
    ("InstanceProfileName", IamResource::InstanceProfile),
    ("ServerCertificateName", IamResource::ServerCertificate),
    ("VirtualMFADeviceName", IamResource::VirtualMfaDevice),
];

/// The members whose name says which kind of resource their value names only for ONE
/// operation, each with the operation, the member and that kind.
///
/// `PolicyName` names a standalone managed policy on the create that mints one, and an
/// INLINE policy — part of the entity holding it, and no resource of its own — on every
/// other operation that carries it; `Name` names a SAML provider on the create that mints
/// one, and nothing of this service elsewhere. So neither member is read by name alone.
const NAMED_BY_OPERATION: &[(&str, &str, IamResource)] = &[
    ("CreatePolicy", "PolicyName", IamResource::ManagedPolicy),
    ("CreateSAMLProvider", "Name", IamResource::SamlProvider),
];

/// The members carrying the ARN of a resource this service holds, whose own resource type
/// names both the kind and the resource.
///
/// `PolicyArn` is the managed policy the attachment and policy-version operations address,
/// `SAMLProviderArn` and `OpenIDConnectProviderArn` the provider the operations of each
/// family address, `PermissionsBoundary` the managed policy a create or an update sets as
/// an entity's boundary, and `SerialNumber` an MFA device — whose serial "is the same as
/// the ARN" for a VIRTUAL device, while a hardware device's serial is no ARN and so names
/// no resource of this service.
const ARN_MEMBERS: &[&str] = &[
    "PolicyArn",
    "SAMLProviderArn",
    "OpenIDConnectProviderArn",
    "PermissionsBoundary",
    "SerialNumber",
];

/// The resources the call `operation` served addressed, from the identifiers its request
/// carried, in the order the tables above state and without a resource twice — two members
/// naming one resource are one entry, as one affected resource is one entry of an event's
/// `Resources`.
pub(crate) fn addressed_resources(
    operation: &str,
    request_parameters: &::serde_json::Value,
) -> Vec<AuditedResource> {
    let mut addressed: Vec<AuditedResource> = Vec::new();
    let mut add = |resource: Option<AuditedResource>| {
        if let Some(resource) = resource {
            if !addressed.contains(&resource) {
                addressed.push(resource);
            }
        }
    };
    for (member, kind) in IDENTIFIER_MEMBERS {
        add(named_resource(*kind, member_text(request_parameters, member)));
    }
    for (named, member, kind) in NAMED_BY_OPERATION {
        if *named == operation {
            add(named_resource(*kind, member_text(request_parameters, member)));
        }
    }
    for member in ARN_MEMBERS {
        add(resource_named_by_arn(member_text(
            request_parameters,
            member,
        )));
    }
    addressed
}

/// The resource of `kind` that `identifier` names, or `None` when the request carried no
/// such member or carried an empty one, which names nothing.
fn named_resource(kind: IamResource, identifier: Option<&str>) -> Option<AuditedResource> {
    let identifier = identifier?;
    (!identifier.is_empty())
        .then(|| AuditedResource::new(kind.resource_type(), identifier.to_string()))
}

/// The resource `arn` names: its kind, read off the ARN's own resource type, and its
/// friendly name, read off the body that follows.
///
/// `None` for a value that is no ARN of a resource this service holds — a hardware MFA
/// device's serial, an ARN of another service, an ARN whose resource type names no IAM
/// resource — so such a value is recorded as the parameter it is and names no resource.
fn resource_named_by_arn(arn: Option<&str>) -> Option<AuditedResource> {
    let (resource_type, body) = crate::state::iam_arn_resource(arn?)?;
    let kind = IamResource::ALL
        .iter()
        .find(|kind| kind.arn_resource_type() == resource_type)?;
    let name = kind.name_in_arn_body(body);
    (!name.is_empty()).then(|| AuditedResource::new(kind.resource_type(), name.to_string()))
}

/// The text a record's `requestParameters` holds at the modelled member `member`.
///
/// The document names its members the way a record spells them ([`recorded_member_name`]),
/// which is the one place that spelling is decided.
fn member_text<'a>(request_parameters: &'a ::serde_json::Value, member: &str) -> Option<&'a str> {
    request_parameters
        .get(recorded_member_name(member))
        .and_then(::serde_json::Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    /// The pairs a record would carry for `operation` called with `request_parameters`.
    fn reported(operation: &str, request_parameters: &::serde_json::Value) -> Vec<(String, String)> {
        addressed_resources(operation, request_parameters)
            .into_iter()
            .map(|resource| (resource.resource_type, resource.resource_name))
            .collect()
    }

    /// One row: the case, the operation that served the call, the `requestParameters` its
    /// record carries, and the pairs that record must name.
    type Row = (
        &'static str,
        &'static str,
        ::serde_json::Value,
        Vec<(&'static str, &'static str)>,
    );

    /// RULE: a record names each IAM resource the request identified, by the resource's own
    /// AWS resource type and its friendly name.
    ///
    /// The rows differ along what the rule generalises over: the kind of resource, whether
    /// the request identified it by name or by ARN, how many resources one request
    /// identifies, whether the resource sits under a path, and whether the identifier names
    /// a resource of this service at all.
    #[test]
    fn a_record_names_every_resource_the_request_identified() {
        let rows: Vec<Row> = vec![
            (
                "a role created by name",
                "CreateRole",
                json!({"roleName": "Audited", "path": "/"}),
                vec![("AWS::IAM::Role", "Audited")],
            ),
            (
                "a role read back",
                "GetRole",
                json!({"roleName": "Audited"}),
                vec![("AWS::IAM::Role", "Audited")],
            ),
            (
                "a user",
                "CreateUser",
                json!({"userName": "Alice"}),
                vec![("AWS::IAM::User", "Alice")],
            ),
            (
                "a group and the user added to it, both named",
                "AddUserToGroup",
                json!({"userName": "Alice", "groupName": "Admins"}),
                vec![
                    ("AWS::IAM::User", "Alice"),
                    ("AWS::IAM::Group", "Admins"),
                ],
            ),
            (
                "an instance profile",
                "CreateInstanceProfile",
                json!({"instanceProfileName": "Fleet"}),
                vec![("AWS::IAM::InstanceProfile", "Fleet")],
            ),
            (
                "a server certificate",
                "UploadServerCertificate",
                json!({"serverCertificateName": "Edge", "certificateBody": "-----BEGIN"}),
                vec![("AWS::IAM::ServerCertificate", "Edge")],
            ),
            (
                "a virtual MFA device created by name",
                "CreateVirtualMFADevice",
                json!({"virtualMFADeviceName": "Phone"}),
                vec![("AWS::IAM::VirtualMFADevice", "Phone")],
            ),
            (
                "a virtual MFA device addressed by the ARN its serial is",
                "TagMFADevice",
                json!({"serialNumber": "arn:aws:iam::123456789012:mfa/Phone"}),
                vec![("AWS::IAM::VirtualMFADevice", "Phone")],
            ),
            (
                "a hardware MFA device, whose serial is no ARN",
                "EnableMFADevice",
                json!({"userName": "Alice", "serialNumber": "GAHT12345678"}),
                vec![("AWS::IAM::User", "Alice")],
            ),
            (
                "a managed policy created by name",
                "CreatePolicy",
                json!({"policyName": "ReadOnlyish", "policyDocument": "{}"}),
                vec![("AWS::IAM::ManagedPolicy", "ReadOnlyish")],
            ),
            (
                "an inline policy, which is no resource of its own",
                "PutRolePolicy",
                json!({"roleName": "Audited", "policyName": "Inline", "policyDocument": "{}"}),
                vec![("AWS::IAM::Role", "Audited")],
            ),
            (
                "a role and the managed policy attached to it",
                "AttachRolePolicy",
                json!({
                    "roleName": "Audited",
                    "policyArn": "arn:aws:iam::123456789012:policy/ReadOnlyish",
                }),
                vec![
                    ("AWS::IAM::Role", "Audited"),
                    ("AWS::IAM::ManagedPolicy", "ReadOnlyish"),
                ],
            ),
            (
                "a managed policy under a path, named by the last segment of its ARN",
                "GetPolicy",
                json!({"policyArn": "arn:aws:iam::123456789012:policy/team/dev/ReadOnlyish"}),
                vec![("AWS::IAM::ManagedPolicy", "ReadOnlyish")],
            ),
            (
                "a user and the boundary policy set on it",
                "PutUserPermissionsBoundary",
                json!({
                    "userName": "Alice",
                    "permissionsBoundary": "arn:aws:iam::123456789012:policy/Boundary",
                }),
                vec![
                    ("AWS::IAM::User", "Alice"),
                    ("AWS::IAM::ManagedPolicy", "Boundary"),
                ],
            ),
            (
                "a SAML provider created by name",
                "CreateSAMLProvider",
                json!({"name": "Corp", "sAMLMetadataDocument": "<md/>"}),
                vec![("AWS::IAM::SAMLProvider", "Corp")],
            ),
            (
                "a SAML provider addressed by ARN",
                "GetSAMLProvider",
                json!({"sAMLProviderArn": "arn:aws:iam::123456789012:saml-provider/Corp"}),
                vec![("AWS::IAM::SAMLProvider", "Corp")],
            ),
            (
                "an OIDC provider, whose name is its issuer's host and path",
                "GetOpenIDConnectProvider",
                json!({
                    "openIDConnectProviderArn":
                        "arn:aws:iam::123456789012:oidc-provider/idp.example.org/id/A1",
                }),
                vec![(
                    "AWS::IAM::OIDCProvider",
                    "idp.example.org/id/A1",
                )],
            ),
            (
                "an ARN of another service, which names no resource of this one",
                "AttachRolePolicy",
                json!({
                    "roleName": "Audited",
                    "policyArn": "arn:aws:s3:::a-bucket",
                }),
                vec![("AWS::IAM::Role", "Audited")],
            ),
            (
                "a call that identifies no resource at all",
                "ListUsers",
                json!({"maxItems": 10}),
                Vec::new(),
            ),
            (
                "a call the permission check stopped, whose record carries no parameters",
                "CreateRole",
                ::serde_json::Value::Null,
                Vec::new(),
            ),
        ];

        for (case, operation, request_parameters, expected) in rows {
            let named = reported(operation, &request_parameters);
            let expected: Vec<(String, String)> = expected
                .into_iter()
                .map(|(resource_type, name)| (resource_type.to_string(), name.to_string()))
                .collect();
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE, read the other way: one resource named twice by one request is one entry.
    #[test]
    fn a_resource_named_twice_is_one_entry() {
        // `CreateRole` with a boundary that is the role's own name is not possible, so the
        // repetition is driven through the two readings that CAN name one resource: a
        // policy's ARN and the same policy's ARN as a boundary.
        let named = reported(
            "CreateUser",
            &json!({
                "userName": "Alice",
                "permissionsBoundary": "arn:aws:iam::123456789012:policy/Boundary",
                "policyArn": "arn:aws:iam::123456789012:policy/Boundary",
            }),
        );
        let expected = vec![
            ("AWS::IAM::User".to_string(), "Alice".to_string()),
            (
                "AWS::IAM::ManagedPolicy".to_string(),
                "Boundary".to_string(),
            ),
        ];
        assert_eq!(
            named, expected,
            "case the same policy named twice: expected {expected:?}, got {named:?}"
        );
    }

    /// Every kind's ARN resource type is the one the ARN builders of this crate write, so an
    /// ARN this service minted is read back as the kind it names.
    #[test]
    fn every_kind_is_read_back_out_of_the_arn_this_service_mints() {
        let minted: Vec<(IamResource, String)> = vec![
            (IamResource::Role, crate::state::role_arn("/", "Audited")),
            (IamResource::User, crate::state::user_arn("/", "Alice")),
            (IamResource::Group, crate::state::group_arn("/", "Admins")),
            (
                IamResource::InstanceProfile,
                crate::state::instance_profile_arn("/", "Fleet"),
            ),
            (
                IamResource::ServerCertificate,
                crate::state::server_certificate_arn("/", "Edge"),
            ),
            (
                IamResource::VirtualMfaDevice,
                crate::state::virtual_mfa_device_arn("/", "Phone"),
            ),
            (
                IamResource::ManagedPolicy,
                crate::state::policy_arn("/", "ReadOnlyish"),
            ),
            (
                IamResource::SamlProvider,
                crate::state::saml_provider_arn("Corp"),
            ),
            (
                IamResource::OidcProvider,
                crate::state::open_id_connect_provider_arn("https://idp.example.org/id/A1"),
            ),
        ];
        let expected_names = [
            "Audited",
            "Alice",
            "Admins",
            "Fleet",
            "Edge",
            "Phone",
            "ReadOnlyish",
            "Corp",
            "idp.example.org/id/A1",
        ];
        for ((kind, arn), expected_name) in minted.into_iter().zip(expected_names) {
            let read = resource_named_by_arn(Some(&arn));
            let expected = Some(AuditedResource::new(
                kind.resource_type(),
                expected_name.to_string(),
            ));
            assert_eq!(
                read, expected,
                "case {kind:?} ({arn:?}): expected {expected:?}, got {read:?}"
            );
        }
    }
}
