// SPDX-License-Identifier: CC0-1.0

//! `AWS::AppConfig::ExperimentRun`: one RUN of an AWS AppConfig experiment definition, started
//! in that service itself.
//!
//! This is the per-type half of provisioning for one resource type, the half
//! [`super::super::provisioner`] holds for every other type this emulator creates; it lives in
//! its own module beside [`super::appconfig_resources`] — which owns the definition a run is
//! declared over — for the reason that module records, and is reached through the same seam
//! ([`super::Owner`]).
//!
//! ## Why the run is really started
//!
//! A run is what delivers an experiment's treatments: `StartExperimentRun` "delivers treatments
//! to the target audience and collects metrics", takes no identifier for the run and answers the
//! `Run` number AppConfig issued, and every later call on it — `GetExperimentRun`,
//! `UpdateExperimentRun`, `StopExperimentRun`, `ListExperimentRunEvents` — addresses it by the
//! application, the experiment definition and that number
//! (`smithy_query(query="operation",operation="StartExperimentRun,UpdateExperimentRun,\
//! StopExperimentRun")` on that service's model). So a stack that reported a run created while
//! nothing started it publishes a number no `GetExperimentRun` resolves, no treatment is
//! delivered to anybody, and the definition it names is still reported with no run of it in
//! flight. It is therefore started here rather than left declared-only.
//!
//! ## What the type publishes
//!
//! The run's own number is AppConfig's to issue, so the resource is published under the TRIPLE
//! that service addresses one run by — the application, the definition and the number — joined
//! the way CloudFormation joins the parts of a composite identifier
//! ([`super::super::template::appconfig_rollout_identity`], the same join the deployment of a
//! configuration version is published under): no member of another resource takes a run number
//! on its own, so the identity a `Ref` resolves to is what addresses the run. `Fn::GetAtt` reads
//! the two values only that service produces: the `Run` number it issued and the `Status` it
//! reports the run in.
//!
//! ## What a changed declaration does
//!
//! `UpdateExperimentRun` takes the description, the exposure, the treatment overrides and the
//! deployment parameters of the run that EXISTS, so a declaration restating any of them is
//! applied to it in place — in ONE call, as that operation takes them. The application and the
//! definition a run belongs to are not members of it: a declaration re-pointing either names a
//! different run, which the deployment replaces
//! ([`super::super::template::replacement_properties`]).
//!
//! A run is REMOVED by stopping it: AppConfig publishes no call that deletes a run, and
//! `StopExperimentRun` "stops an experiment run" that is still delivering — so a run the stack's
//! deletion finds `RUNNING` is stopped and one that has already ended is left as the record of
//! what ran.
//!
//! A declared property none of the calls here carries is REFUSED rather than dropped
//! ([`refuse_unapplied_properties`]): a resource reported created with less than its declaration
//! asked for is the shallow success this arm exists to avoid.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    applicable_tags, call_rest_json_named, percent_encoded, Created, Readiness, Refusal, Removal,
};
use crate::state::provisioner::{attribute_text, tags_as_map, tags_of};
use crate::state::template::{
    appconfig_rollout_identity, appconfig_rollout_identity_parts, APPCONFIG_EXPERIMENT_RUN,
};
use crate::state::StoredResource;

/// The SigV4 signing name of the service that owns the type, which is what routes the in-process
/// call to AWS AppConfig's own handlers (that model's `sigv4Name`/`endpointPrefix`,
/// `smithy_query(query="service_info")`).
const APPCONFIG_SIGNING_NAME: &str = "appconfig";

/// The error code AppConfig answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled refusal of its reads and writes), which is what
/// says a stop has nothing left to stop and a read has nothing to report.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The code a refusal of this module's own carries for a declaration it cannot act on: the same
/// one the catalogue's arms use for a property this emulator does not apply.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The code a refusal carries for a declaration that states none of a required property, states
/// one as something the member cannot carry, or whose recorded identity is not the triple the
/// type is addressed by.
const MISSING_PROPERTY: &str = "InvalidRequest";

/// The code a start that answered 2xx without the number AppConfig issues is reported under.
const UNIDENTIFIED_FAILURE: &str = "InternalFailure";

/// The properties naming what a run belongs to, which ADDRESS the call rather than travelling in
/// its body: both are `@httpLabel`s of `StartExperimentRun`, which spells them as every call on
/// an experiment does — `ApplicationIdentifier` and `ExperimentDefinitionIdentifier`, each "the
/// ID or name" of the resource.
const APPLICATION_IDENTIFIER: &str = "ApplicationIdentifier";
const EXPERIMENT_DEFINITION_IDENTIFIER: &str = "ExperimentDefinitionIdentifier";

/// The property carrying a run's tags, which reaches the start that takes them as a map.
const TAGS: &str = "Tags";

/// The members of a run `UpdateExperimentRun` takes, which are therefore the ones that CAN change
/// on the run that exists: the description it carries, the share of the audience it exposes, the
/// entity assignments that bypass random assignment, and the parameters its delivery deploys
/// with (`smithy_query(query="operation",operation="UpdateExperimentRun")`).
const DESCRIPTION: &str = "Description";
const EXPOSURE_PERCENTAGE: &str = "ExposurePercentage";
const TREATMENT_OVERRIDES: &str = "TreatmentOverrides";
const DEPLOYMENT_PARAMETERS: &str = "DeploymentParameters";
const CHANGEABLE_PROPERTIES: &[&str] = &[
    DESCRIPTION,
    EXPOSURE_PERCENTAGE,
    TREATMENT_OVERRIDES,
    DEPLOYMENT_PARAMETERS,
];

/// Every property `AWS::AppConfig::ExperimentRun` publishes, each a member of
/// `StartExperimentRun` under the same name.
const EXPERIMENT_RUN_PROPERTIES: &[&str] = &[
    APPLICATION_IDENTIFIER,
    DEPLOYMENT_PARAMETERS,
    DESCRIPTION,
    EXPERIMENT_DEFINITION_IDENTIFIER,
    EXPOSURE_PERCENTAGE,
    TAGS,
    TREATMENT_OVERRIDES,
];

/// The properties of the type no update call carries, so a declaration restating one asks for a
/// resource this arm cannot produce: the application and the definition the run belongs to,
/// neither of which is a member of `UpdateExperimentRun`.
const CREATE_ONLY_PROPERTIES: &[&str] =
    &[APPLICATION_IDENTIFIER, EXPERIMENT_DEFINITION_IDENTIFIER];

/// The member of a run AppConfig models as a NUMBER rather than as text:
/// `StartExperimentRun$ExposurePercentage` targets `NullablePercentage`, a float with
/// `@range(min: 0, max: 100)`, so a declaration that writes it as the text a parameter reference
/// resolves to is sent as the number it spells.
const NUMBER_PROPERTIES: &[&str] = &[EXPOSURE_PERCENTAGE];

/// The members a run's own reads and writes report, which are the values this type publishes: the
/// two ids AppConfig resolved the run's labels to, the number it issued, the status it reports the
/// run in (`ExperimentRunStatus`, `RUNNING | DONE`), and the two instants it keeps.
const APPLICATION_ID_MEMBER: &str = "ApplicationId";
const EXPERIMENT_DEFINITION_ID_MEMBER: &str = "ExperimentDefinitionId";
const RUN_MEMBER: &str = "Run";
const STATUS_MEMBER: &str = "Status";
const STARTED_AT_MEMBER: &str = "StartedAt";
const UPDATED_AT_MEMBER: &str = "UpdatedAt";

/// The members of an answer that are reported as the resource's attributes beside the run number,
/// each as the text the value spells.
const REPORTED_MEMBERS: &[&str] = &[
    APPLICATION_ID_MEMBER,
    EXPERIMENT_DEFINITION_ID_MEMBER,
    STARTED_AT_MEMBER,
    STATUS_MEMBER,
    UPDATED_AT_MEMBER,
];

/// The status AppConfig reports a run that is still delivering its treatments in, which is the
/// one a removal STOPS (`smithy_query(query="shape",shape="ExperimentRunStatus")`).
const RUNNING: &str = "RUNNING";

/// Start the run an `AWS::AppConfig::ExperimentRun` declares, on the experiment definition its
/// `ExperimentDefinitionIdentifier` names — so a client that deployed the stack can read the run
/// back with `GetExperimentRun`, change it with `UpdateExperimentRun` and stop it with
/// `StopExperimentRun`.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(&resource.properties, resource, EXPERIMENT_RUN_PROPERTIES)?;
    let application = required(resource, &resource.properties, APPLICATION_IDENTIFIER)?;
    let definition = required(
        resource,
        &resource.properties,
        EXPERIMENT_DEFINITION_IDENTIFIER,
    )?;
    let mut request = Map::new();
    carry(
        &mut request,
        &resource.properties,
        &[DESCRIPTION, TREATMENT_OVERRIDES, DEPLOYMENT_PARAMETERS],
    );
    carry_numbers(&mut request, &resource.properties, resource, NUMBER_PROPERTIES)?;
    let tags = tags_as_map(&tags_of(
        &resource.properties,
        &applicable_tags(propagated),
    ));
    if !tags.is_empty() {
        request.insert(TAGS.to_string(), Value::Object(tags));
    }
    let answered = call_appconfig(
        ctx,
        region,
        "StartExperimentRun",
        "POST",
        &runs_uri(&application, &definition),
        Some(&Value::Object(request)),
    )
    .await?;
    let run = minted(&answered)?;
    // The ids the ANSWER carries are the ones AppConfig resolved the request's labels to — each
    // member of that answer is the resource's own id rather than the name a declaration may have
    // addressed it by — which is what the run is addressed by from here on.
    let identity = appconfig_rollout_identity(
        answered
            .get(APPLICATION_ID_MEMBER)
            .and_then(Value::as_str)
            .unwrap_or(&application),
        answered
            .get(EXPERIMENT_DEFINITION_ID_MEMBER)
            .and_then(Value::as_str)
            .unwrap_or(&definition),
        &run,
    );
    Ok(Created {
        physical_resource_id: Some(identity),
        attributes: reported_attributes(&answered, &run),
    })
}

/// Whether AppConfig reports the started run ready.
///
/// Nothing is asked, and nothing waits: `StartExperimentRun` answers the run `RUNNING` —
/// "delivers treatments to the target audience", and "billing for this experiment begins when you
/// call this operation" — which is the state it delivers in rather than one it settles out of. A
/// run leaves it only when something stops it, which is not a transition the clock owes.
pub(super) fn ready() -> Readiness {
    Readiness::Ready
}

/// The attributes AppConfig publishes for a run it now reports up.
///
/// All of them came back with the start itself — the number it issued, the ids it resolved and the
/// status and instants it answered — so there is nothing left to read for one.
pub(super) fn ready_attributes() -> BTreeMap<String, String> {
    BTreeMap::new()
}

/// Whether AppConfig has finished removing a stopped run.
///
/// Nothing is asked: `StopExperimentRun` answers the run in the status it ended in, and that
/// service reports no state a removed run is still being deleted in.
pub(super) fn removal() -> Removal {
    Removal::Gone
}

/// Bring the tags of the run the stack already has to the set this deployment gives it.
///
/// A run IS taggable: `StartExperimentRun$Tags` is "the tags to assign to the experiment run",
/// and it applies to the run that call starts and to no run that already exists — no other
/// AppConfig call that acts on an existing run carries a tag at all — so the set it is to end up
/// carrying is reconciled through that service's own `TagResource` and `UntagResource`
/// ([`super::appconfig_tags`]), against the ARN AppConfig addresses the run by: the `/`-separated
/// path rooted at the application the run belongs to ([`run_arn`]).
pub(super) async fn retag(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
    applied_before: &std::collections::BTreeSet<String>,
) -> Result<(), Refusal> {
    // The identity a run is recorded under IS the triple that service addresses one by, which is
    // also the resource portion of its ARN, so a record carrying anything else names no run to
    // reconcile.
    let Ok((application, definition, run)) = addressed(resource) else {
        return Ok(());
    };
    let resource_arn = run_arn(region, &application, &definition, &run);
    super::appconfig_tags::reconcile(
        ctx,
        region,
        &resource_arn,
        declared,
        propagated,
        applied_before,
    )
    .await
}

/// The ARN AWS AppConfig's own tagging calls address one run by: that service's `/`-separated
/// type/id path, rooted at the application the run belongs to and ending in the number it issued
/// — the same shape an ARN naming a deployment of an environment has one level down.
fn run_arn(region: &str, application: &str, definition: &str, run: &str) -> String {
    ::emulator_server::emulator_arn(
        APPCONFIG_SIGNING_NAME,
        region,
        &format!("application/{application}/experimentdefinition/{definition}/experimentrun/{run}"),
    )
}

/// Apply a CHANGED declaration to the run the stack already has, through
/// `UpdateExperimentRun` — in ONE call, which is how that operation takes the members it carries.
///
/// `Ok(None)` is a change that call cannot make ([`CREATE_ONLY_PROPERTIES`]): such a deployment
/// reports the change as not applied rather than as a success that dropped the caller's change,
/// and those properties are the ones CloudFormation REPLACES the resource over
/// ([`crate::state::template::replacement_properties`] names them), so a deployment restating one
/// replaces the run rather than reaching this arm at all.
///
/// A member the declaration no longer states is carried as the value the API takes to mean none
/// ([`cleared_member`]), which is what takes a description or an override set away.
///
/// Only the members the deployment really CHANGES travel: the call is a patch — a member it
/// leaves out keeps the value the run already holds — so a member whose declaration is the one
/// already in force is not part of this change and restating it would make the request say more
/// than the deployment asks for. That matters because the owning API will not take a run's
/// metadata and its deployment attributes in ONE call, so a deployment that changes only the
/// exposure must send only the exposure.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    refuse_unapplied_properties(declared, resource, EXPERIMENT_RUN_PROPERTIES)?;
    for property in CREATE_ONLY_PROPERTIES {
        if declared.get(*property) != resource.properties.get(*property) {
            return Ok(None);
        }
    }
    let mut request = Map::new();
    for property in CHANGEABLE_PROPERTIES {
        let held = resource
            .properties
            .get(*property)
            .filter(|held| !held.is_null());
        match declared.get(*property).filter(|value| !value.is_null()) {
            // Stated differently from the value in force: this is the change the call carries.
            Some(value) if held != Some(value) => {
                request.insert((*property).to_string(), value.clone());
            }
            // Stated exactly as it already is: not part of this change, so the patch leaves it
            // out and the run keeps it.
            Some(_) => {}
            // Stated before and no longer: the member carries the value the API takes to mean
            // none, so what the run holds matches the declaration in force.
            None if held.is_some() => {
                if let Some(empty) = cleared_member(property) {
                    request.insert((*property).to_string(), empty);
                }
            }
            None => {}
        }
    }
    // The members AppConfig models as NUMBERS are re-spelled where this call carries them, so a
    // declaration that writes one as the text a parameter reference resolves to reaches that
    // service as the number it spells.
    let carried: Vec<&str> = NUMBER_PROPERTIES
        .iter()
        .copied()
        .filter(|property| request.contains_key(*property))
        .collect();
    carry_numbers(&mut request, declared, resource, &carried)?;
    if request.is_empty() {
        // Nothing this call carries is stated differently, so the run is already as the
        // declaration asks: it keeps its identity and no call is made about it.
        return Ok(Some(Created::attributes(BTreeMap::new())));
    }
    let (application, definition, run) = addressed(resource)?;
    let answered = call_appconfig(
        ctx,
        region,
        "UpdateExperimentRun",
        "PATCH",
        &format!("{}/update", run_uri(&application, &definition, &run)),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Some(Created::attributes(reported_attributes(
        &answered, &run,
    ))))
}

/// Remove the run a stack started, which is to STOP it.
///
/// AppConfig publishes no call that deletes a run: `StopExperimentRun` is the only call that ends
/// one, so a run still delivering is stopped and one AppConfig already reports ended is left as
/// the record of what ran. Judged on the status that service reports, never on a message. A run
/// it no longer holds is already in the state the removal asks for, judged on the not-found CODE —
/// which is also what makes removing a run whose DEFINITION has already gone a completed deletion
/// rather than a failure.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let (application, definition, run) = addressed(resource)?;
    let Some(reported) = read(ctx, region, &application, &definition, &run).await? else {
        return Ok(());
    };
    if reported.get(STATUS_MEMBER).and_then(Value::as_str) != Some(RUNNING) {
        return Ok(());
    }
    let uri = format!("{}/stop", run_uri(&application, &definition, &run));
    match call_appconfig(ctx, region, "StopExperimentRun", "PATCH", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The run's configuration as AppConfig reports it, for drift detection: `GetExperimentRun`'s own
/// report, under this type's property names.
///
/// `None` is a run that service no longer holds. Only the members a declaration states and an
/// update applies are compared: the tags a run carries are reconciled through that service's own
/// tagging calls ([`retag`]) rather than compared here, and the two ids are the run's identity
/// rather than something a declaration could have drifted from.
pub(super) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let (application, definition, run) = addressed(resource)?;
    let Some(reported) = read(ctx, region, &application, &definition, &run).await? else {
        return Ok(None);
    };
    let mut held = Map::new();
    for property in [DESCRIPTION, EXPOSURE_PERCENTAGE, TREATMENT_OVERRIDES] {
        if let Some(value) = reported.get(property) {
            held.insert(property.to_string(), value.clone());
        }
    }
    Ok(Some(Value::Object(held)))
}

/// `GetExperimentRun`'s own report of the run, or `None` for one AppConfig no longer holds.
async fn read(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    application: &str,
    definition: &str,
    run: &str,
) -> Result<Option<Value>, Refusal> {
    match call_appconfig(
        ctx,
        region,
        "GetExperimentRun",
        "GET",
        &run_uri(application, definition, run),
        None,
    )
    .await
    {
        Ok(reported) => Ok(Some(reported)),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The values this type publishes, as the answer that made or changed the run reports them: the
/// number AppConfig issued, the ids it resolved the run's labels to, the status it reports the run
/// in, and the instants it keeps ([`REPORTED_MEMBERS`]).
fn reported_attributes(answered: &Value, run: &str) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    attributes.insert(RUN_MEMBER.to_string(), run.to_string());
    for member in REPORTED_MEMBERS {
        if let Some(value) = answered.get(*member).and_then(crate::state::scalar_text) {
            if !value.is_empty() {
                attributes.insert((*member).to_string(), value);
            }
        }
    }
    attributes
}

/// The collection every run of ONE experiment definition lives in, which `StartExperimentRun` is
/// bound to
/// (`/applications/{ApplicationIdentifier}/experimentdefinitions/{ExperimentDefinitionIdentifier}/experimentruns`).
fn runs_uri(application: &str, definition: &str) -> String {
    format!(
        "/applications/{}/experimentdefinitions/{}/experimentruns",
        percent_encoded(application),
        percent_encoded(definition)
    )
}

/// The URI that addresses ONE run of that collection by its number, which `GetExperimentRun` is
/// bound to and which `UpdateExperimentRun` and `StopExperimentRun` each bind one more segment
/// under (`/update`, `/stop`).
fn run_uri(application: &str, definition: &str, run: &str) -> String {
    format!(
        "{}/{}",
        runs_uri(application, definition),
        percent_encoded(run)
    )
}

/// The three values the calls that read, change or stop the run address it by, read off the
/// identity its start was recorded under.
fn addressed(resource: &StoredResource) -> Result<(String, String, String), Refusal> {
    let identity = &resource.physical_resource_id;
    let (application, definition, run) =
        appconfig_rollout_identity_parts(identity).ok_or_else(|| Refusal {
            code: MISSING_PROPERTY.to_string(),
            message: format!(
                "{APPCONFIG_EXPERIMENT_RUN} is identified by the triple AWS AppConfig addresses \
                 one experiment run by, and {identity} is not one"
            ),
        })?;
    Ok((
        application.to_string(),
        definition.to_string(),
        run.to_string(),
    ))
}

/// What the start answered: the run number AppConfig issued, as the digits it is written with —
/// which is what every later call on the run takes it as.
///
/// A start that answered 2xx WITHOUT one identifies no run, so the resource is reported as failed
/// rather than recorded under a number nothing answers to.
fn minted(answered: &Value) -> Result<String, Refusal> {
    answered
        .get(RUN_MEMBER)
        .and_then(crate::state::scalar_text)
        .filter(|run| !run.is_empty())
        .ok_or_else(|| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("AppConfig answered StartExperimentRun without a {RUN_MEMBER}"),
        })
}

/// What a member carries for a declaration that no longer states its property: the value the
/// owning API takes to mean NONE.
///
/// A description is cleared with the empty string — `StartExperimentRun$Description` targets
/// `Description`, `@length(min: 0, …)`, which that minimum is there for — and an override set
/// with the empty map, `TreatmentOverrides` being the map of entity assignments. The deployment
/// PARAMETERS have no such value: they are the settings the delivery deploys with rather than a
/// collection, so they are left as they are rather than cleared with a value that call cannot
/// carry.
fn cleared_member(property: &str) -> Option<Value> {
    match property {
        DESCRIPTION => Some(Value::String(String::new())),
        TREATMENT_OVERRIDES => Some(Value::Object(Map::new())),
        _ => None,
    }
}

/// Copy the declared properties `carried` onto the request under the member names
/// `StartExperimentRun` and `UpdateExperimentRun` spell them with — the SAME names, since
/// AppConfig's model spells every one of them exactly as the type spells its property. A property
/// the declaration does not state is left out rather than sent empty, so that service's own
/// validation judges the request it would judge for a client's own call.
fn carry(request: &mut Map<String, Value>, properties: &Value, carried: &[&str]) {
    for property in carried {
        match properties.get(*property) {
            Some(Value::Null) | None => {}
            Some(value) => {
                request.insert((*property).to_string(), value.clone());
            }
        }
    }
}

/// [`carry`] for the members AppConfig models as NUMBERS: a declaration that writes one as the text
/// a parameter reference resolves to is sent as the number it spells, and a value that is no
/// number at all is refused here — naming the property — rather than sent as a request that
/// member cannot carry.
///
/// `carried` names which of [`NUMBER_PROPERTIES`] this call carries, so an update re-spells only
/// the members it really states.
fn carry_numbers(
    request: &mut Map<String, Value>,
    properties: &Value,
    resource: &StoredResource,
    carried: &[&str],
) -> Result<(), Refusal> {
    for property in carried {
        match properties.get(*property) {
            Some(Value::Null) | None => {}
            Some(value) => {
                let number = declared_number(value).ok_or_else(|| Refusal {
                    code: MISSING_PROPERTY.to_string(),
                    message: format!(
                        "the {property} property of {} is a number, and {value} is not one",
                        resource.resource_type
                    ),
                })?;
                request.insert((*property).to_string(), number);
            }
        }
    }
    Ok(())
}

/// A declared number in either spelling a template gives one: JSON's own, or the text a template
/// spells one as.
fn declared_number(value: &Value) -> Option<Value> {
    match value {
        Value::Number(_) => Some(value.clone()),
        Value::String(text) => {
            let text = text.trim();
            if let Ok(whole) = text.parse::<i64>() {
                return Some(Value::Number(whole.into()));
            }
            text.parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number)
        }
        _ => None,
    }
}

/// One property the declaration STATES, as the text the member it travels in carries; `None` for
/// a property the declaration leaves out.
fn stated(properties: &Value, property: &str) -> Option<String> {
    properties
        .get(property)
        .filter(|value| !value.is_null())
        .map(attribute_text)
        .filter(|value| !value.is_empty())
}

/// One property a call cannot be addressed without, as the text it carries, or the refusal for a
/// declaration that states none.
fn required(
    resource: &StoredResource,
    properties: &Value,
    property: &str,
) -> Result<String, Refusal> {
    stated(properties, property).ok_or_else(|| Refusal {
        code: MISSING_PROPERTY.to_string(),
        message: format!("{} requires the {property} property", resource.resource_type),
    })
}

/// The refusal for a declared property no call this module makes carries, naming which property it
/// was: refusing is what keeps a run from being reported as started — or as changed — with less
/// than its declaration asked for. `properties` is the document the deployment DECLARES, which on
/// an update is not the one the record carries.
fn refuse_unapplied_properties(
    properties: &Value,
    resource: &StoredResource,
    published: &[&str],
) -> Result<(), Refusal> {
    let Value::Object(properties) = properties else {
        return Ok(());
    };
    for property in properties.keys() {
        if published.contains(&property.as_str()) {
            continue;
        }
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not apply the {property} property of {}",
                resource.resource_type
            ),
        });
    }
    Ok(())
}

/// Call one AWS AppConfig operation on the `restJson1` wire its model declares, on the URI that
/// operation's own `@http` binding states.
///
/// `operation` is that operation as AppConfig's own model names it: a REST URI is a resource
/// rather than a call, so naming it is what says which PROVIDER made the call and therefore which
/// diagnostic a refusal of it carries ([`super::sdk_diagnostics`]).
async fn call_appconfig(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        APPCONFIG_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `StoredResource` of this type, as a deployment hands it to the arms above.
    fn declared(properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Subject".to_string(),
            resource_type: APPCONFIG_EXPERIMENT_RUN.to_string(),
            physical_resource_id: "abc1234|def5678|1".to_string(),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// Each call on a run is addressed as its own operation binds it, with every part of the
    /// identity percent-encoded as one value.
    #[test]
    fn a_run_is_addressed_as_its_own_operation_binds_it() {
        let cases: &[(&str, String, &str)] = &[
            (
                "the run collection of a definition",
                runs_uri("abc1234", "def5678"),
                "/applications/abc1234/experimentdefinitions/def5678/experimentruns",
            ),
            (
                "one run of it",
                run_uri("abc1234", "def5678", "2"),
                "/applications/abc1234/experimentdefinitions/def5678/experimentruns/2",
            ),
            (
                "an identifier carrying a separator",
                run_uri("a/b", "c d", "1"),
                "/applications/a%2Fb/experimentdefinitions/c%20d/experimentruns/1",
            ),
        ];
        for (case, actual, expected) in cases {
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the URI {expected:?}, got {actual:?}"
            );
        }
    }

    /// The recorded identity is read back as the three values the owning API addresses one run by,
    /// and a value that is not such a triple is refused rather than used to address something
    /// else.
    #[test]
    fn an_identity_is_read_back_as_the_triple_it_is() {
        let resource = declared(Value::Null);
        let parts = addressed(&resource)
            .unwrap_or_else(|refusal| panic!("case \"a triple\": expected parts, got {refusal}"));
        assert_eq!(
            (parts.0.as_str(), parts.1.as_str(), parts.2.as_str()),
            ("abc1234", "def5678", "1"),
            "case \"a triple\": expected the three parts of the recorded identity"
        );
        for (case, malformed) in [
            ("a bare number", "1"),
            ("a pair", "abc1234|def5678"),
            ("four parts", "abc1234|def5678|1|2"),
        ] {
            let mut resource = declared(Value::Null);
            resource.physical_resource_id = malformed.to_string();
            let refusal = addressed(&resource)
                .expect_err(&format!("case {case:?}: expected a refusal"));
            assert!(
                refusal.message.contains(malformed),
                "case {case:?}: expected the refusal to name the value, got {:?}",
                refusal.message
            );
        }
    }

    /// Every property the type publishes is applied, and one no call here carries is refused
    /// naming it — so nothing is reported started with less than the declaration asked for.
    #[test]
    fn an_unapplied_property_is_refused() {
        let resource = declared(Value::Null);
        let published = serde_json::json!({
            "ApplicationIdentifier": "abc1234",
            "ExperimentDefinitionIdentifier": "def5678",
            "Description": "the run",
            "ExposurePercentage": 25,
            "TreatmentOverrides": {},
            "DeploymentParameters": {},
            "Tags": []
        });
        assert!(
            refuse_unapplied_properties(&published, &resource, EXPERIMENT_RUN_PROPERTIES).is_ok(),
            "case \"every published property\": expected it to be applied, got a refusal"
        );
        let unknown = serde_json::json!({ "ApplicationIdentifier": "abc1234", "Run": 1 });
        let refusal =
            refuse_unapplied_properties(&unknown, &resource, EXPERIMENT_RUN_PROPERTIES)
                .expect_err("case \"a property no call carries\": expected a refusal");
        assert!(
            refusal.message.contains(RUN_MEMBER),
            "case \"a property no call carries\": expected the refusal to name it, got {:?}",
            refusal.message
        );
    }

    /// The exposure travels as the NUMBER it spells, in either spelling a template gives one, and
    /// a value that is no number is refused naming the property.
    #[test]
    fn the_exposure_travels_as_the_number_it_spells() {
        let cases: &[(&str, Value, Option<&str>)] = &[
            ("a whole percentage", serde_json::json!(50), Some("50")),
            ("a fractional one", serde_json::json!(12.5), Some("12.5")),
            ("the lower bound", serde_json::json!(0), Some("0")),
            ("the upper bound", serde_json::json!(100), Some("100")),
            (
                "a percentage a reference resolved to as text",
                serde_json::json!("75"),
                Some("75"),
            ),
            (
                "a fractional one as text",
                serde_json::json!("0.5"),
                Some("0.5"),
            ),
            ("text that is no number", serde_json::json!("half"), None),
            ("a list", serde_json::json!([50]), None),
        ];
        for (case, declared_value, expected) in cases {
            let properties = serde_json::json!({ EXPOSURE_PERCENTAGE: declared_value });
            let resource = declared(properties.clone());
            let mut request = Map::new();
            match (
                carry_numbers(&mut request, &properties, &resource, NUMBER_PROPERTIES),
                expected,
            ) {
                (Ok(()), Some(number)) => assert_eq!(
                    request
                        .get(EXPOSURE_PERCENTAGE)
                        .map(ToString::to_string)
                        .unwrap_or_default(),
                    *number,
                    "case {case:?}: expected the exposure to travel as {number:?}, got \
                     {request:?}"
                ),
                (Ok(()), None) => panic!(
                    "case {case:?}: expected a refusal, got the request {request:?}"
                ),
                (Err(refusal), Some(_)) => panic!(
                    "case {case:?}: expected the number to be carried, got the refusal {:?}",
                    refusal.message
                ),
                (Err(refusal), None) => assert!(
                    refusal.message.contains(EXPOSURE_PERCENTAGE),
                    "case {case:?}: expected the refusal to name the property, got {:?}",
                    refusal.message
                ),
            }
        }
    }
}
