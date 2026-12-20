// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the AWS Serverless Application Repository: the
//! application an `AWS::ServerlessRepo::Application` declares. One file of [`super`]'s
//! per-type arms, dispatched to by its `Provisioner`.
//!
//! An application is PUBLISHED under a name and addressed by the `ApplicationId` that
//! service documents as "The Amazon Resource Name (ARN) of the application": every call on
//! one — `GetApplication`, `UpdateApplication`, `DeleteApplication` — takes that ARN as its
//! one `@httpLabel`, and the ARN is built around the name the publish asked for
//! (`applications/<name>`), so nothing about it is minted. The identity CloudFormation holds
//! for the resource is therefore the ARN the naming rules already computed from the
//! declaration ([`application_arn`], the value this type's `Ref` returns), and the create's
//! own answer is still read back for it so the stack publishes what that service recorded
//! rather than what this service guessed.
//!
//! Every property of the type is the member of `CreateApplication` with the same name and a
//! lower-cased initial ([`APPLICATION_MEMBERS`], the operation's `jsonName`s), so a
//! declaration is sent member for member. A declaration the owning service REFUSES — a `Name`
//! outside the character class an application name is keyed by, a `SemanticVersion` that is no
//! semantic version, a name the catalogue already holds — is that service's own refusal,
//! reported on the resource that failed and rolling the stack back, never a template-format
//! error.
//!
//! The type publishes no `Tags` property and none of that service's calls takes a tag set, so
//! CloudFormation propagates no tag to an application and these arms send none.

use super::*;

/// The AWS Serverless Application Repository's signing name, from its model
/// (`sigv4Name: serverlessrepo`, `arnNamespace: serverlessrepo`), which speaks `restJson1` —
/// so its calls ride on [`call_rest_json_named`], each on the URI its own operation's `@http`
/// binding declares, naming the operation so a refusal is reported the way that service's own
/// SDK raises it.
pub(in crate::state) const SERVERLESSREPO_SIGNING_NAME: &str = "serverlessrepo";

/// The resource type a template declares one of these applications as. It lives here, beside
/// the arms that provision it, so the catalogue of recognised types, the return-value table
/// and those arms cannot name the same type differently.
pub(in crate::state) const SERVERLESSREPO_APPLICATION: &str = "AWS::ServerlessRepo::Application";

/// The resource path an application's `ApplicationId` carries
/// (`arn:aws:serverlessrepo:<region>:<account>:applications/<name>`).
const APPLICATIONS_ARN_PATH: &str = "applications";

/// The collection `CreateApplication` is bound to (`POST /applications`), under which ONE
/// application is addressed by its `ApplicationId` label
/// (`GET`/`PATCH`/`DELETE /applications/{ApplicationId}`).
const APPLICATIONS_URI: &str = "/applications";

/// The operations this module calls, as that service's own model names them.
const CREATE_APPLICATION: &str = "CreateApplication";
const UPDATE_APPLICATION: &str = "UpdateApplication";
const DELETE_APPLICATION: &str = "DeleteApplication";
const GET_APPLICATION: &str = "GetApplication";

/// The error SHAPE that service answers for an application it does not hold
/// (`NotFoundException`, the modelled 404 of its read, its update and its delete), which is
/// what a `restJson1` answer names in its `__type` and so the code a refusal carries.
const APPLICATION_NOT_FOUND: &str = "NotFoundException";

/// The properties of this type and the `CreateApplication` members each is sent as: the same
/// name with a lower-cased initial, which is the `jsonName` that operation's own model gives
/// every one of them
/// (`smithy_query(query="operation", operation="CreateApplication",
/// model_path="services/service-com-amazonaws-serverlessapplicationrepository-\
/// serverlessapplicationrepository/smithy-model/\
/// com-amazonaws-serverlessapplicationrepository-serverlessapplicationrepository.json")`).
///
/// `Name` is not among them: the name an application is published under is CloudFormation's
/// to decide — the declaration's own `Name` where it states one, a generated name where it
/// does not — so it is read off the identity the naming rules computed
/// ([`application_name`]) rather than copied out of the properties.
const APPLICATION_MEMBERS: &[(&str, &str)] = &[
    ("Author", "author"),
    ("Description", "description"),
    ("HomePageUrl", "homePageUrl"),
    ("Labels", "labels"),
    ("LicenseUrl", "licenseUrl"),
    ("ReadmeUrl", "readmeUrl"),
    ("SemanticVersion", "semanticVersion"),
    ("SourceCodeArchiveUrl", "sourceCodeArchiveUrl"),
    ("SourceCodeUrl", "sourceCodeUrl"),
    ("SpdxLicenseId", "spdxLicenseId"),
    ("TemplateUrl", "templateUrl"),
];

/// The member `CreateApplication` takes the published name as.
const NAME_MEMBER: &str = "name";

/// The properties `UpdateApplication` can take anew, with the members it takes each as: that
/// call's input carries the application's author, description, home page, labels and readme
/// and nothing else, so a changed declaration of one of them reaches the application the stack
/// published instead of replacing it.
const UPDATABLE_MEMBERS: &[(&str, &str)] = &[
    ("Author", "author"),
    ("Description", "description"),
    ("HomePageUrl", "homePageUrl"),
    ("Labels", "labels"),
    ("ReadmeUrl", "readmeUrl"),
];

/// The property a declaration names the application VERSION in, which is a `@httpLabel` of
/// `CreateApplicationVersion` rather than a member of its document.
const SEMANTIC_VERSION_PROPERTY: &str = "SemanticVersion";

/// The operation that publishes one such version, and the segment its URI nests a version
/// under (`PUT /applications/{ApplicationId}/versions/{SemanticVersion}`).
const CREATE_APPLICATION_VERSION: &str = "CreateApplicationVersion";
const VERSIONS_SEGMENT: &str = "versions";

/// The properties that belong to the application VERSION rather than to the application, with
/// the members `CreateApplicationVersion` takes each as: the packaged template a version is
/// published from and the two source-code locators beside it.
///
/// `UpdateApplication` carries none of them, and a version that exists is immutable, so a
/// changed declaration of one of them is applied by publishing the version the declaration now
/// names ([`update_serverlessrepo_application`]) — which is what AWS does with such a change.
const VERSION_MEMBERS: &[(&str, &str)] = &[
    ("SourceCodeArchiveUrl", "sourceCodeArchiveUrl"),
    ("SourceCodeUrl", "sourceCodeUrl"),
    ("TemplateUrl", "templateUrl"),
];

/// The member every answer of that service reports the application's own ARN in.
const APPLICATION_ID_MEMBER: &str = "applicationId";

/// The properties a read of the application reports back, with the members it reports each
/// in: the drift comparison's view of what the published application now carries.
const REPORTED_MEMBERS: &[(&str, &str)] = &[
    ("Author", "author"),
    ("Description", "description"),
    ("HomePageUrl", "homePageUrl"),
    ("Labels", "labels"),
    ("LicenseUrl", "licenseUrl"),
    ("Name", NAME_MEMBER),
    ("ReadmeUrl", "readmeUrl"),
    ("SpdxLicenseId", "spdxLicenseId"),
];

/// The `ApplicationId` an application published under `name` in `region` carries: the ARN
/// that service builds around the name, which is this type's primary identifier and what its
/// `Ref` returns.
///
/// The ONE spelling of that ARN in this crate, so the identity the naming rules compute for a
/// declaration and the identity these arms address the application by cannot be built
/// differently.
pub(in crate::state) fn application_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn(
        SERVERLESSREPO_SIGNING_NAME,
        region,
        &format!("{APPLICATIONS_ARN_PATH}/{name}"),
    )
}

/// The name an application is published under, read off the ARN that is this resource's
/// physical id: the segment after the resource path that ARN carries.
///
/// An application name admits no `/` at all (`Name`: "Pattern: `[a-zA-Z0-9\-]+`"), so the tail
/// of the ARN's resource path IS the name; an identifier carrying no such path is passed
/// through as it came, which that operation's own validation of its `Name` member is what
/// refuses.
fn application_name(physical_resource_id: &str) -> &str {
    physical_resource_id
        .rsplit_once(&format!("{APPLICATIONS_ARN_PATH}/"))
        .map_or(physical_resource_id, |(_, name)| name)
}

/// Publish the application an `AWS::ServerlessRepo::Application` declares, so a client that
/// deployed the stack and then calls `serverlessrepo GetApplication` for the ARN the stack
/// published reads the application back rather than a `NotFoundException`.
///
/// The application is created in the service that OWNS it, so everything the declaration
/// states is judged by that service exactly as it is for a client's own call: a `Name` outside
/// the character class an application is keyed by, a `Description` or an `Author` past its
/// documented length, a `SemanticVersion` that is no semantic version and a name the
/// catalogue already holds are all that service's refusals, which fail the RESOURCE and roll
/// the stack back rather than publishing an application nothing holds.
///
/// What the resource reports is the `applicationId` that service answered — the ARN it
/// recorded the application under — so the identity the stack publishes is read back from the
/// owning service rather than only computed here.
pub(super) async fn create_serverlessrepo_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    request.insert(
        NAME_MEMBER.to_string(),
        Value::String(application_name(&resource.physical_resource_id).to_string()),
    );
    copy_members(&properties, APPLICATION_MEMBERS, &mut request);
    let answered = call_rest_json_named(
        ctx,
        SERVERLESSREPO_SIGNING_NAME,
        region,
        CREATE_APPLICATION,
        "POST",
        APPLICATIONS_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let application_id = reported_text(&answered, APPLICATION_ID_MEMBER).unwrap_or_default();
    if application_id.is_empty() {
        // There would be no handle a client could call that service with, and nothing for the
        // stack to publish, so this is a failed create rather than a created resource.
        return Err(Refusal {
            code: "InternalFailure".to_string(),
            message: "the AWS Serverless Application Repository answered a published \
                      application without an ApplicationId"
                .to_string(),
        });
    }
    Ok(Created {
        physical_resource_id: Some(application_id),
        attributes: BTreeMap::new(),
    })
}

/// Apply a CHANGED declaration to the application the stack published, through the TWO calls
/// that can carry such a change: `UpdateApplication` for the application's own metadata, and
/// `CreateApplicationVersion` for the version a declaration names.
///
/// `UpdateApplication` takes the author, the description, the home page, the labels and the
/// readme ([`UPDATABLE_MEMBERS`]) and nothing else, which is why a declaration restating the
/// name, the licence document or the licence identifier replaces the resource
/// ([`template::replacement_properties`], [`template::name_is_create_only`]) instead of
/// reaching here. The packaged template and the source-code locators belong to a VERSION
/// ([`VERSION_MEMBERS`]), and a published version is immutable, so a declaration that changes
/// one of them is applied by publishing the version it now names — the call a client makes for
/// the same change. Both address the application by the `ApplicationId` it was published
/// under, which is this resource's physical id.
///
/// `Ok(None)` is a change NEITHER call can carry, so the deployment reports it as not applied
/// rather than as a success that dropped it: a property outside both sets, and a changed
/// version artefact in a declaration that names no `SemanticVersion` at all — there is no
/// version for that artefact to be published under.
pub(super) async fn update_serverlessrepo_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let changed = |property: &str| resource.properties.get(property) != declared.get(property);
    // Every property either side of the change states, so a property the new declaration
    // DROPPED is judged as well as one it added.
    let stated: ::std::collections::BTreeSet<String> = [&resource.properties, declared]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(|members| members.keys().cloned())
        .collect();
    let carried = |property: &str| {
        property == SEMANTIC_VERSION_PROPERTY
            || UPDATABLE_MEMBERS
                .iter()
                .chain(VERSION_MEMBERS)
                .any(|(member, _)| *member == property)
    };
    if stated
        .iter()
        .any(|property| changed(property) && !carried(property))
    {
        return Ok(None);
    }

    let metadata_changed = UPDATABLE_MEMBERS
        .iter()
        .any(|(property, _)| changed(property));
    let version_changed = VERSION_MEMBERS
        .iter()
        .map(|(property, _)| *property)
        .chain([SEMANTIC_VERSION_PROPERTY])
        .any(changed);
    let semantic_version = declared
        .get(SEMANTIC_VERSION_PROPERTY)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if version_changed && semantic_version.is_empty() {
        return Ok(None);
    }

    if metadata_changed {
        let mut request = Map::new();
        if let Some(properties) = declared.as_object() {
            copy_members(properties, UPDATABLE_MEMBERS, &mut request);
        }
        call_rest_json_named(
            ctx,
            SERVERLESSREPO_SIGNING_NAME,
            region,
            UPDATE_APPLICATION,
            "PATCH",
            &application_uri(&resource.physical_resource_id),
            Some(&Value::Object(request)),
        )
        .await?;
    }
    if version_changed {
        let mut request = Map::new();
        if let Some(properties) = declared.as_object() {
            copy_members(properties, VERSION_MEMBERS, &mut request);
        }
        call_rest_json_named(
            ctx,
            SERVERLESSREPO_SIGNING_NAME,
            region,
            CREATE_APPLICATION_VERSION,
            "PUT",
            &version_uri(&resource.physical_resource_id, &semantic_version),
            Some(&Value::Object(request)),
        )
        .await?;
    }
    // The application keeps the identity it was published under: neither call takes a new name
    // and both answer the same `applicationId`.
    Ok(Some(Created::default()))
}

/// Delete the application a stack published, addressed by the `ApplicationId` it was published
/// under — this resource's physical id. One that service no longer holds
/// (`NotFoundException`, judged on the CODE and never on a message that carries the request's
/// own values) is already in the state the delete asks for.
pub(super) async fn delete_serverlessrepo_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        SERVERLESSREPO_SIGNING_NAME,
        region,
        DELETE_APPLICATION,
        "DELETE",
        &application_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == APPLICATION_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The application's configuration as that service reports it, for drift detection: its own
/// `GetApplication`, which reports the application under the `ApplicationId` it is addressed
/// by. An application it no longer holds (`NotFoundException`) was deleted, which is what
/// `None` reports.
///
/// Only the members a declaration states are read back ([`REPORTED_MEMBERS`]); a property the
/// report does not carry is not evidence of anything ([`super::drift`]).
pub(super) async fn describe_serverlessrepo_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let answered = match call_rest_json_named(
        ctx,
        SERVERLESSREPO_SIGNING_NAME,
        region,
        GET_APPLICATION,
        "GET",
        &application_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == APPLICATION_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    Ok(Some(reported_as_properties(&answered, REPORTED_MEMBERS)))
}

/// The URI ONE application is addressed at: the collection with the `ApplicationId`
/// `@httpLabel` escaped as a single path segment ([`percent_encoded`]), so an ARN's own `:`
/// and `/` address one application rather than another path.
fn application_uri(application_id: &str) -> String {
    format!("{APPLICATIONS_URI}/{}", percent_encoded(application_id))
}

/// The URI ONE version of such an application is addressed at: the application's own URI, the
/// segment that call nests a version under and the `SemanticVersion` `@httpLabel`, each
/// escaped as a single path segment for the reason [`application_uri`] escapes its own.
fn version_uri(application_id: &str, semantic_version: &str) -> String {
    format!(
        "{}/{VERSIONS_SEGMENT}/{}",
        application_uri(application_id),
        percent_encoded(semantic_version)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The identity these arms address an application by is the one the naming rules compute
    /// for the declaration: a type whose `Ref` is an ARN built around the name would publish
    /// one value and be called with another if the two were built differently.
    #[test]
    fn the_published_identity_is_the_arn_the_name_is_read_back_out_of() {
        // (case, region, name)
        let rows: &[(&str, &str, &str)] = &[
            ("the issue's own application", "us-east-1", "sar-round-trip"),
            ("another Region", "eu-west-1", "sar-app"),
            ("a name that is one character", "us-west-2", "a"),
            (
                "a name carrying the hyphens the pattern admits",
                "ap-southeast-2",
                "my-serverless-app-2",
            ),
        ];
        for (case, region, name) in rows {
            let arn = application_arn(region, name);
            assert!(
                arn.starts_with(&format!(
                    "arn:aws:{SERVERLESSREPO_SIGNING_NAME}:{region}:"
                )),
                "case {case:?}: expected an ARN of this service in {region:?}, got {arn:?}"
            );
            assert!(
                arn.ends_with(&format!("{APPLICATIONS_ARN_PATH}/{name}")),
                "case {case:?}: expected the ARN to carry the published name, got {arn:?}"
            );
            let read_back = application_name(&arn);
            assert_eq!(
                read_back, *name,
                "case {case:?}: expected the name to be read back off the ARN, got \
                 {read_back:?}"
            );
            let uri = application_uri(&arn);
            let segment = uri
                .strip_prefix(&format!("{APPLICATIONS_URI}/"))
                .unwrap_or_default();
            assert!(
                !segment.is_empty() && !segment.contains('/'),
                "case {case:?}: expected the ARN to be escaped into ONE path segment, got \
                 {uri:?}"
            );
        }
    }

    /// A type this file registers is a type a template may DECLARE and a type something
    /// PROVISIONS: a registered type the catalogue of recognised types does not carry would be
    /// refused at submit with "Unrecognized resource types", so no stack could ever reach the
    /// arms above.
    #[test]
    fn the_registered_type_is_recognized_and_provisioned() {
        assert!(
            crate::state::resource_types::is_recognized(SERVERLESSREPO_APPLICATION),
            "case {SERVERLESSREPO_APPLICATION:?}: expected the catalogue of recognised types \
             to carry it, it does not"
        );
        assert!(
            crate::state::provisioner::provisioner_for(SERVERLESSREPO_APPLICATION).is_some(),
            "case {SERVERLESSREPO_APPLICATION:?}: expected a provisioner, got none"
        );
    }
}
