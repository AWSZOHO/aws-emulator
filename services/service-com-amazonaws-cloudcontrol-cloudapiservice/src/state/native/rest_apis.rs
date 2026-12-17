// SPDX-License-Identifier: CC0-1.0

//! `AWS::ApiGateway::RestApi`, as it lives in the Amazon API Gateway service's own store.
//!
//! A REST API is a resource of API Gateway: `apigateway:CreateRestApi` creates one and
//! assigns its id, `apigateway:GetRestApi` reports it and `apigateway:DeleteRestApi` removes
//! it, and the record of it lives in that service's state in the same shared engine. So this
//! provider holds a handle to THAT store and nothing of its own: an api this emulator holds is
//! one Cloud Control API resolves whichever API created it, an api created here is one that
//! service's own reads report and its own resources and stages hang under, and one API Gateway
//! no longer holds is one Cloud Control API reports as not found.
//!
//! ## Why the IDENTIFIER is the owning service's to mint
//!
//! The type's schema points `primaryIdentifier` at `/properties/RestApiId` and declares that
//! property `readOnly`: no desired state carries it, because API Gateway is what assigns it —
//! "ten lowercase alphanumeric characters", the width that service mints an account-held
//! record's id at. That is why this provider ASSIGNS the identifier
//! ([`NativeResourceProvider::assigned_identifier`]), drawing it from the owning store's own
//! minting, so the handle Cloud Control API reports is the one `apigateway:GetRestApi` takes
//! back and the one an `execute-api` address is built from.
//!
//! ## What this handler applies, and what it refuses
//!
//! The properties an api's own record carries are applied here. The properties that describe
//! an IMPORT — the OpenAPI definition an api is created from, where that document lives, how
//! warnings and parameters are handled, and the api a clone copies — are not: importing a
//! definition creates the resources, methods and integrations it declares, which is work
//! `apigateway:PutRestApi` does and this path does not, so a model asking for one is refused
//! rather than accepted with the document dropped. All of those are `writeOnly` in the
//! schema, so no read of the resource reports them either
//! (`crate::state::write_only_properties`).

use ::std::collections::{BTreeMap, BTreeSet};
use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_apigateway_backplanecontrolservice::ops::create_rest_api::{
    API_STATUS_AVAILABLE, ROOT_RESOURCE_PATH,
};
use ::service_com_amazonaws_apigateway_backplanecontrolservice::state as apigateway;

use super::{text, ApiGatewayState, NativeRefusal, NativeResourceProvider};

/// The `TypeName` this provider stands behind.
pub const TYPE_NAME: &str = "AWS::ApiGateway::RestApi";

/// The property that carries the type's primary identifier, which the schema's
/// `primaryIdentifier` points at (`/properties/RestApiId`).
const IDENTIFIER_PROPERTY: &str = "RestApiId";

/// The id of the api's implicit root resource (`RootResourceId`), which the schema declares
/// read-only.
const ROOT_RESOURCE_ID: &str = "RootResourceId";

/// The api's name (`Name`), which the schema declares `required`.
const NAME: &str = "Name";

/// The api's description (`Description`).
const DESCRIPTION: &str = "Description";

/// Where an api key is read from on a request (`ApiKeySourceType`).
const API_KEY_SOURCE_TYPE: &str = "ApiKeySourceType";

/// The media types the api treats as binary (`BinaryMediaTypes`).
const BINARY_MEDIA_TYPES: &str = "BinaryMediaTypes";

/// The smallest payload the api compresses (`MinimumCompressionSize`).
const MINIMUM_COMPRESSION_SIZE: &str = "MinimumCompressionSize";

/// Whether the default `execute-api` endpoint is switched off (`DisableExecuteApiEndpoint`).
const DISABLE_EXECUTE_API_ENDPOINT: &str = "DisableExecuteApiEndpoint";

/// The resource policy the api carries (`Policy`), as the JSON document that service stores.
const POLICY: &str = "Policy";

/// The api's tag set (`Tags`), a list of `{ Key, Value }` pairs.
const TAGS: &str = "Tags";

/// The endpoint types and VPC endpoints the api is reachable at (`EndpointConfiguration`),
/// which this path does not apply: the completion and the validation of that structure are
/// the owning service's own create's.
const ENDPOINT_CONFIGURATION: &str = "EndpointConfiguration";

/// The OpenAPI definition an api is IMPORTED from (`Body`) — see this module's header.
const BODY: &str = "Body";

/// Where that definition lives in Amazon S3 (`BodyS3Location`).
const BODY_S3_LOCATION: &str = "BodyS3Location";

/// The api a create CLONES (`CloneFrom`).
const CLONE_FROM: &str = "CloneFrom";

/// Whether an import fails on a warning (`FailOnWarnings`).
const FAIL_ON_WARNINGS: &str = "FailOnWarnings";

/// How an import treats the api it is applied to (`Mode`).
const MODE: &str = "Mode";

/// The extension parameters an import is read with (`Parameters`).
const PARAMETERS: &str = "Parameters";

/// EVERY property this type's registry schema declares, which is the set a resource model of
/// it may carry and no more.
///
/// Catalog source: the `properties` object of the `AWS::ApiGateway::RestApi` resource provider
/// schema, as CloudFormation publishes it (`DescribeType`) — the same properties the model
/// reading below has an arm for.
pub const DECLARED_PROPERTIES: &[&str] = &[
    API_KEY_SOURCE_TYPE,
    BINARY_MEDIA_TYPES,
    BODY,
    BODY_S3_LOCATION,
    CLONE_FROM,
    DESCRIPTION,
    DISABLE_EXECUTE_API_ENDPOINT,
    ENDPOINT_CONFIGURATION,
    FAIL_ON_WARNINGS,
    MINIMUM_COMPRESSION_SIZE,
    MODE,
    NAME,
    PARAMETERS,
    POLICY,
    IDENTIFIER_PROPERTY,
    ROOT_RESOURCE_ID,
    TAGS,
];

/// The properties of this type that describe an IMPORT rather than the api itself: what no
/// read reports. The three that name a DEFINITION are the ones no handler here applies; the
/// rest are settings of that one act, read and applied by nothing because there is no
/// definition to apply them to.
///
/// Published for the write-only projection every reported model goes through
/// (`crate::state::write_only_properties`), which is the one statement of what a read of this
/// type does not report.
pub const IMPORT_PROPERTIES: &[&str] = &[
    BODY,
    BODY_S3_LOCATION,
    CLONE_FROM,
    FAIL_ON_WARNINGS,
    MODE,
    PARAMETERS,
];

/// The Amazon API Gateway REST APIs of one engine, as Cloud Control API resources.
pub struct RestApiProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<ApiGatewayState>,
}

impl RestApiProvider {
    /// The provider for the API Gateway store THIS engine carries, or `None` when it carries
    /// none.
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        apigateway::service_state(engine).map(|state| Self { state })
    }
}

impl NativeResourceProvider for RestApiProvider {
    fn type_name(&self) -> &'static str {
        TYPE_NAME
    }

    fn identifier_property(&self) -> &'static str {
        IDENTIFIER_PROPERTY
    }

    /// The owning service's calls this provider's handler makes.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        const CREATE: &[&str] = &["apigateway:POST"];
        const CHANGE: &[&str] = &["apigateway:PATCH"];
        const REMOVE: &[&str] = &["apigateway:DELETE"];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_UPDATE => CHANGE,
            crate::state::OPERATION_DELETE => REMOVE,
            _ => &[],
        }
    }

    /// The api's own ARN, as the OWNING service builds one for a REST API.
    fn resource_arn(&self, region: &str, identifier: &str) -> Option<String> {
        Some(apigateway::service_arn(region, &format!("/restapis/{identifier}")))
    }

    /// The id the api a create describes will answer to: the type's primary identifier is
    /// `readOnly` in its schema, so no desired state carries it and the owning service is what
    /// draws it ([`ApiGatewayState::mint_id`]).
    fn assigned_identifier(&self, region: &str, properties: &Value) -> Option<String> {
        let _ = (region, properties);
        Some(self.state.lock().mint_id())
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        let _ = region;
        self.state.lock().rest_apis.get(identifier).map(model)
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let _ = region;
        let store = self.state.lock();
        // The owning store holds apis by id, in id order, which IS the order a Cloud Control
        // listing of this type pages over — so the window below is the page it reports.
        super::window(&store.rest_apis, after, limit)
            .map(|(id, api)| (id.clone(), model(api)))
            .collect()
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let desired = DesiredModel::read(identifier, properties, None)?;
        let mut store = self.state.lock();
        if store.rest_apis.contains_key(identifier) {
            return Err(NativeRefusal::AlreadyExists);
        }
        // The quota that service states for the REST APIs one account may hold, in its own
        // words.
        if store.rest_apis.len() >= apigateway::MAX_REST_APIS {
            return Err(NativeRefusal::AtCapacity(apigateway::quota_reached(
                "REST APIs",
                "account",
            )));
        }
        let root_resource_id = store.mint_id();
        let sequence = store.next_sequence();
        let mut resources = BTreeMap::new();
        resources.insert(
            root_resource_id.clone(),
            apigateway::ResourceEntry {
                id: root_resource_id.clone(),
                // The root resource has neither a parent nor a path part; its path is the
                // api's root.
                parent_id: None,
                path_part: None,
                path: ROOT_RESOURCE_PATH.to_string(),
                methods: BTreeMap::new(),
                sequence: 0,
            },
        );
        let mut entry = apigateway::RestApiEntry {
            id: identifier.to_string(),
            name: desired.name,
            description: desired.description,
            // The api's own `version` is not a property this type's schema declares, so a
            // created api carries none.
            version: None,
            created_date: Some(::aws_smithy_types::DateTime::from(at)),
            region: region.to_string(),
            binary_media_types: desired.binary_media_types,
            minimum_compression_size: desired.minimum_compression_size,
            // The members the owning service fills in itself when a request sets none, taken
            // from that service's own defaults rather than from values stated here.
            api_key_source: Some(
                desired
                    .api_key_source
                    .unwrap_or_else(|| apigateway::DEFAULT_API_KEY_SOURCE.to_string()),
            ),
            endpoint_configuration: Some(apigateway::defaulted_endpoint_configuration(None)),
            policy: desired.policy,
            // A document whose principals this path did not resolve binds no identity: the
            // owning service's own create is what resolves them, and nothing here claims it
            // did.
            policy_principal_ids: BTreeMap::new(),
            security_policy: Some(apigateway::DEFAULT_SECURITY_POLICY.to_string()),
            endpoint_access_mode: None,
            api_status: Some(API_STATUS_AVAILABLE.to_string()),
            api_status_message: None,
            tags: desired.tags,
            disable_execute_api_endpoint: desired.disable_execute_api_endpoint,
            root_resource_id,
            resources,
            // A new api carries no deployment, stage, gateway-response customization,
            // documentation part or version, authorizer, request validator or model of its
            // own: the owning service's own calls are what add them, and its two DEFAULT
            // models are seeded below.
            stages: BTreeMap::new(),
            deployments: BTreeMap::new(),
            gateway_responses: BTreeMap::new(),
            documentation_parts: BTreeMap::new(),
            documentation_versions: BTreeMap::new(),
            authorizers: BTreeMap::new(),
            request_validators: BTreeMap::new(),
            models: BTreeMap::new(),
            sequence,
        };
        // Every api API Gateway creates already holds its two default models, seeded by that
        // service's own seam so an api created here holds exactly what one created through its
        // own API does.
        apigateway::default_models::seed(&mut entry, &mut store);
        store.rest_apis.insert(identifier.to_string(), entry);
        store
            .rest_apis
            .get(identifier)
            .map(model)
            .ok_or(NativeRefusal::NotFound)
    }

    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        let _ = (region, at);
        let mut store = self.state.lock();
        let held = store
            .rest_apis
            .get(identifier)
            .ok_or(NativeRefusal::NotFound)?;
        let desired = DesiredModel::read(identifier, properties, Some(&Held::of(held)))?;
        let api = store
            .rest_apis
            .get_mut(identifier)
            .ok_or(NativeRefusal::NotFound)?;
        api.name = desired.name;
        api.description = desired.description;
        api.binary_media_types = desired.binary_media_types;
        api.minimum_compression_size = desired.minimum_compression_size;
        if let Some(source) = desired.api_key_source {
            api.api_key_source = Some(source);
        }
        api.policy = desired.policy;
        api.tags = desired.tags;
        api.disable_execute_api_endpoint = desired.disable_execute_api_endpoint;
        Ok(model(api))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let _ = (region, at);
        self.state
            .lock()
            .rest_apis
            .remove(identifier)
            .map(|_| ())
            .ok_or(NativeRefusal::NotFound)
    }
}

/// The resource model one api renders as — the schema's properties the owning record carries,
/// and only those it HAS.
fn model(api: &apigateway::RestApiEntry) -> Value {
    let mut model = Map::new();
    model.insert(IDENTIFIER_PROPERTY.to_string(), Value::from(api.id.clone()));
    model.insert(
        ROOT_RESOURCE_ID.to_string(),
        Value::from(api.root_resource_id.clone()),
    );
    model.insert(NAME.to_string(), Value::from(api.name.clone()));
    if let Some(description) = &api.description {
        model.insert(DESCRIPTION.to_string(), Value::from(description.clone()));
    }
    if let Some(source) = &api.api_key_source {
        model.insert(API_KEY_SOURCE_TYPE.to_string(), Value::from(source.clone()));
    }
    if !api.binary_media_types.is_empty() {
        model.insert(
            BINARY_MEDIA_TYPES.to_string(),
            Value::Array(
                api.binary_media_types
                    .iter()
                    .map(|media_type| Value::from(media_type.clone()))
                    .collect(),
            ),
        );
    }
    if let Some(size) = api.minimum_compression_size {
        model.insert(MINIMUM_COMPRESSION_SIZE.to_string(), Value::from(size));
    }
    if api.disable_execute_api_endpoint {
        model.insert(DISABLE_EXECUTE_API_ENDPOINT.to_string(), Value::Bool(true));
    }
    if let Some(policy) = &api.policy {
        model.insert(POLICY.to_string(), Value::from(policy.clone()));
    }
    if !api.tags.is_empty() {
        model.insert(TAGS.to_string(), super::tag_list(api.tags.iter()));
    }
    Value::Object(model)
}

/// What the owning service already HOLDS for an api a model is read against: the values the
/// read-only properties may be carried with, and nothing else.
struct Held {
    /// The id of the api's implicit root resource.
    root_resource_id: String,
}

impl Held {
    /// What `api` holds, read off the stored record.
    fn of(api: &apigateway::RestApiEntry) -> Self {
        Self {
            root_resource_id: api.root_resource_id.clone(),
        }
    }
}

/// What a resource model asks an api to be: the properties this path APPLIES.
struct DesiredModel {
    /// The name the api is to answer to.
    name: String,
    /// The description it is to carry.
    description: Option<String>,
    /// Where an api key is read from, or `None` to leave the owning service's default.
    api_key_source: Option<String>,
    /// The media types it treats as binary.
    binary_media_types: Vec<String>,
    /// The smallest payload it compresses.
    minimum_compression_size: Option<i32>,
    /// Whether the default `execute-api` endpoint is switched off.
    disable_execute_api_endpoint: bool,
    /// The resource policy document it carries.
    policy: Option<String>,
    /// The tag set it carries.
    tags: BTreeMap<String, String>,
}

impl DesiredModel {
    /// Read `properties` as the model of the api `identifier`, or state why the owning
    /// service would not take it.
    ///
    /// The read-only properties may be CARRIED — every read reports them, so a model a client
    /// round-trips carries them — but only with the value the api already answers to.
    fn read(
        identifier: &str,
        properties: &Value,
        held: Option<&Held>,
    ) -> Result<Self, NativeRefusal> {
        let Some(model) = properties.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut desired = Self {
            name: String::new(),
            description: None,
            api_key_source: None,
            binary_media_types: Vec::new(),
            minimum_compression_size: None,
            disable_execute_api_endpoint: false,
            policy: None,
            tags: BTreeMap::new(),
        };
        for (property, value) in model {
            match property.as_str() {
                IDENTIFIER_PROPERTY => super::require_value(property, value, identifier)?,
                ROOT_RESOURCE_ID => super::require_held(
                    TYPE_NAME,
                    property,
                    value,
                    held.map(|held| held.root_resource_id.as_str()),
                )?,
                NAME => desired.name = text(property, value)?,
                DESCRIPTION => desired.description = Some(text(property, value)?),
                API_KEY_SOURCE_TYPE => desired.api_key_source = Some(text(property, value)?),
                BINARY_MEDIA_TYPES => desired.binary_media_types = media_types(property, value)?,
                MINIMUM_COMPRESSION_SIZE => {
                    desired.minimum_compression_size = Some(
                        value
                            .as_i64()
                            .and_then(|size| i32::try_from(size).ok())
                            .ok_or_else(|| {
                                NativeRefusal::Invalid(format!(
                                    "{property} must be the number of bytes above which a \
                                     payload is compressed"
                                ))
                            })?,
                    );
                }
                DISABLE_EXECUTE_API_ENDPOINT => {
                    desired.disable_execute_api_endpoint = value.as_bool().ok_or_else(|| {
                        NativeRefusal::Invalid(format!("{property} must be true or false"))
                    })?;
                }
                POLICY => desired.policy = Some(policy_document(property, value)?),
                TAGS => desired.tags = super::tag_set(value)?,
                // The endpoint configuration: its completion and its validation are the
                // OWNING service's own create's, which this path does not make.
                ENDPOINT_CONFIGURATION => {
                    return Err(super::unsupported(TYPE_NAME, property));
                }
                // How an IMPORT is read — whether it fails on a warning, the mode it is
                // applied in, and the extension parameters it is read with. Each is a setting
                // of that one act rather than a property of the api's record: an api created
                // from no definition document carries none of them and no read reports them,
                // so they are read and change nothing here.
                FAIL_ON_WARNINGS => {
                    value.as_bool().ok_or_else(|| {
                        NativeRefusal::Invalid(format!("{property} must be true or false"))
                    })?;
                }
                MODE => {
                    text(property, value)?;
                }
                PARAMETERS => {
                    value.as_object().ok_or_else(|| {
                        NativeRefusal::Invalid(format!(
                            "{property} must be the extension parameters an import is read with"
                        ))
                    })?;
                }
                // The DEFINITION an api is imported from, and the api a create clones:
                // importing one creates the resources, methods and integrations it declares,
                // which is work the owning service's own call performs and this path does
                // not, so a model asking for one asks for work no handler here performs.
                BODY | BODY_S3_LOCATION | CLONE_FROM => {
                    return Err(super::unsupported(TYPE_NAME, property));
                }
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a property of {TYPE_NAME}"
                    )));
                }
            }
        }
        if desired.name.is_empty() {
            return Err(NativeRefusal::Invalid(format!(
                "{NAME} is a property of {TYPE_NAME} an api cannot be created without"
            )));
        }
        Ok(desired)
    }
}

/// The media types `value` carries, in the owning store's own order, or why they are not the
/// list that property takes.
fn media_types(property: &str, value: &Value) -> Result<Vec<String>, NativeRefusal> {
    let entries = value.as_array().ok_or_else(|| {
        NativeRefusal::Invalid(format!("{property} must be a list of media types"))
    })?;
    // Folded by value, so one media type named twice is one media type: the owning service
    // holds a set of them.
    let held: BTreeSet<String> = entries
        .iter()
        .map(|entry| text(property, entry))
        .collect::<Result<_, _>>()?;
    Ok(held.into_iter().collect())
}

/// The resource policy document `value` carries, as the owning service stores one: the JSON
/// text of the document, whether the model states it as text or as the object it is.
fn policy_document(property: &str, value: &Value) -> Result<String, NativeRefusal> {
    match value {
        Value::String(document) => Ok(document.clone()),
        Value::Object(_) => Ok(value.to_string()),
        _ => Err(NativeRefusal::Invalid(format!(
            "{property} must be a resource policy document"
        ))),
    }
}
