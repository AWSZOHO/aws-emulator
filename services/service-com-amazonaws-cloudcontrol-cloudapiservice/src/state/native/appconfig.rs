// SPDX-License-Identifier: CC0-1.0

//! The `AWS::AppConfig::*` resource types, as they live in the AWS AppConfig service's own
//! store.
//!
//! An application, an environment and a hosted configuration version are resources of AWS
//! AppConfig: `appconfig:CreateApplication` makes an application,
//! `appconfig:CreateEnvironment` makes an environment under it, and
//! `appconfig:CreateHostedConfigurationVersion` adds a version to a configuration profile —
//! and the record of each lives in that service's state in the same shared engine. So each
//! provider here holds a handle to THAT store and nothing of its own: a resource this
//! emulator holds is one Cloud Control API resolves whichever API created it, and one AWS
//! AppConfig no longer holds is one Cloud Control API reports as not found.
//!
//! ## Why the IDENTIFIER is the owning service's to mint
//!
//! Every one of these types is identified by an id AWS AppConfig ALLOCATES, not by the name
//! a declaration supplies: the schemas point `primaryIdentifier` at `/properties/ApplicationId`
//! for an application, at `[/properties/ApplicationId, /properties/EnvironmentId]` for an
//! environment and at
//! `[/properties/ApplicationId, /properties/ConfigurationProfileId, /properties/VersionNumber]`
//! for a hosted configuration version, and each of those id properties is `readOnly` — the
//! owning service computes it. That is why each provider ASSIGNS the identifier
//! ([`NativeResourceProvider::assigned_identifier`]): the id is drawn from the owning store's
//! own minting, so the handle Cloud Control API reports is the one `appconfig:GetApplication`
//! and `appconfig:GetEnvironment` take back.
//!
//! An id of this service is "4 to 7 lowercase alphanumeric characters" — the `Id` pattern its
//! own model publishes (`^[a-z0-9]{4,7}$`) — which is the shape every identifier reported
//! here carries, because it is that store's `mint_id` that draws it.
//!
//! ## One store, every Region
//!
//! The owning store holds one account's AppConfig resources without partitioning them by
//! Region, so the Region a request was signed for selects nothing here. It is still taken by
//! each method, because the trait states the Region every resolution happens in and a store
//! that later partitions must not need these signatures changed. What the Region DOES decide is
//! the ARN of a key an identifier names by a bare id, which is built for the Region the request
//! was signed for (`appconfig::configuration_key::key_arn`).
//!
//! ## The customer managed key a profile names
//!
//! A configuration profile records the key it names and the ARN of what that identifier names,
//! which the owning service resolves from the identifier itself where the identifier is written —
//! no call on the key is made to settle it — so a profile created or patched here carries the
//! same `KmsKeyIdentifier` and `KmsKeyArn` pair as one created through that service's own API,
//! and its own `GetConfigurationProfile` reports it.
//!
//! A hosted configuration VERSION is a different matter: the configuration data of a version
//! written into such a profile is encrypted under a data key DRAWN from that key, which is a
//! cryptographic call the owning service's own API makes while serving the caller and this path —
//! applying the work under the store's guard, with no caller to make a call for — does not. A
//! version created here therefore holds no wrapped data key at all, which is the record that
//! service keeps for a version no key service answered the write of: it reports no `KmsKeyArn` of
//! its own, and serving its bytes opens nothing.

use ::std::collections::{BTreeMap, HashMap};
use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_appconfig_amazonappconfig::state as appconfig;
use ::service_common::relayed_refusal::{relayed_refusal_message, RelayedCall};

use super::{text, AppConfigState, NativeRefusal, NativeResourceProvider};

/// The owning service's SDK CLIENT a refusal AWS AppConfig answered is reported through,
/// named as that client's rendering of an exception names the service: a refusal these
/// handlers RELAY travels inside that client's account of the refused call, so the caller
/// reads which service refused, with what status and under which request id.
const SDK_CLIENT: &str = "AppConfig";

/// The `TypeName` of an AWS AppConfig application.
pub const APPLICATION_TYPE_NAME: &str = "AWS::AppConfig::Application";

/// The `TypeName` of an environment of one of those applications.
pub const ENVIRONMENT_TYPE_NAME: &str = "AWS::AppConfig::Environment";

/// The `TypeName` of a configuration profile of one of those applications.
pub const CONFIGURATION_PROFILE_TYPE_NAME: &str = "AWS::AppConfig::ConfigurationProfile";

/// The `TypeName` of a hosted configuration version of one of those applications'
/// configuration profiles.
pub const HOSTED_VERSION_TYPE_NAME: &str = "AWS::AppConfig::HostedConfigurationVersion";

/// The property every one of these types carries the owning APPLICATION's id in, which is
/// also the first pointer of every compound identifier here
/// (`/properties/ApplicationId`).
const APPLICATION_ID: &str = "ApplicationId";

/// The property an environment carries its own minted id in (`/properties/EnvironmentId`).
const ENVIRONMENT_ID: &str = "EnvironmentId";

/// The property a hosted configuration version carries its profile's id in
/// (`/properties/ConfigurationProfileId`).
const CONFIGURATION_PROFILE_ID: &str = "ConfigurationProfileId";

/// The property a hosted configuration version carries its own version number in
/// (`/properties/VersionNumber`).
const VERSION_NUMBER: &str = "VersionNumber";

/// The name property an application and an environment are declared under (`Name`).
const NAME: &str = "Name";

/// The optional description all three types declare (`Description`).
const DESCRIPTION: &str = "Description";

/// The tag set an application and an environment carry (`Tags`), a list of `{ Key, Value }`
/// pairs.
const TAGS: &str = "Tags";

/// The configuration content a hosted configuration version holds (`Content`).
const CONTENT: &str = "Content";

/// The media type that content is in (`ContentType`).
const CONTENT_TYPE: &str = "ContentType";

/// The label a hosted configuration version may be published under (`VersionLabel`).
const VERSION_LABEL: &str = "VersionLabel";

/// The version a hosted configuration version was created against (`LatestVersionNumber`),
/// which a declaration states and no read reports.
const LATEST_VERSION_NUMBER: &str = "LatestVersionNumber";

/// EVERY property `AWS::AppConfig::Application`'s registry schema declares.
///
/// Catalog source: the `properties` object of that type's resource provider schema, as
/// CloudFormation publishes it (`DescribeType`) — the same properties the model reading below
/// has an arm for.
pub const APPLICATION_DECLARED_PROPERTIES: &[&str] =
    &[APPLICATION_ID, DESCRIPTION, NAME, TAGS];

/// EVERY property `AWS::AppConfig::Environment`'s registry schema declares; see
/// [`APPLICATION_DECLARED_PROPERTIES`] for where the set comes from. `Monitors` is declared
/// by the type and applied by nothing here, so a model naming one is refused rather than
/// accepted and dropped.
pub const ENVIRONMENT_DECLARED_PROPERTIES: &[&str] = &[
    APPLICATION_ID,
    DESCRIPTION,
    ENVIRONMENT_ID,
    MONITORS,
    NAME,
    TAGS,
];

/// The alarms an environment is monitored by (`Monitors`), which the owning service keeps as
/// records of its own that a call of its own installs — applied by nothing here.
const MONITORS: &str = "Monitors";

/// Where a configuration profile's configuration is stored (`LocationUri`), which that type's
/// schema declares `required`.
const LOCATION_URI: &str = "LocationUri";

/// The role AppConfig assumes to fetch a profile's configuration (`RetrievalRoleArn`).
const RETRIEVAL_ROLE_ARN: &str = "RetrievalRoleArn";

/// The validators a profile's configuration is checked against (`Validators`), which the
/// owning service keeps as records of its own — applied by nothing here.
const VALIDATORS: &str = "Validators";

/// The kind of configuration a profile holds (`Type`), which the owning service settles when
/// the profile is created.
const PROFILE_TYPE: &str = "Type";

/// The key a profile's configuration is encrypted under (`KmsKeyIdentifier`).
const KMS_KEY_IDENTIFIER: &str = "KmsKeyIdentifier";

/// The ARN of that key (`KmsKeyArn`), which the schema declares read-only and the owning
/// service resolves from the identifier when it is written ([`profile_key_arn`]): reported by
/// every read of a profile here, and carried by a model only with the ARN that profile already
/// answers to.
const KMS_KEY_ARN: &str = "KmsKeyArn";

/// EVERY property `AWS::AppConfig::ConfigurationProfile`'s registry schema declares; see
/// [`APPLICATION_DECLARED_PROPERTIES`].
pub const CONFIGURATION_PROFILE_DECLARED_PROPERTIES: &[&str] = &[
    APPLICATION_ID,
    CONFIGURATION_PROFILE_ID,
    DESCRIPTION,
    KMS_KEY_ARN,
    KMS_KEY_IDENTIFIER,
    LOCATION_URI,
    NAME,
    RETRIEVAL_ROLE_ARN,
    TAGS,
    PROFILE_TYPE,
    VALIDATORS,
];

/// EVERY property `AWS::AppConfig::HostedConfigurationVersion`'s registry schema declares;
/// see [`APPLICATION_DECLARED_PROPERTIES`].
pub const HOSTED_VERSION_DECLARED_PROPERTIES: &[&str] = &[
    APPLICATION_ID,
    CONFIGURATION_PROFILE_ID,
    CONTENT,
    CONTENT_TYPE,
    DESCRIPTION,
    LATEST_VERSION_NUMBER,
    VERSION_LABEL,
    VERSION_NUMBER,
];

/// The AWS AppConfig applications of one engine, as Cloud Control API resources.
pub struct ApplicationProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<AppConfigState>,
}

/// The environments of those applications, as Cloud Control API resources.
pub struct EnvironmentProvider {
    /// The owning service's store; see [`ApplicationProvider::state`].
    state: ::engine::ServiceState<AppConfigState>,
}

/// The hosted configuration versions of those applications' configuration profiles, as Cloud
/// Control API resources.
pub struct HostedVersionProvider {
    /// The owning service's store; see [`ApplicationProvider::state`].
    state: ::engine::ServiceState<AppConfigState>,
}

/// The configuration profiles of those applications, as Cloud Control API resources.
pub struct ConfigurationProfileProvider {
    /// The owning service's store; see [`ApplicationProvider::state`].
    state: ::engine::ServiceState<AppConfigState>,
}

impl ConfigurationProfileProvider {
    /// See [`ApplicationProvider::for_engine`].
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        appconfig::service_state(engine).map(|state| Self { state })
    }
}

impl NativeResourceProvider for ConfigurationProfileProvider {
    fn type_name(&self) -> &'static str {
        CONFIGURATION_PROFILE_TYPE_NAME
    }

    /// The FIRST pointer of this type's compound primary identifier; see
    /// [`EnvironmentProvider::identifier_property`].
    fn identifier_property(&self) -> &'static str {
        APPLICATION_ID
    }

    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["appconfig:CreateConfigurationProfile"];
        const CHANGE: &[&str] = &["appconfig:UpdateConfigurationProfile"];
        const REMOVE: &[&str] = &["appconfig:DeleteConfigurationProfile"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_UPDATE => CHANGE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The identifier the profile a create describes will answer to: the application it is
    /// under, as that store resolves the reference the model carries, and the profile id the
    /// owning service draws for it. See [`EnvironmentProvider::assigned_identifier`].
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        let _ = region;
        let reference = properties.get(APPLICATION_ID)?.as_str()?.to_string();
        let mut store = self.state.lock();
        let application_id = store
            .resolve_application_id(&reference)
            .unwrap_or(reference);
        Some(compound(&[application_id, store.mint_id()]))
    }

    /// The profile id in that identifier is one the owning service ALLOCATES; see
    /// [`ApplicationProvider::identifier_is_allocated`].
    fn identifier_is_allocated(&self) -> bool {
        true
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let _ = region;
        let [application, profile] = segments(identifier)?;
        let store = self.state.lock();
        let application_id = store.resolve_application_id(&application)?;
        store
            .resolve_configuration_profile(&application_id, &profile)
            .map(|profile| profile_model(&application_id, profile))
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let _ = region;
        let store = self.state.lock();
        let mut held: Vec<(String, Value)> = store
            .all_applications()
            .flat_map(|application| {
                application.profiles.values().map(|profile| {
                    (
                        compound(&[application.id.clone(), profile.id.clone()]),
                        profile_model(&application.id, profile),
                    )
                })
            })
            .filter(|(identifier, _)| after.is_none_or(|after| identifier.as_str() > after))
            .collect();
        held.sort_by(|(left, _), (right, _)| left.cmp(right));
        held.truncate(limit);
        held
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = at;
        let [application_id, profile_id] = segments(identifier).ok_or(NativeRefusal::NotFound)?;
        // Nothing is held under this identifier yet, so a model carrying the `KmsKeyArn` the
        // owning service computes carries a value no profile answers to.
        let desired = DesiredProfile::read(&profile_id, properties, None)?;
        // The cross-field rules AppConfig's own `CreateConfigurationProfile` holds a profile to,
        // each read from that service rather than restated here, so a profile created through
        // this API is one that service's own create would have made: the kind of configuration
        // decides which store may hold it, where the configuration lives decides whether a
        // retrieval role is needed to read it, and a customer managed key applies only to the
        // configuration data AppConfig itself holds. Judged on the model alone, before the store
        // is locked, so a refused create writes nothing.
        if let Some(reason) = appconfig::location_uri_refusal_for_type(
            desired
                .profile_type
                .as_deref()
                .unwrap_or(appconfig::FREEFORM_PROFILE_TYPE),
            &desired.location_uri,
        ) {
            return Err(relayed_bad_request(&reason));
        }
        if appconfig::location_uri_requires_retrieval_role(&desired.location_uri)
            && desired.retrieval_role_arn.is_none()
        {
            return Err(relayed_bad_request(
                &appconfig::retrieval_role_required_message(&desired.location_uri),
            ));
        }
        if let Some(reason) = appconfig::configuration_key::non_hosted_key_refusal(
            &desired.location_uri,
            desired.kms_key_identifier.as_deref(),
        ) {
            return Err(relayed_bad_request(&reason));
        }
        // The ARN of the key the model named, resolved where the identifier is written, as
        // the owning service's own create resolves it.
        let kms_key_arn = profile_key_arn(region, desired.kms_key_identifier.as_deref());
        let mut store = self.state.lock();
        let application = store
            .application_mut(&application_id)
            .ok_or(NativeRefusal::NotFound)?;
        if application.profiles.contains_key(&profile_id) {
            return Err(NativeRefusal::AlreadyExists);
        }
        let profile = appconfig::ConfigurationProfile {
            id: profile_id,
            application_id: application_id.clone(),
            name: desired.name,
            description: desired.description,
            location_uri: desired.location_uri,
            retrieval_role_arn: desired.retrieval_role_arn,
            validators: Vec::new(),
            // "A profile always has a kind": a model that declares none creates a freeform
            // profile, which is the owning service's own default.
            profile_type: desired
                .profile_type
                .unwrap_or_else(|| appconfig::FREEFORM_PROFILE_TYPE.to_string()),
            // The ARN of what `KmsKeyIdentifier` names, resolved the one way the owning
            // service resolves it, so a profile created through this API reports the same
            // `KmsKeyArn` as one created through that service's own API; `None` where the
            // model named no key.
            kms_key_identifier: desired.kms_key_identifier,
            // The ARN of what that identifier names, resolved above.
            kms_key_arn,
            hosted_versions: BTreeMap::new(),
            // AppConfig numbers a profile's hosted configuration versions from 1.
            next_version_number: 1,
            tags: tag_map(desired.tags),
        };
        application
            .try_insert_profile(profile)
            .map(|profile| profile_model(&application_id, profile))
            .ok_or_else(|| NativeRefusal::AtCapacity(profile_quota_message(&application_id)))
    }

    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = at;
        let [application_id, profile_id] = segments(identifier).ok_or(NativeRefusal::NotFound)?;
        let mut store = self.state.lock();
        let resolved = store
            .resolve_application_id(&application_id)
            .ok_or(NativeRefusal::NotFound)?;
        // The ARN the profile already reports, which is the value a model assembled from a read
        // of it carries back at that read-only property — and the store its configuration lives
        // in, which no patch can change (`LocationUri` is not a member of that service's own
        // update), so it is the STORED location the rules below are judged against.
        let (held_key_arn, location_uri) = store
            .resolve_configuration_profile(&resolved, &profile_id)
            .map(|profile| (profile.kms_key_arn.clone(), profile.location_uri.clone()))
            .ok_or(NativeRefusal::NotFound)?;
        let desired = DesiredProfile::read(&profile_id, properties, held_key_arn.as_deref())?;
        // The same cross-field rules AppConfig's own update applies to the record a patch would
        // leave behind: a profile whose location needs a retrieval role must still carry one
        // afterwards, and one pointing at another store may not name a customer managed key —
        // AppConfig encrypts nothing of a configuration it does not hold.
        if appconfig::location_uri_requires_retrieval_role(&location_uri)
            && desired.retrieval_role_arn.is_none()
        {
            return Err(relayed_bad_request(
                &appconfig::retrieval_role_required_message(&location_uri),
            ));
        }
        if let Some(reason) = appconfig::configuration_key::non_hosted_key_refusal(
            &location_uri,
            desired.kms_key_identifier.as_deref(),
        ) {
            return Err(relayed_bad_request(&reason));
        }
        // The ARN follows the identifier the patch writes, so the two cannot disagree about
        // which key the profile names: a model that re-points the profile reports that key's
        // ARN and one that names none reports no ARN.
        let kms_key_arn = profile_key_arn(region, desired.kms_key_identifier.as_deref());
        let profile = store
            .resolve_configuration_profile_mut(&resolved, &profile_id)
            .ok_or(NativeRefusal::NotFound)?;
        profile.name = desired.name;
        profile.description = desired.description;
        profile.retrieval_role_arn = desired.retrieval_role_arn;
        profile.kms_key_identifier = desired.kms_key_identifier;
        profile.kms_key_arn = kms_key_arn;
        profile.tags = tag_map(desired.tags);
        Ok(profile_model(&resolved, profile))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let _ = (region, at);
        let [application_id, profile_id] = segments(identifier).ok_or(NativeRefusal::NotFound)?;
        let mut store = self.state.lock();
        let removed = store
            .remove_resolved_configuration_profile(&application_id, &profile_id)
            .ok_or(NativeRefusal::NotFound)?;
        // The profile takes its hosted configuration versions with it, so their content goes
        // back to the owning service's own budget; see [`held_content_bytes`].
        store.release_hosted_configuration_bytes(profile_content_bytes(&removed));
        Ok(())
    }
}

impl ApplicationProvider {
    /// The provider for the AWS AppConfig store THIS engine carries, or `None` when it
    /// carries none.
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        appconfig::service_state(engine).map(|state| Self { state })
    }
}

impl EnvironmentProvider {
    /// See [`ApplicationProvider::for_engine`].
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        appconfig::service_state(engine).map(|state| Self { state })
    }
}

impl HostedVersionProvider {
    /// See [`ApplicationProvider::for_engine`].
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        appconfig::service_state(engine).map(|state| Self { state })
    }
}

impl NativeResourceProvider for ApplicationProvider {
    fn type_name(&self) -> &'static str {
        APPLICATION_TYPE_NAME
    }

    fn identifier_property(&self) -> &'static str {
        APPLICATION_ID
    }

    /// The owning service's calls this provider's handler makes.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["appconfig:CreateApplication"];
        const CHANGE: &[&str] = &["appconfig:UpdateApplication"];
        const REMOVE: &[&str] = &["appconfig:DeleteApplication"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_UPDATE => CHANGE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The id the application a create describes will answer to: the type's primary
    /// identifier is `readOnly` in its schema, so no desired state carries it and the owning
    /// service is what draws it ([`AppConfigState::mint_id`]).
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        let _ = (region, properties);
        Some(self.state.lock().mint_id())
    }

    /// That id is DRAWN from the owning service's own minting rather than computed from
    /// anything the desired state named, so it names a resource only once that service has
    /// really made one: a create it refused leaves nothing answering to it.
    fn identifier_is_allocated(&self) -> bool {
        true
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let _ = region;
        self.state
            .lock()
            .resolve_application(identifier)
            .map(application_model)
    }

    /// The application's minted id, for a reference given as the NAME it answers to — the one
    /// secondary identifier this type's schema declares.
    fn identifier_of_secondary(&self, property: &str, value: &str) -> Option<String> {
        (property == NAME)
            .then(|| {
                self.state
                    .lock()
                    .application_named(value, None)
                    .map(|application| application.id.clone())
            })
            .flatten()
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let _ = region;
        let store = self.state.lock();
        // The owning store holds applications in no order, so the window this listing is
        // about to report is taken by the identifier a Cloud Control listing pages over.
        let mut held: Vec<(String, Value)> = store
            .all_applications()
            .filter(|application| after.is_none_or(|after| application.id.as_str() > after))
            .map(|application| (application.id.clone(), application_model(application)))
            .collect();
        held.sort_by(|(left, _), (right, _)| left.cmp(right));
        held.truncate(limit);
        held
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = (region, at);
        let desired = DesiredApplication::read(identifier, properties)?;
        let mut store = self.state.lock();
        if store.application(identifier).is_some() {
            return Err(NativeRefusal::AlreadyExists);
        }
        // "Applications: 100 max", the quota `ServiceQuotaExceededException`'s own
        // documentation states — the bound the owning service enforces, in that service's own
        // terms rather than in a wording this path invents.
        if store.application_quota_reached() {
            return Err(NativeRefusal::AtCapacity(application_quota_message()));
        }
        // An application's NAME addresses it in that service — every `ApplicationIdentifier`
        // member is "the application ID or name" — so a second application under one name is
        // refused there, and refused here with that service's own diagnostic.
        if let Some(holder) = store.application_named(&desired.name, None) {
            let taken = appconfig::application_name_taken(&desired.name, &holder.id);
            return Err(NativeRefusal::Rejected(taken));
        }
        let application = appconfig::Application::new(
            identifier.to_string(),
            desired.name,
            desired.description,
            tag_map(desired.tags),
        );
        store
            .try_insert_application(application)
            .map(application_model)
            .ok_or_else(|| NativeRefusal::AtCapacity(application_quota_message()))
    }

    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = (region, at);
        let desired = DesiredApplication::read(identifier, properties)?;
        let mut store = self.state.lock();
        if let Some(holder) = store.application_named(&desired.name, Some(identifier)) {
            let taken = appconfig::application_name_taken(&desired.name, &holder.id);
            return Err(NativeRefusal::Rejected(taken));
        }
        let application = store
            .application_mut(identifier)
            .ok_or(NativeRefusal::NotFound)?;
        application.name = desired.name;
        application.description = desired.description;
        application.tags = tag_map(desired.tags);
        Ok(application_model(application))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let _ = (region, at);
        let mut store = self.state.lock();
        let removed = store
            .remove_application(identifier)
            .ok_or(NativeRefusal::NotFound)?;
        // An application takes its configuration profiles with it, and each of those its
        // hosted configuration versions, so the content they held goes back to the owning
        // service's own budget exactly as that service's own delete gives it back.
        store.release_hosted_configuration_bytes(held_content_bytes(&removed));
        Ok(())
    }
}

/// How many bytes of hosted configuration content `application` holds across every profile of
/// it: what a delete of the application gives back to the owning service's budget.
fn held_content_bytes(application: &appconfig::Application) -> usize {
    application
        .profiles
        .values()
        .map(profile_content_bytes)
        .fold(0_usize, usize::saturating_add)
}

/// How many bytes of hosted configuration content one profile holds; see
/// [`held_content_bytes`].
fn profile_content_bytes(profile: &appconfig::ConfigurationProfile) -> usize {
    profile
        .hosted_versions
        .values()
        .map(|version| version.content.len())
        .fold(0_usize, usize::saturating_add)
}

impl NativeResourceProvider for EnvironmentProvider {
    fn type_name(&self) -> &'static str {
        ENVIRONMENT_TYPE_NAME
    }

    /// The FIRST pointer of this type's compound primary identifier; the whole set is the
    /// type's own schema's (`crate::state::primary_identifiers`).
    fn identifier_property(&self) -> &'static str {
        APPLICATION_ID
    }

    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["appconfig:CreateEnvironment"];
        const CHANGE: &[&str] = &["appconfig:UpdateEnvironment"];
        const REMOVE: &[&str] = &["appconfig:DeleteEnvironment"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_UPDATE => CHANGE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The identifier the environment a create describes will answer to: the application it
    /// is under, as that store resolves the reference the model carries, and the environment
    /// id the owning service draws for it — joined the way the registry joins a compound
    /// identifier.
    ///
    /// The application reference is RESOLVED here because the model may name it by id or by
    /// name — every `ApplicationIdentifier` of that service is "the application ID or name" —
    /// while the identifier this API reports is always the id. An application the store does
    /// not hold leaves the reference as it was written, so the create fails with that
    /// service's own not-found rather than being refused with an identifier nothing named.
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        let _ = region;
        let reference = properties.get(APPLICATION_ID)?.as_str()?.to_string();
        let mut store = self.state.lock();
        let application_id = store
            .resolve_application_id(&reference)
            .unwrap_or(reference);
        Some(compound(&[application_id, store.mint_id()]))
    }

    /// The environment id in that identifier is one the owning service ALLOCATES; see
    /// [`ApplicationProvider::identifier_is_allocated`].
    fn identifier_is_allocated(&self) -> bool {
        true
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let _ = region;
        let [application, environment] = segments(identifier)?;
        let store = self.state.lock();
        let application = store.resolve_application(&application)?;
        let environment = application.resolve_environment(&environment)?;
        Some(environment_model(environment))
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let _ = region;
        let store = self.state.lock();
        let mut held: Vec<(String, Value)> = store
            .all_applications()
            .flat_map(|application| application.environments.values())
            .map(|environment| {
                (
                    compound(&[environment.application_id.clone(), environment.id.clone()]),
                    environment_model(environment),
                )
            })
            .filter(|(identifier, _)| after.is_none_or(|after| identifier.as_str() > after))
            .collect();
        held.sort_by(|(left, _), (right, _)| left.cmp(right));
        held.truncate(limit);
        held
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = (region, at);
        let [application_id, environment_id] =
            segments(identifier).ok_or(NativeRefusal::NotFound)?;
        let desired = DesiredEnvironment::read(&environment_id, properties)?;
        let held_under = application_id.clone();
        let mut store = self.state.lock();
        let application = store
            .application_mut(&application_id)
            .ok_or(NativeRefusal::NotFound)?;
        if application.environments.contains_key(&environment_id) {
            return Err(NativeRefusal::AlreadyExists);
        }
        if application.environment_quota_reached() {
            return Err(NativeRefusal::AtCapacity(environment_quota_message(
                &held_under,
            )));
        }
        let environment = appconfig::Environment::new(
            environment_id,
            application_id,
            desired.name,
            desired.description,
            Vec::new(),
            tag_map(desired.tags),
        );
        application
            .try_insert_environment(environment)
            .map(environment_model)
            .ok_or_else(|| NativeRefusal::AtCapacity(environment_quota_message(&held_under)))
    }

    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = (region, at);
        let [application_id, environment_id] =
            segments(identifier).ok_or(NativeRefusal::NotFound)?;
        let desired = DesiredEnvironment::read(&environment_id, properties)?;
        let mut store = self.state.lock();
        let environment = store
            .resolve_application_mut(&application_id)
            .and_then(|application| application.resolve_environment_mut(&environment_id))
            .ok_or(NativeRefusal::NotFound)?;
        environment.name = desired.name;
        environment.description = desired.description;
        environment.tags = tag_map(desired.tags);
        Ok(environment_model(environment))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let _ = (region, at);
        let [application_id, environment_id] =
            segments(identifier).ok_or(NativeRefusal::NotFound)?;
        self.state
            .lock()
            .resolve_application_mut(&application_id)
            .and_then(|application| application.delete_resolved_environment(&environment_id))
            .map(|_| ())
            .ok_or(NativeRefusal::NotFound)
    }
}

impl NativeResourceProvider for HostedVersionProvider {
    fn type_name(&self) -> &'static str {
        HOSTED_VERSION_TYPE_NAME
    }

    /// The FIRST pointer of this type's compound primary identifier; see
    /// [`EnvironmentProvider::identifier_property`].
    fn identifier_property(&self) -> &'static str {
        APPLICATION_ID
    }

    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["appconfig:CreateHostedConfigurationVersion"];
        const REMOVE: &[&str] = &["appconfig:DeleteHostedConfigurationVersion"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The identifier the version a create describes will answer to: the application and the
    /// configuration profile it is under, each as the owning store resolves the reference the
    /// model carries, and the version number that profile will give it.
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        let _ = region;
        let application = properties.get(APPLICATION_ID)?.as_str()?.to_string();
        let profile = properties
            .get(CONFIGURATION_PROFILE_ID)?
            .as_str()?
            .to_string();
        let store = self.state.lock();
        let application_id = store
            .resolve_application_id(&application)
            .unwrap_or(application);
        let (profile_id, number) = match store
            .resolve_configuration_profile(&application_id, &profile)
        {
            Some(held) => (held.id.clone(), held.next_version_number),
            // A profile the store does not hold leaves the reference as it was written and
            // the version at the first one, so the create fails with that service's own
            // not-found rather than being refused with an identifier nothing named.
            None => (profile, 1),
        };
        Some(compound(&[application_id, profile_id, number.to_string()]))
    }

    /// The version NUMBER in that identifier is one the profile ALLOCATES, so it names a
    /// version only once the owning service has really written one; see
    /// [`ApplicationProvider::identifier_is_allocated`].
    fn identifier_is_allocated(&self) -> bool {
        true
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let _ = region;
        let [application, profile, version] = segments(identifier)?;
        let store = self.state.lock();
        let application_id = store.resolve_application_id(&application)?;
        let profile = store.resolve_configuration_profile(&application_id, &profile)?;
        let held = profile.resolve_hosted_version(&version)?;
        Some(hosted_version_model(&application_id, &profile.id, held))
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let _ = region;
        let store = self.state.lock();
        let mut held: Vec<(String, Value)> = store
            .all_applications()
            .flat_map(|application| {
                application.profiles.values().flat_map(|profile| {
                    profile.hosted_versions.values().map(|version| {
                        (
                            compound(&[
                                application.id.clone(),
                                profile.id.clone(),
                                version.version_number.to_string(),
                            ]),
                            hosted_version_model(&application.id, &profile.id, version),
                        )
                    })
                })
            })
            .filter(|(identifier, _)| after.is_none_or(|after| identifier.as_str() > after))
            .collect();
        held.sort_by(|(left, _), (right, _)| left.cmp(right));
        held.truncate(limit);
        held
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = (region, at);
        let [application_id, profile_id, version] =
            segments(identifier).ok_or(NativeRefusal::NotFound)?;
        let desired = DesiredHostedVersion::read(properties)?;
        // "The configuration size" the owning service admits, in its own terms and with the
        // bound read from its own constant: a content longer than that is one no version of
        // it could hold, judged before the store is locked.
        if desired.content.len() > appconfig::MAX_HOSTED_CONFIGURATION_BYTES {
            return Err(NativeRefusal::AtCapacity(content_too_large(
                desired.content.len(),
            )));
        }
        let mut store = self.state.lock();
        let profile = store
            .configuration_profile_mut(&application_id, &profile_id)
            .ok_or(NativeRefusal::NotFound)?;
        // A hosted configuration version only exists in AppConfig's OWN hosted store, which a
        // profile selects with the one `LocationUri` that store is named by: a profile pointing
        // at Amazon S3, Parameter Store, Secrets Manager or a pipeline holds its configuration
        // THERE, so there is no hosted version to write and that service refuses the call with
        // a 400 ([`appconfig::invalid_location_uri`], its own clause, read from the owning
        // service rather than re-worded here). The create is held to that precondition exactly
        // as that service's own `CreateHostedConfigurationVersion` is, so a version is never
        // stored on a profile that could never serve it, and the refusal travels inside this
        // handler's client's account of the refused call.
        if profile.location_uri != appconfig::HOSTED_LOCATION_URI {
            return Err(relayed_bad_request(&appconfig::invalid_location_uri(
                &profile.location_uri,
            )));
        }
        if profile.hosted_versions.contains_key(&profile.next_version_number) {
            return Err(NativeRefusal::AlreadyExists);
        }
        let number = profile.next_version_number;
        // The identifier was assigned against the version this profile was about to give
        // out; if another call has taken it since, the version the create was accepted for
        // is no longer the one it would make, so nothing is written.
        if version != number.to_string() {
            return Err(NativeRefusal::AlreadyExists);
        }
        // Both the number of versions a profile keeps and the total content the owning
        // service holds are bounded THERE, so a loop of creates through this API cannot grow
        // the emulator's heap any further than a loop through that service's own API can:
        // the count is its per-profile quota and the bytes are reserved against its own
        // budget, which the delete below gives back.
        if profile.hosted_versions.len()
            >= appconfig::MAX_HOSTED_CONFIGURATION_VERSIONS_PER_PROFILE
        {
            return Err(NativeRefusal::AtCapacity(hosted_version_quota_message(
                &profile_id,
            )));
        }
        let stored_length = desired.content.len();
        if !store.reserve_hosted_configuration_bytes(stored_length) {
            return Err(NativeRefusal::AtCapacity(
                hosted_content_budget_message(),
            ));
        }
        let Some(profile) = store.configuration_profile_mut(&application_id, &profile_id) else {
            // The reservation is given back where the profile has gone since: nothing was
            // written, so nothing may stay charged.
            store.release_hosted_configuration_bytes(stored_length);
            return Err(NativeRefusal::NotFound);
        };
        profile.next_version_number = number.saturating_add(1);
        profile.hosted_versions.insert(
            number,
            appconfig::HostedConfigurationVersion {
                version_number: number,
                description: desired.description,
                content: desired.content,
                content_type: desired.content_type,
                version_label: desired.version_label,
                // A version created through this API is created under no deployment lock.
                created_under_lock: None,
                // And under no data key: drawing one is a call to the key service, which
                // this handler makes none of, so the version is held as it was written and
                // every reader of it reports no key rather than one nothing drew.
                kms_key: None,
            },
        );
        let held = profile
            .hosted_versions
            .get(&number)
            .ok_or(NativeRefusal::NotFound)?;
        Ok(hosted_version_model(
            &application_id,
            &profile_id,
            held,
        ))
    }

    /// A hosted configuration version is never changed in place: the type's provider declares
    /// no update handler, so this is refused before any handler is asked
    /// (`crate::state::type_supports_action`) and is reached only if that gate ever let it
    /// through.
    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = (region, identifier, properties, at);
        Err(NativeRefusal::Invalid(format!(
            "{HOSTED_VERSION_TYPE_NAME} cannot be updated"
        )))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let _ = (region, at);
        let [application, profile, version] = segments(identifier).ok_or(NativeRefusal::NotFound)?;
        let mut store = self.state.lock();
        let application_id = store
            .resolve_application_id(&application)
            .ok_or(NativeRefusal::NotFound)?;
        let profile_id = store
            .resolve_configuration_profile(&application_id, &profile)
            .map(|profile| profile.id.clone())
            .ok_or(NativeRefusal::NotFound)?;
        let number: i32 = version.parse().map_err(|_| NativeRefusal::NotFound)?;
        let removed = store
            .configuration_profile_mut(&application_id, &profile_id)
            .and_then(|profile| profile.hosted_versions.remove(&number))
            .ok_or(NativeRefusal::NotFound)?;
        // The removed version gives its content back to the owning service's own budget, so a
        // create-and-delete loop through this API leaves that budget where it found it.
        store.release_hosted_configuration_bytes(removed.content.len());
        Ok(())
    }
}

/// The owning service's own 400 for a call its own API would refuse, as these handlers report
/// one: that service's clause — read from the owning service rather than re-worded here —
/// inside this handler's client's account of the refused call, under the verdict a handler
/// states for invalid input from the user.
///
/// ONE rendering for every such refusal of this family, because what differs between them is
/// the clause AppConfig worded and not how this handler reports one.
fn relayed_bad_request(reason: &str) -> NativeRefusal {
    NativeRefusal::Invalid(relayed_refusal_message(
        reason,
        RelayedCall::once(SDK_CLIENT, crate::state::HANDLER_REFUSED_CALL_STATUS),
    ))
}

/// How the owning service states a hosted configuration content past the size it admits, with
/// the bound read from its own constant.
fn content_too_large(submitted: usize) -> String {
    format!(
        "The configuration is {submitted} bytes, above the maximum of {} bytes a hosted \
         configuration version may hold.",
        appconfig::MAX_HOSTED_CONFIGURATION_BYTES
    )
}

/// The quota the owning service states for the hosted configuration versions one profile may
/// hold; see [`application_quota_message`].
fn hosted_version_quota_message(profile_id: &str) -> String {
    format!(
        "Cannot create another hosted configuration version: configuration profile \
         {profile_id} already holds the maximum of {}.",
        appconfig::MAX_HOSTED_CONFIGURATION_VERSIONS_PER_PROFILE
    )
}

/// The total hosted-configuration budget the owning service holds, in its own words.
fn hosted_content_budget_message() -> String {
    format!(
        "Cannot store another hosted configuration version: this emulator already holds its \
         maximum of {} bytes of hosted configuration content.",
        appconfig::MAX_TOTAL_HOSTED_CONFIGURATION_BYTES
    )
}

/// The quota the owning service states for the applications one account may hold, in that
/// service's own words: the bound it publishes ("Applications: 100 max") read from its own
/// constant rather than restated here.
fn application_quota_message() -> String {
    format!(
        "Cannot create another application: this account already holds the maximum of {} \
         applications.",
        appconfig::MAX_APPLICATIONS
    )
}

/// The quota the owning service states for the environments one application may hold; see
/// [`application_quota_message`].
fn environment_quota_message(application_id: &str) -> String {
    format!(
        "Cannot create another environment: application {application_id} already holds the \
         maximum of {} environments.",
        appconfig::MAX_ENVIRONMENTS_PER_APPLICATION
    )
}

/// The resource model one application renders as — the schema's properties the owning record
/// carries, and only those it HAS.
fn application_model(application: &appconfig::Application) -> Value {
    let mut model = Map::new();
    model.insert(
        APPLICATION_ID.to_string(),
        Value::from(application.id.clone()),
    );
    model.insert(NAME.to_string(), Value::from(application.name.clone()));
    if let Some(description) = &application.description {
        model.insert(DESCRIPTION.to_string(), Value::from(description.clone()));
    }
    if !application.tags.is_empty() {
        model.insert(TAGS.to_string(), tag_list(&application.tags));
    }
    Value::Object(model)
}

/// The resource model one environment renders as; see [`application_model`].
fn environment_model(environment: &appconfig::Environment) -> Value {
    let mut model = Map::new();
    model.insert(
        APPLICATION_ID.to_string(),
        Value::from(environment.application_id.clone()),
    );
    model.insert(
        ENVIRONMENT_ID.to_string(),
        Value::from(environment.id.clone()),
    );
    model.insert(NAME.to_string(), Value::from(environment.name.clone()));
    if let Some(description) = &environment.description {
        model.insert(DESCRIPTION.to_string(), Value::from(description.clone()));
    }
    if !environment.tags.is_empty() {
        model.insert(TAGS.to_string(), tag_list(&environment.tags));
    }
    Value::Object(model)
}

/// The resource model one hosted configuration version renders as.
///
/// `LatestVersionNumber` is NOT in it: the schema declares it `writeOnly` — it is the version
/// a declaration states it was created against, which no read of the version reports. The
/// CONTENT is, because that is what `appconfig:GetHostedConfigurationVersion`, the call the
/// type's read handler reads a version with, answers.
fn hosted_version_model(
    application_id: &str,
    profile_id: &str,
    version: &appconfig::HostedConfigurationVersion,
) -> Value {
    let mut model = Map::new();
    model.insert(
        APPLICATION_ID.to_string(),
        Value::from(application_id.to_string()),
    );
    model.insert(
        CONFIGURATION_PROFILE_ID.to_string(),
        Value::from(profile_id.to_string()),
    );
    model.insert(
        VERSION_NUMBER.to_string(),
        Value::from(version.version_number),
    );
    model.insert(
        CONTENT_TYPE.to_string(),
        Value::from(version.content_type.clone()),
    );
    // The configuration itself, as the text the owning service answers it as. A version whose
    // content is not text in the first place is reported without it rather than with bytes a
    // client cannot read back as the content it wrote.
    if let Ok(content) = ::std::str::from_utf8(&version.content) {
        model.insert(CONTENT.to_string(), Value::from(content.to_string()));
    }
    if let Some(description) = &version.description {
        model.insert(DESCRIPTION.to_string(), Value::from(description.clone()));
    }
    if let Some(label) = &version.version_label {
        model.insert(VERSION_LABEL.to_string(), Value::from(label.clone()));
    }
    Value::Object(model)
}

/// The resource model one configuration profile renders as; see [`application_model`].
fn profile_model(application_id: &str, profile: &appconfig::ConfigurationProfile) -> Value {
    let mut model = Map::new();
    model.insert(
        APPLICATION_ID.to_string(),
        Value::from(application_id.to_string()),
    );
    model.insert(
        CONFIGURATION_PROFILE_ID.to_string(),
        Value::from(profile.id.clone()),
    );
    model.insert(NAME.to_string(), Value::from(profile.name.clone()));
    model.insert(
        LOCATION_URI.to_string(),
        Value::from(profile.location_uri.clone()),
    );
    model.insert(
        PROFILE_TYPE.to_string(),
        Value::from(profile.profile_type.clone()),
    );
    if let Some(description) = &profile.description {
        model.insert(DESCRIPTION.to_string(), Value::from(description.clone()));
    }
    if let Some(role) = &profile.retrieval_role_arn {
        model.insert(RETRIEVAL_ROLE_ARN.to_string(), Value::from(role.clone()));
    }
    if let Some(key) = &profile.kms_key_identifier {
        model.insert(KMS_KEY_IDENTIFIER.to_string(), Value::from(key.clone()));
    }
    // The ARN of what that identifier names, which the type's schema declares read-only: the
    // owning service computed it when the identifier was written, so every read reports it.
    if let Some(arn) = &profile.kms_key_arn {
        model.insert(KMS_KEY_ARN.to_string(), Value::from(arn.clone()));
    }
    if !profile.tags.is_empty() {
        model.insert(TAGS.to_string(), tag_list(&profile.tags));
    }
    Value::Object(model)
}

/// The ARN of the key a profile's `KmsKeyIdentifier` names, resolved the way the owning
/// service resolves it when that identifier is written
/// ([`appconfig::configuration_key::key_arn`]) — so a profile written through this API
/// reports the same `KmsKeyArn` as one written through that service's own API, and a model
/// naming no key leaves the record holding none.
fn profile_key_arn(region: &str, identifier: Option<&str>) -> Option<String> {
    appconfig::configuration_key::named_key(identifier)
        .map(|named| appconfig::configuration_key::key_arn(region, named))
}

/// What a resource model asks a configuration profile to be; see [`DesiredApplication`].
struct DesiredProfile {
    /// The name the profile is to answer to.
    name: String,
    /// The description it is to carry.
    description: Option<String>,
    /// Where its configuration is stored.
    location_uri: String,
    /// The role AppConfig assumes to fetch it.
    retrieval_role_arn: Option<String>,
    /// The kind of configuration it holds, or `None` to take the owning service's default.
    profile_type: Option<String>,
    /// The key its configuration is encrypted under.
    kms_key_identifier: Option<String>,
    /// The tag set it is to carry.
    tags: BTreeMap<String, String>,
}

impl DesiredProfile {
    /// Read `properties` as the model of the profile the pair of ids addresses; see
    /// [`DesiredEnvironment::read`] for why the application half is not compared.
    ///
    /// `held` is the `KmsKeyArn` the profile already reports, where one is held: that property
    /// is the owning service's to compute, so a model may CARRY it — every read reports it —
    /// with the ARN the profile already answers to and nothing else.
    fn read(
        profile_id: &str,
        properties: &Value,
        held: Option<&str>,
    ) -> Result<Self, NativeRefusal> {
        let model = object(CONFIGURATION_PROFILE_TYPE_NAME, properties)?;
        let mut desired = Self {
            name: String::new(),
            description: None,
            location_uri: String::new(),
            retrieval_role_arn: None,
            profile_type: None,
            kms_key_identifier: None,
            tags: BTreeMap::new(),
        };
        for (property, value) in model {
            match property.as_str() {
                // The application this profile is under, named by id or by name; see
                // [`DesiredEnvironment::read`].
                APPLICATION_ID => {
                    text(property, value)?;
                }
                CONFIGURATION_PROFILE_ID => {
                    super::require_value(property, value, profile_id)?;
                }
                NAME => desired.name = text(property, value)?,
                DESCRIPTION => desired.description = Some(text(property, value)?),
                LOCATION_URI => desired.location_uri = text(property, value)?,
                RETRIEVAL_ROLE_ARN => desired.retrieval_role_arn = Some(text(property, value)?),
                PROFILE_TYPE => desired.profile_type = Some(text(property, value)?),
                KMS_KEY_IDENTIFIER => desired.kms_key_identifier = Some(text(property, value)?),
                TAGS => desired.tags = super::tag_set(value)?,
                // The ARN of the key `KmsKeyIdentifier` names, which the owning service computes
                // from that identifier; see this reader's `held`.
                KMS_KEY_ARN => {
                    super::require_held(CONFIGURATION_PROFILE_TYPE_NAME, property, value, held)?;
                }
                // Properties of the type the OWNING service keeps as records of its own,
                // which this path does not write.
                VALIDATORS => {
                    return Err(super::unsupported(CONFIGURATION_PROFILE_TYPE_NAME, property));
                }
                other => return Err(undeclared(CONFIGURATION_PROFILE_TYPE_NAME, other)),
            }
        }
        require_named(CONFIGURATION_PROFILE_TYPE_NAME, &desired.name)?;
        if desired.location_uri.is_empty() {
            return Err(NativeRefusal::Invalid(format!(
                "{LOCATION_URI} is a property of {CONFIGURATION_PROFILE_TYPE_NAME} a profile \
                 cannot be created without"
            )));
        }
        Ok(desired)
    }
}

/// The quota the owning service states for the configuration profiles one application may
/// hold; see [`application_quota_message`].
fn profile_quota_message(application_id: &str) -> String {
    format!(
        "Cannot create another configuration profile: application {application_id} already \
         holds the maximum of {} configuration profiles.",
        appconfig::MAX_CONFIGURATION_PROFILES_PER_APPLICATION
    )
}

/// What a resource model asks an application to be: the properties this path APPLIES.
struct DesiredApplication {
    /// The name the application is to answer to.
    name: String,
    /// The description it is to carry, or `None` for a model that names none.
    description: Option<String>,
    /// The tag set it is to carry.
    tags: BTreeMap<String, String>,
}

impl DesiredApplication {
    /// Read `properties` as the model of the application `identifier`, or state why the
    /// owning service would not take it.
    fn read(identifier: &str, properties: &Value) -> Result<Self, NativeRefusal> {
        let model = object(APPLICATION_TYPE_NAME, properties)?;
        let mut desired = Self {
            name: String::new(),
            description: None,
            tags: BTreeMap::new(),
        };
        for (property, value) in model {
            match property.as_str() {
                // The id is the owning service's own: a model may carry it — every read
                // reports it — but only with the value the application answers to.
                APPLICATION_ID => super::require_value(property, value, identifier)?,
                NAME => desired.name = text(property, value)?,
                DESCRIPTION => desired.description = Some(text(property, value)?),
                TAGS => desired.tags = super::tag_set(value)?,
                other => return Err(undeclared(APPLICATION_TYPE_NAME, other)),
            }
        }
        require_named(APPLICATION_TYPE_NAME, &desired.name)?;
        Ok(desired)
    }
}

/// What a resource model asks an environment to be; see [`DesiredApplication`].
struct DesiredEnvironment {
    /// The name the environment is to answer to.
    name: String,
    /// The description it is to carry.
    description: Option<String>,
    /// The tag set it is to carry.
    tags: BTreeMap<String, String>,
}

impl DesiredEnvironment {
    /// Read `properties` as the model of the environment the pair of ids addresses.
    ///
    /// The APPLICATION half of that identifier is not compared against the model: the model
    /// may name the application by id or by name, and the reference it carries was resolved
    /// into this resource's identifier before the handler was asked.
    fn read(environment_id: &str, properties: &Value) -> Result<Self, NativeRefusal> {
        let model = object(ENVIRONMENT_TYPE_NAME, properties)?;
        let mut desired = Self {
            name: String::new(),
            description: None,
            tags: BTreeMap::new(),
        };
        for (property, value) in model {
            match property.as_str() {
                // The application this environment is under: the model may name it by the id
                // the owning service minted or by the name that application answers to — every
                // `ApplicationIdentifier` of that service is "the application ID or name" —
                // and the reference was RESOLVED into this resource's identifier before the
                // handler was asked, so the value states which application and the identifier
                // states which id.
                APPLICATION_ID => {
                    text(property, value)?;
                }
                ENVIRONMENT_ID => super::require_value(property, value, environment_id)?,
                NAME => desired.name = text(property, value)?,
                DESCRIPTION => desired.description = Some(text(property, value)?),
                TAGS => desired.tags = super::tag_set(value)?,
                // A property of the type the OWNING service installs with a call of its own,
                // which this path does not make.
                MONITORS => return Err(super::unsupported(ENVIRONMENT_TYPE_NAME, property)),
                other => return Err(undeclared(ENVIRONMENT_TYPE_NAME, other)),
            }
        }
        require_named(ENVIRONMENT_TYPE_NAME, &desired.name)?;
        Ok(desired)
    }
}

/// What a resource model asks a hosted configuration version to be; see
/// [`DesiredApplication`].
struct DesiredHostedVersion {
    /// The configuration content the version holds.
    content: Vec<u8>,
    /// The media type that content is in.
    content_type: String,
    /// The description the version carries.
    description: Option<String>,
    /// The label it is published under.
    version_label: Option<String>,
}

impl DesiredHostedVersion {
    /// Read `properties` as the model of a version under the profile the pair of ids
    /// addresses; see [`DesiredEnvironment::read`] for why neither id is compared.
    fn read(properties: &Value) -> Result<Self, NativeRefusal> {
        let model = object(HOSTED_VERSION_TYPE_NAME, properties)?;
        let mut desired = Self {
            content: Vec::new(),
            content_type: String::new(),
            description: None,
            version_label: None,
        };
        for (property, value) in model {
            match property.as_str() {
                // The application and the profile this version is under, each named by id or
                // by name; see [`DesiredEnvironment::read`].
                APPLICATION_ID | CONFIGURATION_PROFILE_ID => {
                    text(property, value)?;
                }
                CONTENT => desired.content = text(property, value)?.into_bytes(),
                CONTENT_TYPE => desired.content_type = text(property, value)?,
                DESCRIPTION => desired.description = Some(text(property, value)?),
                VERSION_LABEL => desired.version_label = Some(text(property, value)?),
                // The version a declaration states it was created against, and the version
                // the profile actually gives it: both are the owning service's own, and a
                // create takes the next version of the profile whatever a model states.
                LATEST_VERSION_NUMBER | VERSION_NUMBER => {}
                other => return Err(undeclared(HOSTED_VERSION_TYPE_NAME, other)),
            }
        }
        if desired.content.is_empty() {
            return Err(NativeRefusal::Invalid(format!(
                "{CONTENT} is a property of {HOSTED_VERSION_TYPE_NAME} a version cannot be \
                 created without"
            )));
        }
        if desired.content_type.is_empty() {
            return Err(NativeRefusal::Invalid(format!(
                "{CONTENT_TYPE} is a property of {HOSTED_VERSION_TYPE_NAME} a version cannot \
                 be created without"
            )));
        }
        Ok(desired)
    }
}

/// The properties of `properties`, or why it is no resource model of `type_name` at all.
fn object<'a>(
    type_name: &str,
    properties: &'a Value,
) -> Result<&'a Map<String, Value>, NativeRefusal> {
    properties.as_object().ok_or_else(|| {
        NativeRefusal::Invalid(format!("{type_name} requires a resource model of its properties"))
    })
}

/// The refusal for a property `type_name`'s schema does not declare at all.
fn undeclared(type_name: &str, property: &str) -> NativeRefusal {
    NativeRefusal::Invalid(format!("{property} is not a property of {type_name}"))
}

/// The refusal for a model of `type_name` that names no `Name`: the schema declares it
/// `required`, and the owning service addresses the resource by it.
fn require_named(type_name: &str, name: &str) -> Result<(), NativeRefusal> {
    if name.is_empty() {
        return Err(NativeRefusal::Invalid(format!(
            "{NAME} is a property of {type_name} a resource cannot be created without"
        )));
    }
    Ok(())
}

/// The values of a COMPOUND primary identifier, joined the way the registry joins them.
fn compound(segments: &[String]) -> String {
    segments.join(&crate::state::COMPOUND_IDENTIFIER_DELIMITER.to_string())
}

/// The `N` values a compound identifier carries, or `None` for a reference carrying another
/// number of them — which names no resource of the type.
fn segments<const N: usize>(identifier: &str) -> Option<[String; N]> {
    let parts: Vec<String> = identifier
        .split(crate::state::COMPOUND_IDENTIFIER_DELIMITER)
        .map(str::to_string)
        .collect();
    <[String; N]>::try_from(parts).ok()
}

/// The owning service's tag map, from the tag set a resource model carries.
fn tag_map(tags: BTreeMap<String, String>) -> HashMap<String, String> {
    tags.into_iter().collect()
}

/// A tag set as a resource model carries it: the shared rendering every provider uses, over
/// the owning service's own unordered map.
fn tag_list(tags: &HashMap<String, String>) -> Value {
    super::tag_list(tags.iter())
}
