// SPDX-License-Identifier: CC0-1.0

//! The Amazon EMR Serverless arm: the application an `AWS::EMRServerless::Application`
//! declares. One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! ## Why the resource is really created
//!
//! `CreateApplication` takes the name the application is called by, the Amazon EMR release it
//! runs, the engine type, the capacity it starts and is bounded at, its network, image, auto
//! start/stop, interactive, monitoring, runtime and scheduler configuration and its tags — it
//! takes no identifier at all, and answers the `applicationId` that service MINTED (`@pattern
//! ^[0-9a-z]+$`) beside the `arn` it built around it. That id is what this type's `Ref` and its
//! `ApplicationId` attribute return and the handle `GetApplication`, `UpdateApplication`,
//! `DeleteApplication`, `StartApplication`, `StartJobRun` and `ListApplications` each address an
//! application by, so it becomes the resource's physical id, replacing the stand-in the naming
//! rules computed from the declared name. A stack that reported the resource created while
//! nothing created it would hand a client an identifier EMR Serverless itself refuses — its
//! `applicationId` label admits no hyphen and no upper case — and an account in which
//! `ListApplications` reports no application at all.
//!
//! ## The properties
//!
//! Every property of the type IS a member of that create under the same name with a lower-cased
//! initial, nested members included ([`camel_cased`]): `ReleaseLabel` -> `releaseLabel`,
//! `AutoStartConfiguration.Enabled` -> `autoStartConfiguration.enabled`,
//! `NetworkConfiguration.SubnetIds` -> `networkConfiguration.subnetIds`. Four are shaped
//! differently on the two sides, because the member they reach is a map keyed by values of the
//! CALLER's own rather than by member names, and are rewritten here:
//!
//! * `InitialCapacity` is a LIST of `{Key, Value}` while `initialCapacity` is a MAP from the
//!   worker type to that type's capacity ([`initial_capacity`]);
//! * `MonitoringConfiguration.CloudWatchLoggingConfiguration.LogTypes` is the same list form
//!   while `logTypes` is a MAP from the worker type to the log types published for it
//!   ([`monitoring_configuration`]);
//! * `WorkerTypeSpecifications` is already a map, but its KEYS are worker types, so they are
//!   carried verbatim while each specification's members are re-cased
//!   ([`worker_type_specifications`]);
//! * `RuntimeConfiguration`'s `Properties` map is keyed by the settings of an application's
//!   configuration classification, so it too is carried verbatim
//!   ([`configuration_list`]).
//!
//! `Tags` is the usual `[{Key, Value}]` list while that call takes a tag MAP, so the tags
//! CloudFormation gives the resource travel beside the declaration's own in that shape
//! ([`tags_of`], [`tags_as_map`]) and the set is reconciled afterwards through that service's own
//! `TagResource`/`UntagResource` ([`retag_emr_serverless_application`]).
//!
//! A declared property no arm carries is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]): an application reported created without the capacity or the
//! network its declaration asked for is the shallow success this arm exists to avoid.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here judges a declared value: the engine type, the release label that serves it and
//! every constraint on the capacity, the image and the network are EMR Serverless' own, so a
//! declaration naming a release that service does not offer is ITS refusal, reported as this
//! resource's create failure and rolling the stack back — which is what a client calling that
//! service directly would see.

use super::*;

/// The resource type this file's arms provision. Its namespace segment is that model's own
/// `awsService.cloudFormationName` (`EMRServerless`), which is neither its signing name
/// (`emr-serverless`) nor its `sdkId`.
pub(in crate::state) const EMRSERVERLESS_APPLICATION: &str = "AWS::EMRServerless::Application";

/// Amazon EMR Serverless' signing name, from its model (`sigv4Name: emr-serverless`, which is
/// also its `awsService.arnNamespace`), and it speaks `restJson1` — so its calls ride on
/// [`call_rest_json_named`], each on the URI its own operation's `@http` binding declares,
/// naming the operation so a refusal is reported the way that service's own SDK raises it.
pub(in crate::state) const EMRSERVERLESS_SIGNING_NAME: &str = "emr-serverless";

/// The collection `CreateApplication` is bound to (`POST /applications`). ONE application is
/// addressed under it by the id that service minted
/// (`GET`/`PATCH`/`DELETE /applications/{applicationId}`), and the tag plane addresses one by
/// its ARN under its own collection (`/tags/{resourceArn}`).
const APPLICATIONS_URI: &str = "/applications";
const TAGS_URI: &str = "/tags";

/// The operations this module calls, as that service's own model names them.
const CREATE_APPLICATION: &str = "CreateApplication";
const GET_APPLICATION: &str = "GetApplication";
const UPDATE_APPLICATION: &str = "UpdateApplication";
const DELETE_APPLICATION: &str = "DeleteApplication";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The error code that service answers for an application it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of its read, its update, its delete and its tag
/// plane).
const EMRSERVERLESS_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The members an answer carries an application's identity and record in.
const APPLICATION_MEMBER: &str = "application";
const APPLICATION_ID_MEMBER: &str = "applicationId";
const ARN_MEMBER: &str = "arn";
const TAGS_MEMBER: &str = "tags";

/// The two attributes the type publishes, in the sorted order a resource's own attribute map
/// holds them in: the id EMR Serverless minted — which is also what `Ref` returns — and the ARN
/// it built around that id.
pub(in crate::state) const EMRSERVERLESS_APPLICATION_ATTRIBUTES: &[&str] = &[
    EMRSERVERLESS_APPLICATION_ID_ATTRIBUTE,
    EMRSERVERLESS_APPLICATION_ARN_ATTRIBUTE,
];
pub(in crate::state) const EMRSERVERLESS_APPLICATION_ID_ATTRIBUTE: &str = "ApplicationId";
pub(in crate::state) const EMRSERVERLESS_APPLICATION_ARN_ATTRIBUTE: &str = "Arn";

/// The resource path an application's ARN carries, from `ApplicationArn`'s own pattern
/// (`^arn:(aws[a-zA-Z0-9-]*):emr-serverless:.+:(\d{12}):\/applications\/[0-9a-zA-Z]+$`) — note the
/// leading slash the resource segment begins with.
pub(in crate::state) const EMRSERVERLESS_APPLICATION_ARN_PATH: &str = "/applications";

/// How many characters the identifier EMR Serverless mints carries, and the salt the stand-in
/// these naming rules compute before the application exists is derived under.
///
/// `ApplicationId` is `@length 1..64` over `^[0-9a-z]+$`, and that service issues its ids as
/// sixteen lowercase hexadecimal characters, so a stand-in of that width is inside the form every
/// consumer of one admits.
pub(in crate::state) const EMRSERVERLESS_APPLICATION_ID_CHARACTERS: usize = 16;
pub(in crate::state) const EMRSERVERLESS_APPLICATION_ID_SALT: &str = "emr-serverless/application";

/// Every property of the type this arm carries onto the owning API, so a declaration stating one
/// outside the set is REFUSED rather than reported as created without it.
const MAPPED_PROPERTIES: &[&str] = &[
    "Architecture",
    "AutoStartConfiguration",
    "AutoStopConfiguration",
    "ImageConfiguration",
    "InitialCapacity",
    "InteractiveConfiguration",
    "MaximumCapacity",
    "MonitoringConfiguration",
    NAME_PROPERTY,
    "NetworkConfiguration",
    "ReleaseLabel",
    "RuntimeConfiguration",
    "SchedulerConfiguration",
    "Tags",
    TYPE_PROPERTY,
    "WorkerTypeSpecifications",
];

/// The two properties an application cannot take a new value for while it goes on existing:
/// `UpdateApplication` takes neither the `name` an application is called by nor the engine `type`
/// it runs, so a declaration restating either asks for a different application
/// ([`template::replacement_properties`], [`template::name_is_create_only`]).
pub(in crate::state) const NAME_PROPERTY: &str = "Name";
pub(in crate::state) const TYPE_PROPERTY: &str = "Type";
pub(in crate::state) const EMRSERVERLESS_APPLICATION_REPLACEMENT_PROPERTIES: &[&str] =
    &[TYPE_PROPERTY];

/// The SCALAR properties, each the create's member of the same name with a lower-cased initial.
const SCALAR_MEMBERS: &[(&str, &str)] = &[
    ("Architecture", "architecture"),
    (NAME_PROPERTY, "name"),
    ("ReleaseLabel", "releaseLabel"),
    (TYPE_PROPERTY, "type"),
];

/// The STRUCTURED properties whose every member — nested members included — is the API's own
/// member with a lower-cased initial, so [`camel_cased`] alone carries them.
const STRUCTURED_MEMBERS: &[(&str, &str)] = &[
    ("AutoStartConfiguration", "autoStartConfiguration"),
    ("AutoStopConfiguration", "autoStopConfiguration"),
    ("ImageConfiguration", "imageConfiguration"),
    ("InteractiveConfiguration", "interactiveConfiguration"),
    ("MaximumCapacity", "maximumCapacity"),
    ("NetworkConfiguration", "networkConfiguration"),
    ("SchedulerConfiguration", "schedulerConfiguration"),
];

/// The four properties whose member is keyed by values of the caller's own, and the members they
/// travel as.
const INITIAL_CAPACITY_PROPERTY: &str = "InitialCapacity";
const INITIAL_CAPACITY_MEMBER: &str = "initialCapacity";
const MONITORING_PROPERTY: &str = "MonitoringConfiguration";
const MONITORING_MEMBER: &str = "monitoringConfiguration";
const RUNTIME_CONFIGURATION_PROPERTY: &str = "RuntimeConfiguration";
const RUNTIME_CONFIGURATION_MEMBER: &str = "runtimeConfiguration";
const WORKER_TYPE_SPECIFICATIONS_PROPERTY: &str = "WorkerTypeSpecifications";
const WORKER_TYPE_SPECIFICATIONS_MEMBER: &str = "workerTypeSpecifications";

/// The two members of ONE entry of a `[{Key, Value}]` list, which is how a template states a map
/// whose keys are the caller's own.
const KEY_MEMBER: &str = "Key";
const VALUE_MEMBER: &str = "Value";

/// The member of a declared monitoring configuration whose own `LogTypes` is such a list, and
/// that property's name.
const CLOUD_WATCH_LOGGING_PROPERTY: &str = "CloudWatchLoggingConfiguration";
const LOG_TYPES_PROPERTY: &str = "LogTypes";

/// The member of a declared runtime configuration whose map is keyed by the settings of a
/// configuration classification, and the two members beside it.
const CLASSIFICATION_PROPERTY: &str = "Classification";
const PROPERTIES_PROPERTY: &str = "Properties";
const CONFIGURATIONS_PROPERTY: &str = "Configurations";

/// The `@idempotencyToken` the create and the update each REQUIRE, and how many characters the
/// token this provisioner sends carries.
///
/// Derived from the resource's own computed physical id — itself a function of the stack and the
/// resource's logical id — so a create repeated for one declaration (a rollback that is resumed)
/// asks for the same application rather than a second one. DERIVED rather than sent as that id:
/// `ClientToken` is `@length 1..64` over `^[A-Za-z0-9._-]+$`, which the declared name of an
/// application need not be inside — `ApplicationName` admits `/` and `#` as well.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The members a read of an application reports under the properties the type declares them as,
/// for drift detection.
///
/// The four REWRITTEN properties are not among them: that service reports the initial capacity,
/// the log types and the worker type specifications as MAPS rather than as the lists a
/// declaration states, so comparing either document against the declaration would report a
/// difference the template cannot express, and a property the actual document does not carry is
/// no evidence of anything ([`super::drift`]). Its `Tags` are reconciled by
/// [`retag_emr_serverless_application`] instead.
const REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("Architecture", "architecture"),
    ("AutoStartConfiguration", "autoStartConfiguration"),
    ("AutoStopConfiguration", "autoStopConfiguration"),
    ("ImageConfiguration", "imageConfiguration"),
    ("InteractiveConfiguration", "interactiveConfiguration"),
    ("MaximumCapacity", "maximumCapacity"),
    (NAME_PROPERTY, "name"),
    ("NetworkConfiguration", "networkConfiguration"),
    ("ReleaseLabel", "releaseLabel"),
    ("SchedulerConfiguration", "schedulerConfiguration"),
    (TYPE_PROPERTY, "type"),
];

/// Create the application an `AWS::EMRServerless::Application` declares, in Amazon EMR Serverless
/// itself — so a client that deployed the stack reads the application back through that service's
/// own `GetApplication`, finds it in `ListApplications` under the id the stack published, and can
/// start it and submit job runs to it.
///
/// The declaration IS the request, with the four properties the two sides shape differently
/// rewritten and the declared tags beside the ones CloudFormation gives the resource as the tag
/// MAP that call takes.
///
/// The identity is that service's: the `applicationId` it minted becomes this resource's physical
/// id — the type's primary identifier, which its `Ref` returns — and the `arn` it built around
/// that id is the other attribute the type publishes, read off the create's own answer rather
/// than computed here.
pub(super) async fn create_emr_serverless_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, MAPPED_PROPERTIES)?;
    let mut request = carried_members(&resource.properties)?;
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(&resource.physical_resource_id)),
    );
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    let answered = call_rest_json_named(
        ctx,
        EMRSERVERLESS_SIGNING_NAME,
        region,
        CREATE_APPLICATION,
        "POST",
        APPLICATIONS_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let application_id = reported_text(&answered, APPLICATION_ID_MEMBER).unwrap_or_default();
    let arn = reported_text(&answered, ARN_MEMBER).unwrap_or_default();
    if application_id.is_empty() || arn.is_empty() {
        // There would be no handle a client could call that service with, and nothing for the
        // stack to publish, so this is a failed create rather than a created resource.
        return Err(answered_without_identity(CREATE_APPLICATION));
    }
    let attributes = BTreeMap::from([
        (
            EMRSERVERLESS_APPLICATION_ID_ATTRIBUTE.to_string(),
            application_id.clone(),
        ),
        (EMRSERVERLESS_APPLICATION_ARN_ATTRIBUTE.to_string(), arn),
    ]);
    Ok(Created {
        physical_resource_id: Some(application_id),
        attributes,
    })
}

/// Apply a changed declaration to the application the stack created, through
/// `UpdateApplication` — the one call that changes an application that exists — addressed by the
/// id EMR Serverless minted.
///
/// That call takes every member the create does except the `name` the application is called by
/// and the engine `type` it runs, which is why a declaration restating either REPLACES the
/// resource ([`EMRSERVERLESS_APPLICATION_REPLACEMENT_PROPERTIES`],
/// [`template::name_is_create_only`]) instead of reaching here. A release label that service does
/// not offer for the engine, or a capacity it will not allocate, is ITS refusal, reported on the
/// resource that failed.
///
/// The request states the DECLARED state of every member that call takes rather than only the
/// ones the new declaration happens to carry — a member the request omits keeps the stored value
/// — so a configuration block a deployment no longer declares would otherwise stay applied while
/// the stack reported the change carried through.
pub(super) async fn update_emr_serverless_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    // The same check the create makes, against the NEW declaration: a property no arm carries
    // onto the owning API would otherwise be reported as applied while being dropped.
    refuse_unmapped_properties_of(&resource.resource_type, declared, MAPPED_PROPERTIES)?;
    let mut request = carried_members(declared)?;
    // Neither member is one `UpdateApplication` takes: an application is not renamed and its
    // engine is not changed, and a declaration restating either replaces the resource.
    request.remove("name");
    request.remove("type");
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(change_token(&resource.physical_resource_id, declared)),
    );
    let answered = call_rest_json_named(
        ctx,
        EMRSERVERLESS_SIGNING_NAME,
        region,
        UPDATE_APPLICATION,
        "PATCH",
        &application_uri(&resource.physical_resource_id),
        Some(&Value::Object(request)),
    )
    .await?;
    // The update answers the application itself, so the ARN the resource publishes is read off
    // that answer rather than recomputed; an answer carrying none leaves the attribute the create
    // recorded in force.
    let mut attributes = BTreeMap::from([(
        EMRSERVERLESS_APPLICATION_ID_ATTRIBUTE.to_string(),
        resource.physical_resource_id.clone(),
    )]);
    if let Some(arn) = answered
        .get(APPLICATION_MEMBER)
        .and_then(|application| reported_text(application, ARN_MEMBER))
    {
        attributes.insert(EMRSERVERLESS_APPLICATION_ARN_ATTRIBUTE.to_string(), arn);
    }
    Ok(Created::attributes(attributes))
}

/// Bring the tags of the application a resource record names to the ones this deployment gives
/// it, through that service's own `TagResource` and `UntagResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this deployment
/// no longer gives the resource and is removed, and one in it with another value is re-valued.
/// Where the two already agree nothing is called at all, which is what makes this safe to ask on
/// every deployment.
///
/// Those calls address an application by its ARN, which is the handle EMR Serverless built rather
/// than one rebuilt here, so it is read back off the application itself. An application that
/// service no longer holds has no tags to reconcile.
pub(super) async fn retag_emr_serverless_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let Some(arn) = read_application(ctx, region, &resource.physical_resource_id)
        .await?
        .as_ref()
        .and_then(|application| reported_text(application, ARN_MEMBER))
    else {
        return Ok(());
    };
    let uri = tags_uri(&arn);
    let held = reported_tag_map(
        &call_rest_json_named(
            ctx,
            EMRSERVERLESS_SIGNING_NAME,
            region,
            LIST_TAGS_FOR_RESOURCE,
            "GET",
            &uri,
            None,
        )
        .await?,
        TAGS_MEMBER,
    );
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    if !added.is_empty() {
        call_rest_json_named(
            ctx,
            EMRSERVERLESS_SIGNING_NAME,
            region,
            TAG_RESOURCE,
            "POST",
            &uri,
            Some(&Value::Object(
                [(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)))]
                    .into_iter()
                    .collect(),
            )),
        )
        .await?;
    }
    if !removed.is_empty() {
        // `tagKeys` is an `@httpQuery` LIST, which travels as the parameter repeated once per key
        // rather than as one joined value.
        let keys = removed
            .iter()
            .map(|key| format!("tagKeys={}", percent_encoded(key)))
            .collect::<Vec<String>>()
            .join("&");
        call_rest_json_named(
            ctx,
            EMRSERVERLESS_SIGNING_NAME,
            region,
            UNTAG_RESOURCE,
            "DELETE",
            &format!("{uri}?{keys}"),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Delete the application a stack created, by the id EMR Serverless minted for it — this
/// resource's physical id. One that service no longer holds (`ResourceNotFoundException`, judged
/// on the CODE and never on a message that carries the request's own values) is already in the
/// state the delete asks for.
///
/// That service keeps a deleted application as a TERMINATED record of its own ("an application
/// has to be in a stopped or created state in order to be deleted"), so what the delete leaves
/// behind is that service's to decide and is not read back here.
pub(super) async fn delete_emr_serverless_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        EMRSERVERLESS_SIGNING_NAME,
        region,
        DELETE_APPLICATION,
        "DELETE",
        &application_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == EMRSERVERLESS_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The application's configuration as that service reports it, for drift detection:
/// `GetApplication`'s own record, read by the id the stack published, projected onto the property
/// names the type declares those members as ([`REPORTED_PROPERTIES`]). One it no longer holds was
/// deleted, which is what `None` reports.
pub(super) async fn describe_emr_serverless_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_application(ctx, region, physical_resource_id)
        .await?
        .map(|application| reported_as_properties(&application, REPORTED_PROPERTIES)))
}

/// The application record that service holds under `application_id`, or `None` when it holds none
/// (`ResourceNotFoundException`, judged on the CODE and never on a message).
async fn read_application(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    application_id: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        EMRSERVERLESS_SIGNING_NAME,
        region,
        GET_APPLICATION,
        "GET",
        &application_uri(application_id),
        None,
    )
    .await
    {
        Ok(answered) => Ok(answered.get(APPLICATION_MEMBER).cloned()),
        Err(refusal) if refusal.code == EMRSERVERLESS_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The members of one declared property document that reach the create and the update, under the
/// names those calls take them as.
///
/// Shared by both, because `UpdateApplication` takes every member `CreateApplication` does bar
/// the two create-only ones the caller drops, so one mapping serves both and the two cannot come
/// to shape the same property differently.
fn carried_members(declared: &Value) -> Result<Map<String, Value>, Refusal> {
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, SCALAR_MEMBERS, &mut request);
    for (property, member) in STRUCTURED_MEMBERS {
        if let Some(value) = properties.get(*property) {
            request.insert((*member).to_string(), camel_cased(value, 0)?);
        }
    }
    if let Some(value) = properties.get(INITIAL_CAPACITY_PROPERTY) {
        request.insert(INITIAL_CAPACITY_MEMBER.to_string(), initial_capacity(value)?);
    }
    if let Some(value) = properties.get(MONITORING_PROPERTY) {
        request.insert(
            MONITORING_MEMBER.to_string(),
            monitoring_configuration(value)?,
        );
    }
    if let Some(value) = properties.get(RUNTIME_CONFIGURATION_PROPERTY) {
        request.insert(
            RUNTIME_CONFIGURATION_MEMBER.to_string(),
            configuration_list(value, 0)?,
        );
    }
    if let Some(value) = properties.get(WORKER_TYPE_SPECIFICATIONS_PROPERTY) {
        request.insert(
            WORKER_TYPE_SPECIFICATIONS_MEMBER.to_string(),
            worker_type_specifications(value)?,
        );
    }
    Ok(request)
}

/// The declared `InitialCapacity` as the `initialCapacity` MAP that call takes: one entry per
/// declared worker type, keyed by the type's own name and valued with that type's capacity, whose
/// members are the API's with a lower-cased initial.
///
/// The type publishes a LIST of `{Key, Value}` pairs where the member is a map from
/// `WorkerTypeString` to `InitialCapacityConfig`, so each element contributes one entry. An
/// element stating no key contributes an entry under the empty key and one stating no value an
/// entry with no value, both of which the owning operation's own validation refuses — rather than
/// being dropped here, which would report the application created with less capacity than its
/// declaration asked for. A declaration that is not a list states no entry at all and is passed
/// through as it came, so that operation's validation is what refuses it.
fn initial_capacity(declared: &Value) -> Result<Value, Refusal> {
    let Some(entries) = declared.as_array() else {
        return Ok(declared.clone());
    };
    let mut capacity = Map::new();
    for entry in entries {
        capacity.insert(entry_key(entry), entry_value(entry, camel_cased)?);
    }
    Ok(Value::Object(capacity))
}

/// The declared `MonitoringConfiguration` as the `monitoringConfiguration` that call takes: every
/// member re-cased, with the CloudWatch block's own `LogTypes` list turned into the `logTypes` MAP
/// it reaches ([`cloud_watch_logging_configuration`]).
fn monitoring_configuration(declared: &Value) -> Result<Value, Refusal> {
    let Some(members) = declared.as_object() else {
        return Ok(declared.clone());
    };
    let mut monitoring = Map::new();
    for (member, value) in members {
        let carried = if member == CLOUD_WATCH_LOGGING_PROPERTY {
            cloud_watch_logging_configuration(value)?
        } else {
            camel_cased(value, 0)?
        };
        monitoring.insert(lower_initial(member), carried);
    }
    Ok(Value::Object(monitoring))
}

/// One declared `CloudWatchLoggingConfiguration` as the member it reaches: every member re-cased,
/// with `LogTypes` — a `[{Key, Value}]` list where `logTypes` is a map from the worker type to the
/// log types published for it — turned into that map, each entry's value being the declared list
/// of log types and carried as it stands.
fn cloud_watch_logging_configuration(declared: &Value) -> Result<Value, Refusal> {
    let Some(members) = declared.as_object() else {
        return Ok(declared.clone());
    };
    let mut logging = Map::new();
    for (member, value) in members {
        let carried = if member == LOG_TYPES_PROPERTY {
            match value.as_array() {
                Some(entries) => {
                    let mut log_types = Map::new();
                    for entry in entries {
                        log_types.insert(entry_key(entry), entry_value(entry, |value, _| {
                            Ok(value.clone())
                        })?);
                    }
                    Value::Object(log_types)
                }
                None => value.clone(),
            }
        } else {
            camel_cased(value, 0)?
        };
        logging.insert(lower_initial(member), carried);
    }
    Ok(Value::Object(logging))
}

/// The declared `Configuration` list as the one that call takes: each entry's classification, the
/// properties specified within it and the configurations nested inside it.
///
/// BOTH Amazon EMR control planes take this list — an application's `RuntimeConfiguration` here,
/// and the `ApplicationConfiguration` of a job template's configuration overrides in Amazon EMR on
/// EKS ([`super::emr_containers_estate`]) — so it is mapped in ONE place.
///
/// The `Properties` map is keyed by the SETTINGS of the classification — the caller's own names,
/// not members of any shape — so it is carried verbatim, while a nested `Configurations` list is
/// mapped the same way to the depth the declaration states it. A member of a declared
/// configuration beyond the three is carried under its own re-cased name, so that operation's own
/// validation is what refuses it rather than this dropping it.
pub(super) fn configuration_list(declared: &Value, depth: usize) -> Result<Value, Refusal> {
    if depth >= MAX_PROPERTY_NESTING {
        return Err(too_deeply_nested());
    }
    let Some(entries) = declared.as_array() else {
        return Ok(declared.clone());
    };
    let mut configurations = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(members) = entry.as_object() else {
            configurations.push(entry.clone());
            continue;
        };
        let mut configuration = Map::new();
        for (member, value) in members {
            let carried = match member.as_str() {
                CLASSIFICATION_PROPERTY | PROPERTIES_PROPERTY => value.clone(),
                CONFIGURATIONS_PROPERTY => configuration_list(value, depth + 1)?,
                _ => camel_cased(value, 0)?,
            };
            configuration.insert(lower_initial(member), carried);
        }
        configurations.push(Value::Object(configuration));
    }
    Ok(Value::Array(configurations))
}

/// The declared `WorkerTypeSpecifications` as the `workerTypeSpecifications` MAP that call takes:
/// the KEYS are worker types of the caller's own ("Driver", "Executor") and are carried verbatim,
/// while each specification's members are the API's with a lower-cased initial.
fn worker_type_specifications(declared: &Value) -> Result<Value, Refusal> {
    let Some(members) = declared.as_object() else {
        return Ok(declared.clone());
    };
    let mut specifications = Map::new();
    for (worker_type, specification) in members {
        specifications.insert(worker_type.clone(), camel_cased(specification, 0)?);
    }
    Ok(Value::Object(specifications))
}

/// The KEY one entry of a declared `[{Key, Value}]` list states, or the empty key for an entry
/// stating none — which names no worker type, and is what the owning operation's own validation
/// refuses.
fn entry_key(entry: &Value) -> String {
    entry
        .get(KEY_MEMBER)
        .and_then(scalar_text)
        .unwrap_or_default()
}

/// The VALUE one such entry states, carried by `carry`, or `Null` for an entry stating none.
fn entry_value(
    entry: &Value,
    carry: fn(&Value, usize) -> Result<Value, Refusal>,
) -> Result<Value, Refusal> {
    match entry.get(VALUE_MEMBER) {
        Some(value) => carry(value, 0),
        None => Ok(Value::Null),
    }
}

/// The URI ONE application is addressed at: the collection, then the `applicationId` `@httpLabel`
/// escaped as a single path segment ([`percent_encoded`]), so an id outside that member's own
/// pattern is refused by that operation's validation instead of addressing another path.
fn application_uri(application_id: &str) -> String {
    format!("{APPLICATIONS_URI}/{}", percent_encoded(application_id))
}

/// The URI the tags of ONE resource of that service are addressed at: its own collection and the
/// `resourceArn` label escaped the same way, so the ARN's own `:` and `/` address one application
/// rather than another path.
fn tags_uri(resource_arn: &str) -> String {
    format!("{TAGS_URI}/{}", percent_encoded(resource_arn))
}

/// The `@idempotencyToken` a CREATE of an application carries: [`CLIENT_TOKEN_CHARS`] characters
/// derived from the resource's own computed physical id.
fn client_token(physical_resource_id: &str) -> String {
    crate::state::stable_identifier_digits(physical_resource_id, CLIENT_TOKEN_CHARS)
}

/// The `@idempotencyToken` one CHANGE to an application carries: the same derivation over the
/// resource AND the members the change asks for, so two changes to one application are two tokens
/// while a repeat of the same change is one.
fn change_token(physical_resource_id: &str, declared: &Value) -> String {
    crate::state::stable_identifier_digits(
        &format!("{physical_resource_id}/{declared}"),
        CLIENT_TOKEN_CHARS,
    )
}

/// The refusal for a create of that service that answered a success identifying no application:
/// there would be no handle a client could call it with, so it is reported as a failure rather
/// than recorded as a created resource.
fn answered_without_identity(operation: &str) -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: format!(
            "the Amazon EMR Serverless control plane answered {operation} without an \
             applicationId and an ARN"
        ),
    }
}
