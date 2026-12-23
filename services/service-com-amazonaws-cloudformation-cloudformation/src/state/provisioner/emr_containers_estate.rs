// SPDX-License-Identifier: CC0-1.0

//! The other two Amazon EMR on EKS resources a template declares beside its virtual cluster: the
//! JOB TEMPLATE an `AWS::EMRContainers::JobTemplate` declares and the SECURITY CONFIGURATION an
//! `AWS::EMRContainers::SecurityConfiguration` declares. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`, beside the virtual cluster's
//! ([`super::emr_containers_virtual_clusters`], whose signing name and ARN conventions these
//! share).
//!
//! ## Why each resource is really created
//!
//! Neither create takes an identifier for the resource. `CreateJobTemplate` takes the name the
//! template is called by, the `jobTemplateData` a job run started from it carries and the key it
//! is encrypted under, and answers the `id` that service MINTED (`ResourceIdString`,
//! `@pattern ^[0-9a-z]+$`) beside the `arn` it built around it; `CreateSecurityConfiguration`
//! takes the name, the container provider and the `securityConfigurationData` and answers the same
//! pair. The ARN is what each type's `Ref` returns — so it is the resource's physical id — and the
//! id inside it is the handle `DescribeJobTemplate`/`DeleteJobTemplate` and
//! `DescribeSecurityConfiguration`/`DeleteSecurityConfiguration` each address one by, published as
//! the type's own `Id` attribute. A stack that reported either created while nothing created it
//! would hand a client an ARN EMR on EKS answers nothing for and an account in which
//! `ListJobTemplates` and `ListSecurityConfigurations` report no such resource at all.
//!
//! Each create is therefore followed by that service's own READ of what it made: the `createdBy`
//! the type publishes is reported by the read and by no create, and reading the resource back is
//! also what makes the stack's report of it a resource the owning service really holds.
//!
//! ## The properties
//!
//! Every property of each type IS a member of its create under the same name with a lower-cased
//! initial, nested members included ([`camel_cased`]) — with the three maps whose KEYS are the
//! CALLER's own names rather than modelled members carried through verbatim: a job template's
//! `JobTemplateData.JobTags`, its `JobTemplateData.ParameterConfiguration` (keyed by the template
//! parameters the author named) and the `Properties` of each entry of its
//! `ConfigurationOverrides.ApplicationConfiguration` (keyed by the settings of a classification,
//! the same `Configuration` list the sibling EMR control plane takes — [`configuration_list`]).
//!
//! WHERE a member lands is the security configuration's own question: a resource type's schema may
//! FLATTEN a wrapper structure its API nests, so every member of the configuration data is carried
//! to the place that API holds it at ([`SECURITY_CONFIGURATION_DATA_PLACES`]) rather than to
//! wherever the declaration happened to state it.
//!
//! `Tags` is the usual `[{Key, Value}]` list while each create takes a tag MAP, so the tags
//! CloudFormation gives the resource travel beside the declaration's own in that shape
//! ([`tags_of`], [`tags_as_map`]). They are applied on the CREATE alone and never reconciled
//! afterwards: that service's tag plane addresses a resource by an ARN its `RsiArn` member admits
//! only the virtual-cluster form of
//! (`^arn:(aws[a-zA-Z0-9-]*):emr-containers:.+:(\d{12}):/virtualclusters/.+$`), so no call of it
//! can tag a job template or a security configuration — which is also why a changed tag set is a
//! property that REPLACES either resource rather than one applied in place
//! ([`EMRCONTAINERS_JOB_TEMPLATE_REPLACEMENT_PROPERTIES`]).
//!
//! A declared property no arm carries is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]): a job template reported created without the job driver its
//! declaration named is the shallow success these arms exist to avoid.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here judges a declared value. A job template has to be able to produce a job run, and
//! whether the `jobDriver` it carries names exactly one driver is EMR on EKS' own question — so a
//! declaration it refuses is reported as this resource's create failure and rolls the stack back,
//! which is what a client calling that service directly would see.

use super::*;

/// The two resource types this file's arms provision. Their namespace segment is the one the
/// published CloudFormation resource reference spells the family with (`EMRContainers`), the same
/// one the virtual cluster's type carries.
pub(in crate::state) const EMRCONTAINERS_JOB_TEMPLATE: &str = "AWS::EMRContainers::JobTemplate";
pub(in crate::state) const EMRCONTAINERS_SECURITY_CONFIGURATION: &str =
    "AWS::EMRContainers::SecurityConfiguration";

/// The collections the two creates are bound to (`POST /jobtemplates`,
/// `POST /securityconfigurations`). ONE resource is addressed under each by the id that service
/// minted (`GET`/`DELETE /jobtemplates/{id}`, `GET`/`DELETE /securityconfigurations/{id}`).
const JOB_TEMPLATES_URI: &str = "/jobtemplates";
const SECURITY_CONFIGURATIONS_URI: &str = "/securityconfigurations";

/// The resource path each ARN carries before the identifier that service minted, read off the
/// modelled `JobTemplateArn` and `SecurityConfigurationArn` patterns
/// (`…:emr-containers:.+:(\d{12}):\/jobtemplates\/[0-9a-zA-Z]+$` and its
/// `\/securityconfigurations\/` counterpart) — so the STAND-IN the naming rules compute before the
/// create is of that same form. The leading `/` is the pattern's own: this service's ARNs carry
/// their resource path under one.
pub(in crate::state) const EMRCONTAINERS_JOB_TEMPLATE_ARN_PATH: &str = "/jobtemplates";
pub(in crate::state) const EMRCONTAINERS_SECURITY_CONFIGURATION_ARN_PATH: &str =
    "/securityconfigurations";

/// How many characters the identifier that service mints for one of these holds, and the salt that
/// keeps each stand-in apart from every other identifier derived for one resource
/// (`derived_digits`). The same width the virtual cluster's id carries, that service minting every
/// `ResourceIdString` the same way.
pub(in crate::state) const EMRCONTAINERS_RESOURCE_ID_CHARACTERS: usize = 25;
pub(in crate::state) const EMRCONTAINERS_JOB_TEMPLATE_ID_SALT: &str = "emr-containers/jobtemplate";
pub(in crate::state) const EMRCONTAINERS_SECURITY_CONFIGURATION_ID_SALT: &str =
    "emr-containers/securityconfiguration";

/// The attributes each type publishes, in the sorted order a resource's own attribute map holds
/// them in: the ARN EMR on EKS built — which is also what `Ref` returns and so this resource's
/// identity — the principal that service recorded as having created the resource, and the id it
/// minted.
pub(in crate::state) const EMRCONTAINERS_RESOURCE_ATTRIBUTES: &[&str] = &[
    EMRCONTAINERS_ARN_ATTRIBUTE,
    EMRCONTAINERS_CREATED_BY_ATTRIBUTE,
    EMRCONTAINERS_ID_ATTRIBUTE,
];
pub(in crate::state) const EMRCONTAINERS_ARN_ATTRIBUTE: &str = "Arn";
pub(in crate::state) const EMRCONTAINERS_CREATED_BY_ATTRIBUTE: &str = "CreatedBy";
pub(in crate::state) const EMRCONTAINERS_ID_ATTRIBUTE: &str = "Id";

/// Every property of each type, `Name` aside: that service publishes no update of either resource
/// at all — its only update is `UpdateVirtualCluster` — so every value a declaration states is
/// fixed once the resource exists and restating one asks for a DIFFERENT resource. `Tags` is among
/// them here, unlike the virtual cluster's, because no call of that service's tag plane addresses
/// one of these (see the module docs). (`Name` is in that position too, which
/// `name_is_create_only` already holds every type to.)
pub(in crate::state) const EMRCONTAINERS_JOB_TEMPLATE_REPLACEMENT_PROPERTIES: &[&str] =
    &["JobTemplateData", "KmsKeyArn", "Tags"];
pub(in crate::state) const EMRCONTAINERS_SECURITY_CONFIGURATION_REPLACEMENT_PROPERTIES: &[&str] =
    &["ContainerProvider", "SecurityConfigurationData", "Tags"];

/// The operations this module calls, as that service's own model names them.
const CREATE_JOB_TEMPLATE: &str = "CreateJobTemplate";
const DESCRIBE_JOB_TEMPLATE: &str = "DescribeJobTemplate";
const DELETE_JOB_TEMPLATE: &str = "DeleteJobTemplate";
const CREATE_SECURITY_CONFIGURATION: &str = "CreateSecurityConfiguration";
const DESCRIBE_SECURITY_CONFIGURATION: &str = "DescribeSecurityConfiguration";
const DELETE_SECURITY_CONFIGURATION: &str = "DeleteSecurityConfiguration";

/// The error code that service answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 400 of each read) — judged on the CODE and never on
/// a message that carries the request's own values.
const EMRCONTAINERS_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The members an answer carries each resource's identity and record in.
const JOB_TEMPLATE_MEMBER: &str = "jobTemplate";
const SECURITY_CONFIGURATION_MEMBER: &str = "securityConfiguration";
const ID_MEMBER: &str = "id";
const ARN_MEMBER: &str = "arn";
const NAME_MEMBER: &str = "name";
const CREATED_BY_MEMBER: &str = "createdBy";
const KMS_KEY_ARN_MEMBER: &str = "kmsKeyArn";
const JOB_TEMPLATE_DATA_MEMBER: &str = "jobTemplateData";
const SECURITY_CONFIGURATION_DATA_MEMBER: &str = "securityConfigurationData";
const CONTAINER_PROVIDER_MEMBER: &str = "containerProvider";
const TAGS_MEMBER: &str = "tags";

/// The SCALAR properties of each type and the member each is carried as.
const JOB_TEMPLATE_SCALARS: &[(&str, &str)] = &[("Name", NAME_MEMBER), ("KmsKeyArn", KMS_KEY_ARN_MEMBER)];
const SECURITY_CONFIGURATION_SCALARS: &[(&str, &str)] = &[("Name", NAME_MEMBER)];

/// The members of a job template's `JobTemplateData` whose KEYS or nesting need more than a
/// re-cased initial, and the member of its `ConfigurationOverrides` that is a `Configuration`
/// list.
const CONFIGURATION_OVERRIDES_PROPERTY: &str = "ConfigurationOverrides";
const PARAMETER_CONFIGURATION_PROPERTY: &str = "ParameterConfiguration";
const JOB_TAGS_PROPERTY: &str = "JobTags";
const APPLICATION_CONFIGURATION_PROPERTY: &str = "ApplicationConfiguration";

/// The STRUCTURED properties the declaration states whose every member — nested members included —
/// is the API's own member with a lower-cased initial, so [`camel_cased`] alone carries each.
const JOB_TEMPLATE_DATA_PROPERTY: &str = "JobTemplateData";
const SECURITY_CONFIGURATION_DATA_PROPERTY: &str = "SecurityConfigurationData";
const CONTAINER_PROVIDER_PROPERTY: &str = "ContainerProvider";
const TAGS_PROPERTY: &str = "Tags";

/// Every property of each type these arms carry onto the owning API, so a declaration stating one
/// outside the set is REFUSED rather than reported as created without it
/// ([`refuse_unmapped_properties`]).
const JOB_TEMPLATE_MAPPED_PROPERTIES: &[&str] =
    &[JOB_TEMPLATE_DATA_PROPERTY, "KmsKeyArn", "Name", TAGS_PROPERTY];
const SECURITY_CONFIGURATION_MAPPED_PROPERTIES: &[&str] = &[
    CONTAINER_PROVIDER_PROPERTY,
    "Name",
    SECURITY_CONFIGURATION_DATA_PROPERTY,
    TAGS_PROPERTY,
];

/// The `@idempotencyToken` each create REQUIRES (`clientToken`, `@length(1..64)` over `\S`), and
/// how many characters the one this provisioner sends holds.
///
/// DERIVED from the resource's own computed physical id — itself a function of the stack and the
/// resource's logical id — so a create repeated for one declaration (a rollback that is resumed)
/// asks for the SAME resource rather than a second one, which is exactly what that member's own
/// ledger is for.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The members a read of a job template reports under the properties the type declares them as,
/// for drift detection.
///
/// `JobTemplateData` is NOT among them, and neither is `Tags`: the first carries maps keyed by the
/// caller's own names, which no re-casing can turn back into the declaration's spelling, and the
/// second is a set no call of that service changes once the create applied it. A property no read
/// reports is no evidence of anything ([`super::drift`]).
const JOB_TEMPLATE_REPORTED_PROPERTIES: &[(&str, &str)] =
    &[("Name", NAME_MEMBER), ("KmsKeyArn", KMS_KEY_ARN_MEMBER)];

/// ...and the members a read of a security configuration reports the same way. Its
/// `SecurityConfigurationData` is NOT among them: that structure's own nesting is the resource
/// TYPE's, which a report of the API's members cannot be turned back into
/// ([`SECURITY_CONFIGURATION_DATA_PLACES`] says why), so no member of it is reported rather than
/// one reported under a spelling the declaration need not have used.
const SECURITY_CONFIGURATION_REPORTED_PROPERTIES: &[(&str, &str)] = &[("Name", NAME_MEMBER)];

/// Where each member of the `securityConfigurationData` tree lives in the API's own document: the
/// chain of members leading from that document down to the structure that HOLDS it. Source:
/// `smithy_query(query="shape", shape="SecurityConfigurationData")` of that service's model and
/// every structure it reaches.
///
/// A resource type's property names are its API members with an upper-cased initial, but neither
/// WHERE a type's schema states one nor the CASE it spells an initialism in need match that API: a
/// schema may FLATTEN a wrapper structure, stating the member the wrapper holds directly, and it
/// may spell a member's leading initialism in full upper case. So each declared member is resolved
/// against this catalogue without regard to case and carried to the place it names, under that
/// API's own spelling; a member no row names stays where the declaration states it, so that
/// operation's own validation is what refuses it rather than this placing it by guess
/// ([`place_members`]).
const SECURITY_CONFIGURATION_DATA_PLACES: &[(&str, &[&str])] = &[
    ("authorizationConfiguration", &[]),
    ("authenticationConfiguration", &[]),
    ("lakeFormationConfiguration", &["authorizationConfiguration"]),
    ("encryptionConfiguration", &["authorizationConfiguration"]),
    (
        "authorizedSessionTagValue",
        &["authorizationConfiguration", "lakeFormationConfiguration"],
    ),
    (
        "queryEngineRoleArn",
        &["authorizationConfiguration", "lakeFormationConfiguration"],
    ),
    (
        "secureNamespaceInfo",
        &["authorizationConfiguration", "lakeFormationConfiguration"],
    ),
    (
        "clusterId",
        &[
            "authorizationConfiguration",
            "lakeFormationConfiguration",
            "secureNamespaceInfo",
        ],
    ),
    (
        "namespace",
        &[
            "authorizationConfiguration",
            "lakeFormationConfiguration",
            "secureNamespaceInfo",
        ],
    ),
    (
        "inTransitEncryptionConfiguration",
        &["authorizationConfiguration", "encryptionConfiguration"],
    ),
    (
        "tlsCertificateConfiguration",
        &[
            "authorizationConfiguration",
            "encryptionConfiguration",
            "inTransitEncryptionConfiguration",
        ],
    ),
    (
        "certificateProviderType",
        &[
            "authorizationConfiguration",
            "encryptionConfiguration",
            "inTransitEncryptionConfiguration",
            "tlsCertificateConfiguration",
        ],
    ),
    (
        "publicCertificateSecretArn",
        &[
            "authorizationConfiguration",
            "encryptionConfiguration",
            "inTransitEncryptionConfiguration",
            "tlsCertificateConfiguration",
        ],
    ),
    (
        "privateCertificateSecretArn",
        &[
            "authorizationConfiguration",
            "encryptionConfiguration",
            "inTransitEncryptionConfiguration",
            "tlsCertificateConfiguration",
        ],
    ),
    (
        "identityCenterConfiguration",
        &["authenticationConfiguration"],
    ),
    (
        "enableIdentityCenter",
        &["authenticationConfiguration", "identityCenterConfiguration"],
    ),
    (
        "identityCenterApplicationAssignmentRequired",
        &["authenticationConfiguration", "identityCenterConfiguration"],
    ),
    (
        "identityCenterInstanceArn",
        &["authenticationConfiguration", "identityCenterConfiguration"],
    ),
    (
        "emrIdentityCenterApplicationArn",
        &["authenticationConfiguration", "identityCenterConfiguration"],
    ),
    ("iamConfiguration", &["authenticationConfiguration"]),
    (
        "systemRole",
        &["authenticationConfiguration", "iamConfiguration"],
    ),
];

/// Create the job template an `AWS::EMRContainers::JobTemplate` declares, in Amazon EMR on EKS
/// itself — so a client that deployed the stack reads it back through that service's own
/// `DescribeJobTemplate`, finds it in `ListJobTemplates` under the name the declaration gave it,
/// and can start job runs from it.
///
/// The declaration IS the request, with the job template data re-cased onto the members that call
/// takes ([`job_template_data`]) and the declared tags beside the ones CloudFormation gives the
/// resource as the tag MAP it takes.
///
/// The identity is that service's: the `arn` it built becomes this resource's physical id — the
/// type's primary identifier, which its `Ref` returns — and the `id` it minted and the `createdBy`
/// its own read reports are the other two attributes the type publishes.
pub(super) async fn create_emr_containers_job_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, JOB_TEMPLATE_MAPPED_PROPERTIES)?;
    let properties = resource.properties.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, JOB_TEMPLATE_SCALARS, &mut request);
    if let Some(declared) = properties.get(JOB_TEMPLATE_DATA_PROPERTY) {
        request.insert(
            JOB_TEMPLATE_DATA_MEMBER.to_string(),
            job_template_data(declared)?,
        );
    }
    created_resource(
        ctx,
        region,
        resource,
        propagated,
        CreatedResource {
            operation: CREATE_JOB_TEMPLATE,
            collection: JOB_TEMPLATES_URI,
            read: DESCRIBE_JOB_TEMPLATE,
            record: JOB_TEMPLATE_MEMBER,
            request,
        },
    )
    .await
}

/// Create the security configuration an `AWS::EMRContainers::SecurityConfiguration` declares, in
/// Amazon EMR on EKS itself — so a client that deployed the stack reads the in-transit certificate
/// and Lake Formation settings back through that service's own `DescribeSecurityConfiguration` and
/// finds the configuration in `ListSecurityConfigurations`.
///
/// Every member of `ContainerProvider` is the API's own under a lower-cased initial, nested members
/// included, so [`camel_cased`] carries that structure whole; the security configuration data is
/// carried onto the places that API nests its members at ([`security_configuration_data`]).
pub(super) async fn create_emr_containers_security_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, SECURITY_CONFIGURATION_MAPPED_PROPERTIES)?;
    let properties = resource.properties.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, SECURITY_CONFIGURATION_SCALARS, &mut request);
    if let Some(declared) = properties.get(SECURITY_CONFIGURATION_DATA_PROPERTY) {
        request.insert(
            SECURITY_CONFIGURATION_DATA_MEMBER.to_string(),
            security_configuration_data(declared)?,
        );
    }
    if let Some(declared) = properties.get(CONTAINER_PROVIDER_PROPERTY) {
        request.insert(
            CONTAINER_PROVIDER_MEMBER.to_string(),
            camel_cased(declared, 0)?,
        );
    }
    created_resource(
        ctx,
        region,
        resource,
        propagated,
        CreatedResource {
            operation: CREATE_SECURITY_CONFIGURATION,
            collection: SECURITY_CONFIGURATIONS_URI,
            read: DESCRIBE_SECURITY_CONFIGURATION,
            record: SECURITY_CONFIGURATION_MEMBER,
            request,
        },
    )
    .await
}

/// What one of these creates is: the operation it is, the collection it is bound to, the read that
/// answers the resource it made, the member that read carries the record under, and the members
/// the declaration already put in the request.
struct CreatedResource {
    operation: &'static str,
    collection: &'static str,
    read: &'static str,
    record: &'static str,
    request: Map<String, Value>,
}

/// The one create both arms above are: the declaration's own members with the idempotency token
/// and the tag map added, posted to the collection, and the resource READ BACK by the id that
/// service minted so the stack publishes a resource EMR on EKS really holds.
///
/// A create that answered without an `id` and an `arn`, and a read that answers nothing for the id
/// it just minted, are each a FAILED create rather than a created resource: there would be no
/// handle a client could call that service with, and nothing for the stack to publish.
async fn created_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
    created: CreatedResource,
) -> Result<Created, Refusal> {
    let CreatedResource {
        operation,
        collection,
        read,
        record,
        mut request,
    } = created;
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(crate::state::stable_identifier_digits(
            &resource.physical_resource_id,
            CLIENT_TOKEN_CHARS,
        )),
    );
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    let answered = call_rest_json_named(
        ctx,
        emr_containers_virtual_clusters::EMRCONTAINERS_SIGNING_NAME,
        region,
        operation,
        "POST",
        collection,
        Some(&Value::Object(request)),
    )
    .await?;
    let id = reported_text(&answered, ID_MEMBER).unwrap_or_default();
    let arn = reported_text(&answered, ARN_MEMBER).unwrap_or_default();
    if id.is_empty() || arn.is_empty() {
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "the Amazon EMR on EKS control plane answered {operation} without an {ID_MEMBER} \
                 and an {ARN_MEMBER}"
            ),
        });
    }
    let Some(reported) = read_resource(ctx, region, read, record, collection, &id).await? else {
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "the Amazon EMR on EKS control plane answered {operation} with the {ID_MEMBER} \
                 {id} and then reported no such resource"
            ),
        });
    };
    let mut attributes = BTreeMap::from([
        (EMRCONTAINERS_ARN_ATTRIBUTE.to_string(), arn.clone()),
        (EMRCONTAINERS_ID_ATTRIBUTE.to_string(), id),
    ]);
    if let Some(created_by) = reported_text(&reported, CREATED_BY_MEMBER) {
        attributes.insert(EMRCONTAINERS_CREATED_BY_ATTRIBUTE.to_string(), created_by);
    }
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Delete the job template a stack created, by the id EMR on EKS minted for it.
///
/// One that service no longer holds is already in the state the delete asks for: that operation
/// models no not-found error at all, refusing such a request as invalid, so the resource is read
/// first and a delete it still refuses as not-found is reported as done.
pub(super) async fn delete_emr_containers_job_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    delete_resource(
        ctx,
        region,
        resource,
        DeletedResource {
            read: DESCRIBE_JOB_TEMPLATE,
            delete: DELETE_JOB_TEMPLATE,
            record: JOB_TEMPLATE_MEMBER,
            collection: JOB_TEMPLATES_URI,
            arn_path: EMRCONTAINERS_JOB_TEMPLATE_ARN_PATH,
        },
    )
    .await
}

/// Delete the security configuration a stack created, the same way and for the same reason.
pub(super) async fn delete_emr_containers_security_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    delete_resource(
        ctx,
        region,
        resource,
        DeletedResource {
            read: DESCRIBE_SECURITY_CONFIGURATION,
            delete: DELETE_SECURITY_CONFIGURATION,
            record: SECURITY_CONFIGURATION_MEMBER,
            collection: SECURITY_CONFIGURATIONS_URI,
            arn_path: EMRCONTAINERS_SECURITY_CONFIGURATION_ARN_PATH,
        },
    )
    .await
}

/// What one of these deletes is: the read that says whether the resource is still there, the
/// delete that takes it away, the member that read carries the record under, the collection both
/// address, and the path the resource's ARN carries its id under.
struct DeletedResource {
    read: &'static str,
    delete: &'static str,
    record: &'static str,
    collection: &'static str,
    arn_path: &'static str,
}

/// The one delete both arms above are: nothing to do for a resource that service no longer holds,
/// and otherwise the delete addressed by the id it minted.
async fn delete_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    deleted: DeletedResource,
) -> Result<(), Refusal> {
    let DeletedResource {
        read,
        delete,
        record,
        collection,
        arn_path,
    } = deleted;
    let id = minted_id(resource, arn_path);
    if read_resource(ctx, region, read, record, collection, &id)
        .await?
        .is_none()
    {
        return Ok(());
    }
    match call_rest_json_named(
        ctx,
        emr_containers_virtual_clusters::EMRCONTAINERS_SIGNING_NAME,
        region,
        delete,
        "DELETE",
        &resource_uri(collection, &id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == EMRCONTAINERS_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The job template's configuration as that service reports it, for drift detection: its own
/// record, read by the id inside the ARN the stack published, projected onto the property names
/// the type declares those members as ([`JOB_TEMPLATE_REPORTED_PROPERTIES`]). One it no longer
/// holds was deleted — which is what `None` reports.
pub(super) async fn describe_emr_containers_job_template(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let id = minted_id(resource, EMRCONTAINERS_JOB_TEMPLATE_ARN_PATH);
    let Some(reported) = read_resource(
        ctx,
        region,
        DESCRIBE_JOB_TEMPLATE,
        JOB_TEMPLATE_MEMBER,
        JOB_TEMPLATES_URI,
        &id,
    )
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(reported_as_properties(
        &reported,
        JOB_TEMPLATE_REPORTED_PROPERTIES,
    )))
}

/// The security configuration's configuration as that service reports it, the same way.
pub(super) async fn describe_emr_containers_security_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let id = minted_id(resource, EMRCONTAINERS_SECURITY_CONFIGURATION_ARN_PATH);
    let Some(reported) = read_resource(
        ctx,
        region,
        DESCRIBE_SECURITY_CONFIGURATION,
        SECURITY_CONFIGURATION_MEMBER,
        SECURITY_CONFIGURATIONS_URI,
        &id,
    )
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(reported_as_properties(
        &reported,
        SECURITY_CONFIGURATION_REPORTED_PROPERTIES,
    )))
}

/// The declared security configuration data as the `securityConfigurationData` the create takes:
/// every member under the name that API spells it with, AT THE PLACE that API nests it
/// ([`SECURITY_CONFIGURATION_DATA_PLACES`]).
///
/// The names come from the one re-casing every property of these types goes through
/// ([`camel_cased`]); what this adds is WHERE each lands, because a resource type's schema may
/// FLATTEN a wrapper structure its API nests — stating the inner member where that API holds the
/// wrapper — and a member placed where the declaration happened to state it would then reach the
/// create as a member the structure does not have and be carried nowhere at all.
///
/// Safe to do for THIS structure because every member of it, to the bottom, is a modelled one: it
/// carries no map whose keys are the caller's own, so no author-chosen key can collide with a
/// member name. A job template's data does carry such maps, which is why its members stay exactly
/// where the declaration states them ([`job_template_data`]).
fn security_configuration_data(declared: &Value) -> Result<Value, Refusal> {
    let recased = camel_cased(declared, 0)?;
    let Some(members) = recased.as_object() else {
        return Ok(recased);
    };
    let mut data = Map::new();
    place_members(members, &[], &mut data, 0)?;
    Ok(Value::Object(data))
}

/// Place each member of one declared structure in `data`: at the chain of members that API holds
/// it under where one is known, and otherwise at `at` — the place the structure being walked sits
/// at, which is where a member no row names belongs, so that operation's own validation is what
/// refuses it rather than this placing it by guess.
///
/// Bounded by [`MAX_PROPERTY_NESTING`], as every walk over a caller-sized document here is.
fn place_members(
    members: &Map<String, Value>,
    at: &[&str],
    data: &mut Map<String, Value>,
    depth: usize,
) -> Result<(), Refusal> {
    if depth >= MAX_PROPERTY_NESTING {
        return Err(too_deeply_nested());
    }
    for (member, value) in members {
        let (name, holder) = match place_of(member) {
            Some((name, holder)) => (name, holder),
            None => (member.as_str(), at),
        };
        let Some(nested) = value.as_object() else {
            placed(data, holder, name, value.clone());
            continue;
        };
        placed(data, holder, name, Value::Object(Map::new()));
        let mut own: Vec<&str> = holder.to_vec();
        own.push(name);
        place_members(nested, &own, data, depth + 1)?;
    }
    Ok(())
}

/// The member of this structure's tree `member` names and the chain of members that API holds it
/// under.
///
/// Matched without regard to CASE, so a schema that spells a member's leading initialism in full
/// upper case (`TLSCertificateConfiguration` where the re-casing gives
/// `tLSCertificateConfiguration`) names the same member, and what reaches the create is that API's
/// own spelling of it.
fn place_of(member: &str) -> Option<(&'static str, &'static [&'static str])> {
    SECURITY_CONFIGURATION_DATA_PLACES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(member))
        .map(|(name, holder)| (*name, *holder))
}

/// Put `member` at `holder` in `data`, creating the structures along the way and leaving a value
/// already there alone — so a declaration stating one member twice, at two levels, lands it once.
fn placed(data: &mut Map<String, Value>, holder: &[&str], member: &str, value: Value) {
    let mut current = data;
    for step in holder {
        let entry = current
            .entry((*step).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        match entry.as_object_mut() {
            Some(object) => current = object,
            None => return,
        }
    }
    current.entry(member.to_string()).or_insert(value);
}

/// The record that service holds under `id` in `collection`, or `None` when it holds none
/// (`ResourceNotFoundException`, judged on the CODE and never on a message).
async fn read_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    read: &str,
    record: &str,
    collection: &str,
    id: &str,
) -> Result<Option<Value>, Refusal> {
    if id.is_empty() {
        return Ok(None);
    }
    match call_rest_json_named(
        ctx,
        emr_containers_virtual_clusters::EMRCONTAINERS_SIGNING_NAME,
        region,
        read,
        "GET",
        &resource_uri(collection, id),
        None,
    )
    .await
    {
        Ok(answered) => Ok(answered.get(record).cloned()),
        Err(refusal) if refusal.code == EMRCONTAINERS_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The id EMR on EKS minted for one of these resources: the `Id` attribute its create published,
/// and otherwise the last segment of the ARN that is the resource's physical id — the two being
/// the same value, the ARN carrying the id under `<arn_path>/`.
///
/// Read from the record rather than recomputed, so every call this module makes about the resource
/// addresses the identifier that service assigned and never the stand-in the naming rules
/// computed.
fn minted_id(resource: &StoredResource, arn_path: &str) -> String {
    if let Some(id) = resource
        .attributes
        .get(EMRCONTAINERS_ID_ATTRIBUTE)
        .filter(|id| !id.is_empty())
    {
        return id.clone();
    }
    let path = format!("{arn_path}/");
    resource
        .physical_resource_id
        .rsplit_once(&path)
        .map(|(_, id)| id.to_string())
        .unwrap_or_default()
}

/// The URI ONE resource of a collection is addressed at: the collection, then the `id`
/// `@httpLabel` escaped as a single path segment ([`percent_encoded`]), so an id outside that
/// member's own pattern is refused by that operation's validation instead of addressing another
/// path.
fn resource_uri(collection: &str, id: &str) -> String {
    format!("{collection}/{}", percent_encoded(id))
}

/// The declared `JobTemplateData` as the `jobTemplateData` the create takes.
///
/// The members whose values are modelled structures are re-cased whole ([`camel_cased`]); the
/// three whose KEYS are the caller's own are not — a job template's `JobTags` and its
/// `ParameterConfiguration` are carried under keys the author chose, and so are the `Properties`
/// of each application configuration ([`configuration_overrides`]). A member of the declaration
/// beyond the ones named here is carried under its own re-cased name, so that operation's own
/// validation is what refuses it rather than this dropping it.
fn job_template_data(declared: &Value) -> Result<Value, Refusal> {
    let Some(members) = declared.as_object() else {
        return Ok(declared.clone());
    };
    let mut data = Map::new();
    for (property, value) in members {
        let carried = match property.as_str() {
            // The tag map a run started from the template carries, keyed by the author's own
            // tag keys.
            JOB_TAGS_PROPERTY => value.clone(),
            // Keyed by the template parameters the author named; each parameter's own
            // configuration is modelled.
            PARAMETER_CONFIGURATION_PROPERTY => parameter_configuration(value)?,
            CONFIGURATION_OVERRIDES_PROPERTY => configuration_overrides(value)?,
            _ => camel_cased(value, 0)?,
        };
        data.insert(lower_initial(property), carried);
    }
    Ok(Value::Object(data))
}

/// The declared `ParameterConfiguration` as the `parameterConfiguration` MAP that call takes: the
/// KEYS are the template parameters the author named (`TemplateParameterName`) and are carried
/// verbatim, while each parameter's configuration has the API's own members under a lower-cased
/// initial.
fn parameter_configuration(declared: &Value) -> Result<Value, Refusal> {
    let Some(members) = declared.as_object() else {
        return Ok(declared.clone());
    };
    let mut parameters = Map::new();
    for (parameter, configuration) in members {
        parameters.insert(parameter.clone(), camel_cased(configuration, 0)?);
    }
    Ok(Value::Object(parameters))
}

/// The declared `ConfigurationOverrides` as the `configurationOverrides` that call takes: its
/// `ApplicationConfiguration` is the `Configuration` list both Amazon EMR control planes take, so
/// it is carried by the one mapping of that shape ([`configuration_list`]), and every other member
/// is a modelled structure.
fn configuration_overrides(declared: &Value) -> Result<Value, Refusal> {
    let Some(members) = declared.as_object() else {
        return Ok(declared.clone());
    };
    let mut overrides = Map::new();
    for (property, value) in members {
        let carried = if property == APPLICATION_CONFIGURATION_PROPERTY {
            configuration_list(value, 0)?
        } else {
            camel_cased(value, 0)?
        };
        overrides.insert(lower_initial(property), carried);
    }
    Ok(Value::Object(overrides))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each type this file registers is a type a template may DECLARE: a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision it —
    /// and each is a type something PROVISIONS, since a recognised type with no provisioner would
    /// deploy as declared-only.
    #[test]
    fn the_registered_types_are_recognized_and_provisioned() {
        for resource_type in [
            EMRCONTAINERS_JOB_TEMPLATE,
            EMRCONTAINERS_SECURITY_CONFIGURATION,
        ] {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry it, \
                 it does not"
            );
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// The job template data reaches the create as that call's own members, with the maps whose
    /// keys the AUTHOR chose left exactly as written.
    #[test]
    fn the_job_template_data_carries_caller_keyed_maps_verbatim() {
        let declared = ::serde_json::json!({
            "ExecutionRoleArn": "arn:aws:iam::000000000000:role/JobRole",
            "ReleaseLabel": "emr-6.10.0-latest",
            "JobDriver": {
                "SparkSubmitJobDriver": {
                    "EntryPoint": "s3://jobs/main.py",
                    "EntryPointArguments": ["--input", "s3://in/"],
                    "SparkSubmitParameters": "--conf spark.executor.instances=2"
                }
            },
            "ParameterConfiguration": {
                "InputPath": { "Type": "STRING", "DefaultValue": "s3://in/" }
            },
            "JobTags": { "Team": "analytics" },
            "ConfigurationOverrides": {
                "ApplicationConfiguration": [{
                    "Classification": "spark-defaults",
                    "Properties": { "spark.Executor.Memory": "2G" },
                    "Configurations": [{ "Classification": "nested-site" }]
                }],
                "MonitoringConfiguration": {
                    "PersistentAppUI": "ENABLED",
                    "S3MonitoringConfiguration": { "LogUri": "s3://logs/" }
                }
            }
        });
        assert_eq!(
            job_template_data(&declared).expect("the declaration is carried"),
            ::serde_json::json!({
                "executionRoleArn": "arn:aws:iam::000000000000:role/JobRole",
                "releaseLabel": "emr-6.10.0-latest",
                "jobDriver": {
                    "sparkSubmitJobDriver": {
                        "entryPoint": "s3://jobs/main.py",
                        "entryPointArguments": ["--input", "s3://in/"],
                        "sparkSubmitParameters": "--conf spark.executor.instances=2"
                    }
                },
                "parameterConfiguration": {
                    "InputPath": { "type": "STRING", "defaultValue": "s3://in/" }
                },
                "jobTags": { "Team": "analytics" },
                "configurationOverrides": {
                    "applicationConfiguration": [{
                        "classification": "spark-defaults",
                        "properties": { "spark.Executor.Memory": "2G" },
                        "configurations": [{ "classification": "nested-site" }]
                    }],
                    "monitoringConfiguration": {
                        "persistentAppUI": "ENABLED",
                        "s3MonitoringConfiguration": { "logUri": "s3://logs/" }
                    }
                }
            }),
            "case \"a job template data with parameters, job tags and overrides\": expected the \
             members CreateJobTemplate takes, with the caller-keyed maps verbatim"
        );
    }

    /// The security configuration data reaches the create at the places that API nests its
    /// members, whichever level the declaration states each at — the rows differing along WHICH
    /// wrapper the declaration leaves out.
    #[test]
    fn the_security_configuration_data_lands_where_the_api_nests_each_member() {
        let carried = ::serde_json::json!({
            "authorizationConfiguration": {
                "lakeFormationConfiguration": {
                    "authorizedSessionTagValue": "emr-lf",
                    "secureNamespaceInfo": { "clusterId": "eks-1", "namespace": "emr-system" }
                },
                "encryptionConfiguration": {
                    "inTransitEncryptionConfiguration": {
                        "tlsCertificateConfiguration": { "certificateProviderType": "PEM" }
                    }
                }
            }
        });
        for (case, declared) in [
            (
                "every wrapper stated, exactly as that API nests them",
                ::serde_json::json!({
                    "AuthorizationConfiguration": {
                        "LakeFormationConfiguration": {
                            "AuthorizedSessionTagValue": "emr-lf",
                            "SecureNamespaceInfo": {
                                "ClusterId": "eks-1",
                                "Namespace": "emr-system"
                            }
                        },
                        "EncryptionConfiguration": {
                            "InTransitEncryptionConfiguration": {
                                "TlsCertificateConfiguration": {
                                    "CertificateProviderType": "PEM"
                                }
                            }
                        }
                    }
                }),
            ),
            (
                "the encryption wrapper stated beside the authorization configuration",
                ::serde_json::json!({
                    "AuthorizationConfiguration": {
                        "LakeFormationConfiguration": {
                            "AuthorizedSessionTagValue": "emr-lf",
                            "SecureNamespaceInfo": {
                                "ClusterId": "eks-1",
                                "Namespace": "emr-system"
                            }
                        }
                    },
                    "EncryptionConfiguration": {
                        "InTransitEncryptionConfiguration": {
                            "TlsCertificateConfiguration": { "CertificateProviderType": "PEM" }
                        }
                    }
                }),
            ),
            (
                "the encryption wrapper left out altogether",
                ::serde_json::json!({
                    "AuthorizationConfiguration": {
                        "LakeFormationConfiguration": {
                            "AuthorizedSessionTagValue": "emr-lf"
                        },
                        "InTransitEncryptionConfiguration": {
                            "TlsCertificateConfiguration": { "CertificateProviderType": "PEM" }
                        }
                    },
                    "SecureNamespaceInfo": { "ClusterId": "eks-1", "Namespace": "emr-system" }
                }),
            ),
            (
                "the certificate configuration stated at the top of the document",
                ::serde_json::json!({
                    "LakeFormationConfiguration": {
                        "AuthorizedSessionTagValue": "emr-lf",
                        "SecureNamespaceInfo": {
                            "ClusterId": "eks-1",
                            "Namespace": "emr-system"
                        }
                    },
                    "TlsCertificateConfiguration": { "CertificateProviderType": "PEM" }
                }),
            ),
            (
                "the certificate structure spelled with its shape's own initialism",
                ::serde_json::json!({
                    "AuthorizationConfiguration": {
                        "LakeFormationConfiguration": {
                            "AuthorizedSessionTagValue": "emr-lf",
                            "SecureNamespaceInfo": {
                                "ClusterId": "eks-1",
                                "Namespace": "emr-system"
                            }
                        },
                        "EncryptionConfiguration": {
                            "InTransitEncryptionConfiguration": {
                                "TLSCertificateConfiguration": {
                                    "CertificateProviderType": "PEM"
                                }
                            }
                        }
                    }
                }),
            ),
            (
                "every member spelled with its ARN segment in full upper case",
                ::serde_json::json!({
                    "AuthorizationConfiguration": {
                        "LakeFormationConfiguration": {
                            "AuthorizedSessionTagValue": "emr-lf",
                            "SecureNamespaceInfo": {
                                "ClusterID": "eks-1",
                                "Namespace": "emr-system"
                            }
                        },
                        "EncryptionConfiguration": {
                            "InTransitEncryptionConfiguration": {
                                "TLSCertificateConfiguration": {
                                    "CertificateProviderType": "PEM"
                                }
                            }
                        }
                    }
                }),
            ),
        ] {
            assert_eq!(
                security_configuration_data(&declared).expect("the declaration is carried"),
                carried,
                "case {case:?}: expected every member at the place that API nests it"
            );
        }
    }

    /// A member no row names stays where the declaration states it, so that operation's own
    /// validation is what refuses it rather than this placing it by guess.
    #[test]
    fn a_member_the_catalogue_does_not_name_stays_where_it_was_declared() {
        assert_eq!(
            security_configuration_data(&::serde_json::json!({
                "AuthorizationConfiguration": { "SomethingElse": { "Inner": "value" } }
            }))
            .expect("the declaration is carried"),
            ::serde_json::json!({
                "authorizationConfiguration": { "somethingElse": { "inner": "value" } }
            }),
            "case \"a member outside the catalogue\": expected it where the declaration put it"
        );
    }
}
