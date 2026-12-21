// SPDX-License-Identifier: CC0-1.0

//! What a recording pass OBSERVES in Amazon API Gateway's version 2 control plane: the HTTP
//! and WebSocket APIs this account holds in the Region the recorder records, and the stages
//! deployed on each of them.
//!
//! Read through API Gateway's own API over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), exactly as the Amazon S3, Amazon
//! SQS, Amazon EC2, IAM, Amazon Lightsail and ACM observations beside it are
//! (`super::recording`, `super::observed_ec2`, `super::observed_acm`): this crate names no
//! other service crate, and a member API Gateway does not report is not recorded at all
//! rather than recorded as something else.
//!
//! An API is identified by the id API Gateway minted for it (`Api$apiId`), which is what its
//! own reads take it by. A STAGE has no id of its own — `Stage` reports only `stageName`, and
//! a stage name is unique within one API rather than within the account — so what identifies
//! a recorded stage is the ARN API Gateway addresses it by
//! ([`apigatewayv2_stage_arn`], the resource path `GetStage` takes: `/v2/apis/{ApiId}/stages/
//! {StageName}`), and the stage name is what the configuration item carries as its
//! `resourceName`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use super::recording::{instant, named};
use super::DiscoveredResourceEntry;

/// The resource type Config records an API Gateway v2 API under, a
/// `com.amazonaws.configservice#ResourceType` value.
pub const APIGATEWAYV2_API_RESOURCE_TYPE: &str = "AWS::ApiGatewayV2::Api";

/// The resource type Config records an API Gateway v2 stage under, a
/// `com.amazonaws.configservice#ResourceType` value.
pub const APIGATEWAYV2_STAGE_RESOURCE_TYPE: &str = "AWS::ApiGatewayV2::Stage";

/// The member of a recorded stage's configuration document that carries the route settings
/// the stage applies to every route it has no per-route settings for
/// (`Stage$defaultRouteSettings`), and the member of THOSE settings that says whether
/// detailed metrics are collected (`RouteSettings$detailedMetricsEnabled`).
///
/// Stated here, beside the write that renders them, so the observation and the managed-rule
/// check that reads them cannot disagree about which members carry them.
pub const STAGE_DEFAULT_ROUTE_SETTINGS: &str = "defaultRouteSettings";
/// See [`STAGE_DEFAULT_ROUTE_SETTINGS`].
pub const ROUTE_DETAILED_METRICS_ENABLED: &str = "detailedMetricsEnabled";

/// How many pages of ONE API Gateway listing a pass reads before it stops asking for more.
///
/// A HOST bound, like the one on the pages of queues and of instances a pass reads
/// (`super::recording`, [`super::observed_ec2`]): the inventory a pass writes into is
/// bounded ([`super::DISCOVERED_RESOURCES_KEPT`]), so one pass reads at most the pages that
/// can fill it rather than following a page token without end.
const MAX_APIGATEWAYV2_PAGES: usize = 20;

/// The ARN API Gateway addresses the stage `stage_name` of the API `api_id` by: the
/// `apigateway` namespace, the Region the stage lives in, no account — "an Amazon API
/// Gateway ARN names the Region but no account" ([`super::resource_arn`]) — and the resource
/// path `GetStage` takes without its version prefix.
///
/// This is what identifies the recorded stage, so every read of this emulator's inventory
/// names the same stage by the same string.
#[must_use]
pub fn apigatewayv2_stage_arn(region: &str, api_id: &str, stage_name: &str) -> String {
    format!(
        "arn:{}:apigateway:{region}::/apis/{api_id}/stages/{stage_name}",
        super::resource_arn::ARN_PARTITION
    )
}

/// The configuration items the recorder observes for this Region's API Gateway v2 APIs, or
/// `None` when API Gateway could not be read in full — which is not the same as an account
/// with no API.
///
/// Every member of the recorded configuration document comes from the API Gateway read named
/// on it; nothing else is recorded, because nothing else is observed.
/// `only` NARROWS the observation to the recorded ids it carries, as it does for every other
/// type a recorder observes (`super::recording`): a request about one API speaks about that
/// API and no other.
pub async fn observed_apigatewayv2_apis(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    now: SystemTime,
    only: Option<&BTreeSet<String>>,
) -> Option<Vec<DiscoveredResourceEntry>> {
    let apis = listed_apis(callback, region).await?;

    let mut observed = Vec::new();
    for api in &apis {
        // An API Gateway reported without the id that identifies it is not one a
        // configuration item could be recorded under.
        let Some(api_id) = api.api_id.clone().filter(|api_id| !api_id.is_empty()) else {
            continue;
        };
        // An observation narrowed to named resources speaks about those alone.
        if only.is_some_and(|wanted| !wanted.contains(&api_id)) {
            continue;
        }

        observed.push(DiscoveredResourceEntry {
            resource_type: APIGATEWAYV2_API_RESOURCE_TYPE.to_string(),
            resource_id: api_id,
            // "The name of the API" (`Api$name`), which is the custom name Config
            // identifies it by in its inventory.
            resource_name: named(api.name.as_deref()),
            // `GetApis` reports no ARN for an API, so the item's ARN is the one the
            // recorded type and id derive ([`super::recorded_resource_arn`]) rather than
            // one invented here.
            arn: None,
            deleted_at: None,
            // The schema version of a configuration item Config itself recorded is not one
            // a caller supplied, and this emulator has no catalogue of them, so none is
            // reported rather than an invented one.
            schema_version_id: None,
            configuration: Some(recorded_api_configuration(api).to_string()),
            // API Gateway reports an API's whole configuration through the one listing
            // above, so there is no further block to supplement it with.
            supplementary_configuration: BTreeMap::new(),
            // "A collection of tags associated with the API" (`Api$tags`): the tags a
            // rule's scope can narrow by. A tag reported with no key narrows nothing.
            tags: tag_collection(api.tags.as_ref()),
            first_recorded_at: Some(now),
            last_recorded_at: Some(now),
            // What this pass reads of an API is the API itself: the stages deployed on it
            // are recorded on their own configuration items, so the item records no
            // relationship rather than one nothing observed.
            relationships: Vec::new(),
            // The states this API has already left are kept by the store's own write path,
            // which carries them over from the item this one replaces.
            history: Vec::new(),
        });
    }
    Some(observed)
}

/// The configuration items the recorder observes for the stages of this Region's API Gateway
/// v2 APIs, or `None` when API Gateway could not be read in full — which is not the same as
/// an account with no stage.
///
/// The stages of one account are the stages of each of its APIs, so the observation reads the
/// API listing and then each API's stage listing; a listing it could not read to its end says
/// nothing about what the account holds — every stage past the last page it read would look
/// gone — so it answers an unread observation rather than a complete one.
///
/// Every member of the recorded configuration document comes from the API Gateway read named
/// on it, `defaultRouteSettings` included, which is what a managed rule about a stage's
/// default route reads.
/// `only` NARROWS the observation to the recorded ids it carries, as it does for every other
/// type a recorder observes (`super::recording`).
pub async fn observed_apigatewayv2_stages(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    now: SystemTime,
    only: Option<&BTreeSet<String>>,
) -> Option<Vec<DiscoveredResourceEntry>> {
    let client = apigatewayv2_client(callback, region);
    let apis = listed_apis(callback, region).await?;

    let mut observed = Vec::new();
    for api in &apis {
        let Some(api_id) = api.api_id.clone().filter(|api_id| !api_id.is_empty()) else {
            continue;
        };

        // "Gets the Stages for an API" (`GetStages`), paged by `nextToken`.
        let mut listed: Vec<::aws_sdk_apigatewayv2::types::Stage> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut read_in_full = false;
        for _ in 0..MAX_APIGATEWAYV2_PAGES {
            let page = match client
                .get_stages()
                .api_id(&api_id)
                .set_next_token(next_token.clone())
                .send()
                .await
            {
                Ok(page) => page,
                Err(error) => {
                    ::tracing::warn!(
                        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                        "the configuration recorder could not read the stages of an API \
                         Gateway API"
                    );
                    return None;
                }
            };
            listed.extend(page.items.unwrap_or_default());
            next_token = page.next_token;
            if next_token.is_none() {
                read_in_full = true;
                break;
            }
        }
        if !read_in_full {
            ::tracing::warn!(
                pages = MAX_APIGATEWAYV2_PAGES,
                "the configuration recorder stopped short of the whole stage listing of an \
                 API Gateway API"
            );
            return None;
        }

        for stage in &listed {
            // A stage API Gateway reported without the name that identifies it within its
            // API is not one a configuration item could be recorded under.
            let Some(stage_name) = named(stage.stage_name.as_deref()) else {
                continue;
            };
            let arn = apigatewayv2_stage_arn(region, &api_id, &stage_name);
            // An observation narrowed to named resources speaks about those alone.
            if only.is_some_and(|wanted| !wanted.contains(&arn)) {
                continue;
            }

            observed.push(DiscoveredResourceEntry {
                resource_type: APIGATEWAYV2_STAGE_RESOURCE_TYPE.to_string(),
                resource_id: arn.clone(),
                // "The name of the stage" (`Stage$stageName`), which is the custom name
                // Config identifies it by in its inventory.
                resource_name: Some(stage_name),
                // The ARN API Gateway addresses the stage at, which is the one its own tag
                // operations take it by ([`apigatewayv2_stage_arn`]).
                arn: Some(arn),
                deleted_at: None,
                schema_version_id: None,
                configuration: Some(recorded_stage_configuration(&api_id, stage).to_string()),
                // API Gateway reports a stage's whole configuration through the one listing
                // above, so there is no further block to supplement it with.
                supplementary_configuration: BTreeMap::new(),
                // "The collection of tags. Each tag element is associated with a given
                // resource" (`Stage$tags`).
                tags: tag_collection(stage.tags.as_ref()),
                first_recorded_at: Some(now),
                last_recorded_at: Some(now),
                // What this pass reads of a stage is the stage itself: the API it is
                // deployed on is recorded on that API's own configuration item, so the item
                // records no relationship rather than one nothing observed.
                relationships: Vec::new(),
                history: Vec::new(),
            });
        }
    }
    Some(observed)
}

/// The APIs of this Region as `GetApis` reports them, or `None` when the listing could not
/// be read to its end.
///
/// "Gets a collection of Api resources" (`GetApis`), paged by `nextToken`. A listing a pass
/// could not read in full says nothing about what the account holds — every API past the
/// last page it read would look gone — so it is answered as an unread listing rather than as
/// a complete one. Both observations of this service start from it: an account's APIs are
/// what it records as APIs, and its stages are the stages of those APIs.
async fn listed_apis(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> Option<Vec<::aws_sdk_apigatewayv2::types::Api>> {
    let client = apigatewayv2_client(callback, region);
    let mut listed: Vec<::aws_sdk_apigatewayv2::types::Api> = Vec::new();
    let mut next_token: Option<String> = None;
    for _ in 0..MAX_APIGATEWAYV2_PAGES {
        let page = match client
            .get_apis()
            .set_next_token(next_token.clone())
            .send()
            .await
        {
            Ok(page) => page,
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read this account's API Gateway \
                     APIs"
                );
                return None;
            }
        };
        listed.extend(page.items.unwrap_or_default());
        next_token = page.next_token;
        if next_token.is_none() {
            return Some(listed);
        }
    }
    ::tracing::warn!(
        pages = MAX_APIGATEWAYV2_PAGES,
        "the configuration recorder stopped short of this account's whole API Gateway API \
         listing"
    );
    None
}

/// The configuration document Config records for one API Gateway v2 API: the members
/// `GetApis` reports for it, each keyed as that member is named and named on the member it
/// comes from.
///
/// Rendered from the API alone, so two observations of an unchanged API render the same
/// document.
fn recorded_api_configuration(api: &::aws_sdk_apigatewayv2::types::Api) -> ::serde_json::Value {
    ::serde_json::json!({
        // "The API ID", "the name of the API" and "the API protocol" (`Api$apiId`, `$name`,
        // `$protocolType`).
        "apiId": api.api_id,
        "name": api.name,
        "protocolType": api.protocol_type.as_ref().map(|held| held.as_str()),
        // "The URI of the API" and "the description of the API" (`Api$apiEndpoint`,
        // `$description`).
        "apiEndpoint": api.api_endpoint,
        "description": api.description,
        // "A version identifier for the API" and "the timestamp when the API was created"
        // (`Api$version`, `$createdDate`).
        "version": api.version,
        "createdDate": instant(api.created_date.as_ref()),
        // "The route selection expression for the API" and "an API key selection
        // expression" (`Api$routeSelectionExpression`, `$apiKeySelectionExpression`).
        "routeSelectionExpression": api.route_selection_expression,
        "apiKeySelectionExpression": api.api_key_selection_expression,
        // "Specifies whether an API is managed by API Gateway", "avoid validating models
        // when creating a deployment" and "specifies whether clients can invoke your API by
        // using the default execute-api endpoint" (`Api$apiGatewayManaged`,
        // `$disableSchemaValidation`, `$disableExecuteApiEndpoint`).
        "apiGatewayManaged": api.api_gateway_managed,
        "disableSchemaValidation": api.disable_schema_validation,
        "disableExecuteApiEndpoint": api.disable_execute_api_endpoint,
        // "A CORS configuration" (`Api$corsConfiguration`), as the members of `Cors` report
        // it.
        "corsConfiguration": api.cors_configuration.as_ref().map(|cors| ::serde_json::json!({
            "allowCredentials": cors.allow_credentials,
            "allowHeaders": cors.allow_headers,
            "allowMethods": cors.allow_methods,
            "allowOrigins": cors.allow_origins,
            "exposeHeaders": cors.expose_headers,
            "maxAge": cors.max_age,
        })),
    })
}

/// The configuration document Config records for one API Gateway v2 stage: the members
/// `GetStages` reports for it, each keyed as that member is named and named on the member it
/// comes from, plus the id of the API the stage is deployed on — which is what the stage's
/// own reads address it by and is not a member of `Stage`.
///
/// Rendered from the stage alone, so two observations of an unchanged stage render the same
/// document.
fn recorded_stage_configuration(
    api_id: &str,
    stage: &::aws_sdk_apigatewayv2::types::Stage,
) -> ::serde_json::Value {
    ::serde_json::json!({
        // The API the stage belongs to, which `GetStage` takes the stage by
        // (`GetStageRequest$ApiId`).
        "apiId": api_id,
        // "The name of the stage" and "the description of the stage" (`Stage$stageName`,
        // `$description`).
        "stageName": stage.stage_name,
        "description": stage.description,
        // "Default route settings for the stage" (`Stage$defaultRouteSettings`), as the
        // members of `RouteSettings` report them.
        STAGE_DEFAULT_ROUTE_SETTINGS: recorded_route_settings(stage.default_route_settings.as_ref()),
        // "Route settings for the stage, by routeKey" (`Stage$routeSettings`), each entry as
        // the same members report it. A map renders in the order its keys sort in, so two
        // observations of an unchanged stage render the same document.
        "routeSettings": stage.route_settings.as_ref().map(|settings| settings
            .iter()
            .map(|(route_key, settings)| {
                (route_key.clone(), recorded_route_settings(Some(settings)))
            })
            .collect::<::std::collections::BTreeMap<String, ::serde_json::Value>>()),
        // "Settings for logging access in this stage" (`Stage$accessLogSettings`), as the
        // members of `AccessLogSettings` report them.
        "accessLogSettings": stage.access_log_settings.as_ref().map(|settings| {
            ::serde_json::json!({
                "destinationArn": settings.destination_arn,
                "format": settings.format,
            })
        }),
        // "Specifies whether updates to an API automatically trigger a new deployment",
        // "the identifier of the Deployment that the Stage is associated with" and
        // "describes the status of the last deployment of a stage" (`Stage$autoDeploy`,
        // `$deploymentId`, `$lastDeploymentStatusMessage`).
        "autoDeploy": stage.auto_deploy,
        "deploymentId": stage.deployment_id,
        "lastDeploymentStatusMessage": stage.last_deployment_status_message,
        // "Specifies whether a stage is managed by API Gateway" and "the identifier of a
        // client certificate for a Stage" (`Stage$apiGatewayManaged`,
        // `$clientCertificateId`).
        "apiGatewayManaged": stage.api_gateway_managed,
        "clientCertificateId": stage.client_certificate_id,
        // "A map that defines the stage variables for a stage resource"
        // (`Stage$stageVariables`), rendered in the order its keys sort in for the same
        // reason the route settings are.
        "stageVariables": stage.stage_variables.as_ref().map(|variables| variables
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect::<::std::collections::BTreeMap<String, String>>()),
        // "The timestamp when the stage was created" and "the timestamp when the stage was
        // last updated" (`Stage$createdDate`, `$lastUpdatedDate`).
        "createdDate": instant(stage.created_date.as_ref()),
        "lastUpdatedDate": instant(stage.last_updated_date.as_ref()),
    })
}

/// One collection of route settings as a configuration item records it: the members
/// `RouteSettings` reports, or `Null` for a stage that carries none.
fn recorded_route_settings(
    settings: Option<&::aws_sdk_apigatewayv2::types::RouteSettings>,
) -> ::serde_json::Value {
    let Some(settings) = settings else {
        return ::serde_json::Value::Null;
    };
    ::serde_json::json!({
        // "Specifies whether detailed metrics are enabled"
        // (`RouteSettings$detailedMetricsEnabled`).
        ROUTE_DETAILED_METRICS_ENABLED: settings.detailed_metrics_enabled,
        // "Specifies whether data trace logging is enabled for this route" and "specifies
        // the logging level for this route" (`RouteSettings$dataTraceEnabled`,
        // `$loggingLevel`).
        "dataTraceEnabled": settings.data_trace_enabled,
        "loggingLevel": settings.logging_level.as_ref().map(|level| level.as_str()),
        // "Specifies the throttling burst limit" and "specifies the throttling rate limit"
        // (`RouteSettings$throttlingBurstLimit`, `$throttlingRateLimit`).
        "throttlingBurstLimit": settings.throttling_burst_limit,
        "throttlingRateLimit": settings.throttling_rate_limit,
    })
}

/// A tag collection as a configuration item records it: the tags the owning service reported,
/// less any entry whose key is empty, which narrows nothing.
fn tag_collection(
    tags: Option<&::std::collections::HashMap<String, String>>,
) -> BTreeMap<String, String> {
    tags.map(|tags| {
        tags.iter()
            .filter(|(key, _)| !key.is_empty())
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    })
    .unwrap_or_default()
}

/// An API Gateway v2 client over the in-process callback, built the way this crate's other
/// observation clients are ([`super::observed_ec2`]): the callback's own HTTP client, so the
/// endpoint below is only the address that transport routes on IN PROCESS — no socket is
/// opened and nothing leaves this process — and the callback's credentials, which sign this
/// in-process hop.
///
/// Both API Gateway control planes answer on the one `apigateway` endpoint, and which of them
/// serves a request is the path it takes.
fn apigatewayv2_client(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_apigatewayv2::Client {
    let config = ::aws_sdk_apigatewayv2::Config::builder()
        .behavior_version(::aws_sdk_apigatewayv2::config::BehaviorVersion::latest())
        .region(::aws_sdk_apigatewayv2::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://apigateway.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        // The transport is in-process: nothing to retry, time out or watch for a stalled
        // stream, and each would need a sleep implementation this client is not given.
        .retry_config(::aws_sdk_apigatewayv2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_apigatewayv2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_apigatewayv2::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_apigatewayv2::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_apigatewayv2::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recorded stage is identified by the ARN API Gateway addresses it at, so the same
    /// stage name under two APIs names two resources. The rows differ along the API id, the
    /// stage name and the Region.
    #[test]
    fn a_stage_is_identified_by_the_arn_api_gateway_addresses_it_at() {
        let cases: [(&str, &str, &str, &str, &str); 4] = [
            (
                "a named stage",
                "us-west-2",
                "a1b2c3d4e5",
                "metered",
                "arn:aws:apigateway:us-west-2::/apis/a1b2c3d4e5/stages/metered",
            ),
            (
                "the same stage name under another API",
                "us-west-2",
                "f6g7h8i9j0",
                "metered",
                "arn:aws:apigateway:us-west-2::/apis/f6g7h8i9j0/stages/metered",
            ),
            (
                "the quick-create default stage, whose name carries a dollar sign",
                "us-east-1",
                "a1b2c3d4e5",
                "$default",
                "arn:aws:apigateway:us-east-1::/apis/a1b2c3d4e5/stages/$default",
            ),
            (
                "another Region",
                "eu-central-1",
                "a1b2c3d4e5",
                "unmetered",
                "arn:aws:apigateway:eu-central-1::/apis/a1b2c3d4e5/stages/unmetered",
            ),
        ];

        for (case, region, api_id, stage_name, expected) in cases {
            let minted = apigatewayv2_stage_arn(region, api_id, stage_name);
            assert_eq!(
                minted, expected,
                "case {case:?}: expected {expected}, got {minted}"
            );
        }
    }
}
