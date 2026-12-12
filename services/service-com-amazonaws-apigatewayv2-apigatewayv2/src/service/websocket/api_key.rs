// SPDX-License-Identifier: CC0-1.0

//! The API KEY a connection request's route REQUIRES of its caller: the value the handshake
//! presents for it, the records that say whether that value admits the call, and the refusal
//! a handshake presenting none earns.
//!
//! `Route$ApiKeyRequired` "specifies whether an API key is required for the route", and the
//! value that carries the key is the one the api's `ApiKeySelectionExpression` selects — "an
//! API key selection expression. Supported only for WebSocket APIs"
//! (`smithy_query(query="doc", shape="Api", member="ApiKeySelectionExpression")`), whose
//! default is [`crate::state::DEFAULT_API_KEY_SELECTION_EXPRESSION`]. So a route that
//! requires a key is served only to a caller whose handshake presents one the records ADMIT,
//! and the refusal is the `execute-api` endpoint's own `403` `{"message":"Forbidden"}`,
//! answered with nothing of the route reached: the authorization of a route is applied
//! before anything that route fronts ([`super::connect_authorization`]), and so is the key
//! that route requires.
//!
//! WHICH keys admit the call is not this service's record: an `ApiKey`, a `UsagePlan` and the
//! `UsagePlanKey` that maps one into the other belong to the API Gateway control plane that
//! owns them (`apigateway:CreateApiKey`, `CreateUsagePlan`, `CreateUsagePlanKey`), and a
//! usage plan is "used to specify who can access associated API stages", its `apiStages`
//! naming the api and stage its keys are admitted at. Those records are therefore READ out of
//! that service's own store on the shared engine ([`ApiKeyRecords`]), the way
//! [`crate::state::rest_endpoint`] reads the REST APIs the account has — and read AT HANDSHAKE
//! TIME, so a key's current `enabled` state decides each handshake and disabling a key closes
//! the route to it at once. It is the same reading that service's own data plane applies to a
//! key-required REST method, which is where the rule is stated for that plane's methods
//! (`service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke.rs`).
//!
//! WHERE the value comes from is the api's own `ApiKeySelectionExpression`, and it names one of
//! two things:
//!
//! * a value of the REQUEST — the default `$request.header.x-api-key` and the other spellings
//!   this plane reads a selected request value by ([`identity_source_value`]) — which the
//!   handshake itself carries, so the records can be asked about it before anything else of
//!   the route is reached;
//! * a member of what the connection request's AUTHORIZER published
//!   (`$context.authorizer.<member>`, the `usageIdentifierKey` AWS documents a `REQUEST`
//!   authorizer returning among them). Such a value does not exist until that authorizer has
//!   decided, so a route whose api reads one is METERED after it: the key the authorizer named
//!   is what the records are asked about ([`RequiredKey::metered_by`]), and a handshake whose
//!   authorizer named a key nothing admits is refused with nothing of the `$connect`
//!   integration reached.
//!
//! A ROUTE THAT REQUIRES A KEY IS CLOSED WHILE NOTHING CAN ADMIT ONE. Only a stored, enabled,
//! associated key admits such a call, so a handshake presenting no value, and one made where
//! this emulator carries no store of the account's api keys at all — where no key exists, so
//! none can admit anybody — are both refused. The leniency this crate shows elsewhere for a
//! question another store could not be asked ([`crate::state::rest_endpoint`], where a missing
//! store means the account's REST APIs are unknown rather than absent) is not available to a
//! gate: admitting a caller because the records could not be consulted is the very upgrade
//! this module exists to withhold.
//!
//! Nothing here writes: a handshake leaves every record of every store as it found it, and
//! the metering a usage plan applies to the calls it admits is the owner's own.

use ::service_com_amazonaws_apigateway_backplanecontrolservice::state as key_owner;

use super::super::data_plane::{
    identity_source_value, query_parameters, FORBIDDEN_MESSAGE, FORBIDDEN_STATUS,
};
use super::dispatch::CONNECT_ROUTE_KEY;
use super::HandshakeRefusal;
use crate::service::invoke::request_authorizer;
use crate::state::DeployedConfiguration;

/// The store the account's API KEYS and USAGE PLANS live in, or nothing on an engine that
/// carries none.
///
/// Held as the store rather than as the engine because the api's own socket reaches this from
/// a connection the core owns, where there is no handler and no engine reference at all — the
/// same reason the socket holds the stores a presented credential is resolved in
/// ([`super::transport`]).
#[derive(Clone, Default)]
pub(crate) struct ApiKeyRecords(
    Option<::engine::ServiceState<key_owner::ComAmazonawsApigatewayBackplanecontrolserviceState>>,
);

impl ApiKeyRecords {
    /// The records as the shared engine carries them.
    pub(crate) fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Self {
        Self(key_owner::service_state(engine))
    }

    /// Whether the records ADMIT `presented` at `stage_name` of `api_id`, or `None` when this
    /// emulator carries no store of the account's api keys at all — where no stored key exists
    /// for any value to resolve to (see the module docs for what the gate then answers).
    ///
    /// A key admits the call when it is ENABLED and the records ASSOCIATE it with this api
    /// stage, in either of the two spellings of that association: a `UsagePlanKey` mapping it
    /// into a usage plan whose `apiStages` name the pair, and the key's own `stageKeys`
    /// ("DEPRECATED FOR USAGE PLANS - Specifies stages associated with the API key",
    /// `CreateApiKey$stageKeys`), which is still an association. A value no stored key
    /// carries, a DISABLED key and a key associated with some other api stage each admit
    /// nothing.
    fn admit(&self, presented: &str, api_id: &str, stage_name: &str) -> Option<bool> {
        let owner = self.0.as_ref()?;
        let records = owner.lock();
        let stage_key = format!("{api_id}/{stage_name}");
        Some(
            records
                .api_keys
                .values()
                .filter(|key| key.value == presented && key.enabled)
                .any(|key| {
                    key.stage_keys.iter().any(|named| named == &stage_key)
                        || records.usage_plans.values().any(|plan| {
                            plan.keys.contains_key(&key.id)
                                && plan.api_stages.iter().any(|api_stage| {
                                    api_stage.api_id.as_deref() == Some(api_id)
                                        && api_stage.stage.as_deref() == Some(stage_name)
                                })
                        })
                }),
        )
    }
}

/// What the route serving the connection request requires: the api key VALUE the handshake
/// presented for it, `None` for a handshake presenting none.
///
/// Read off the request under the same lock the route was, and owned from then on, so the
/// records of the service that owns api keys are asked after this service's own store lock is
/// released ([`refusal`]).
#[derive(Clone)]
pub(crate) struct RequiredKey {
    presented: Option<String>,
    /// The member of the connection request's AUTHORIZER the api's own
    /// `ApiKeySelectionExpression` reads the key off, for an api whose expression names one
    /// ([`authorizer_published_member`]) — and `None` for one that names a value of the
    /// request, which the handshake carries itself.
    ///
    /// A value the authorizer publishes does not exist until it has decided, so the
    /// requirement of such an api carries the member until then and the key is filled in
    /// afterwards ([`RequiredKey::metered_by`]).
    from_the_authorizer: Option<String>,
}

impl ::std::fmt::Debug for RequiredKey {
    /// WHETHER a value was presented, never the value: what the handshake presents is its
    /// caller's own credential, so it is kept out of every rendering of this value — a derived
    /// `Debug` reaching a log line is how such a value ends up on disk.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("RequiredKey")
            .field("presented", &self.presented.is_some())
            .field("from_the_authorizer", &self.from_the_authorizer)
            .finish()
    }
}

impl RequiredKey {
    /// Whether the value that carries the key is one the connection request's AUTHORIZER
    /// publishes, so the records cannot be asked about it until that authorizer has decided.
    pub(crate) fn awaits_the_authorizer(&self) -> bool {
        self.from_the_authorizer.is_some()
    }

    /// This requirement with the value the AUTHORIZER published for it filled in: the member
    /// of its `context` object the api's expression names, and — for the member AWS documents
    /// an authorizer returning for metering — the key the answer itself named
    /// ([`request_authorizer::USAGE_IDENTIFIER_KEY_MEMBER`], which is a member of the answer
    /// rather than of the context it publishes).
    ///
    /// A requirement whose key comes from the REQUEST is unchanged: it was read off the
    /// handshake already. One whose authorizer published nothing for the member presents no
    /// key, and the route that requires one is closed to it — the same answer as a handshake
    /// that presented nothing.
    pub(crate) fn metered_by(&self, decided: Option<&request_authorizer::Decided>) -> Self {
        let Some(member) = self.from_the_authorizer.as_deref() else {
            return self.clone();
        };
        let published = decided
            .and_then(|decided| decided.context.as_ref())
            .and_then(|context| context.get(member))
            .and_then(published_value)
            .or_else(|| {
                (member == request_authorizer::USAGE_IDENTIFIER_KEY_MEMBER)
                    .then(|| {
                        decided.and_then(|decided| decided.usage_identifier_key.clone())
                    })
                    .flatten()
            });
        Self {
            presented: published,
            from_the_authorizer: self.from_the_authorizer.clone(),
        }
    }
}

/// The value one member of an authorizer's published context carries, as the text an api key
/// is resolved by: a string as written, any other scalar as it renders, and nothing for a
/// member published as null (which publishes no value at all).
fn published_value(value: &::serde_json::Value) -> Option<String> {
    match value {
        ::serde_json::Value::Null => None,
        ::serde_json::Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

/// The member of the connection request's AUTHORIZER an `ApiKeySelectionExpression` reads the
/// key off, or `None` for an expression that names a value of the request instead.
///
/// The namespace is read case-insensitively, the way every other reader of a selection
/// expression in this service reads one, while the MEMBER is kept exactly as written: it names
/// a member of a JSON object the function published, and those are case-sensitive.
fn authorizer_published_member(expression: &str) -> Option<&str> {
    let expression = expression.trim();
    let head = expression.get(..AUTHORIZER_MEMBER_PREFIX.len())?;
    if !head.eq_ignore_ascii_case(AUTHORIZER_MEMBER_PREFIX) {
        return None;
    }
    expression
        .get(AUTHORIZER_MEMBER_PREFIX.len()..)
        .map(str::trim)
        .filter(|member| !member.is_empty())
}

/// The prefix an `ApiKeySelectionExpression` that reads the AUTHORIZER is written with:
/// `$context.authorizer.<member>`, the spelling AWS documents for metering a WebSocket
/// connect under the key its authorizer returned.
const AUTHORIZER_MEMBER_PREFIX: &str = "$context.authorizer.";

/// `Some(RequiredKey)` when the route that serves the connection request REQUIRES an api key,
/// carrying the value `selection_expression` selects out of this handshake — and `None` for a
/// route that requires none, which is every route that does not say it does
/// (`Route$ApiKeyRequired`).
///
/// The route read is the one the stage's DEPLOYMENT froze, exactly as its authorization is
/// ([`super::connect_authorization`]), so a stage pinned to an older deployment requires what
/// the route required then; `selection_expression` is the api's CURRENT
/// `ApiKeySelectionExpression`, which is where the api's own configuration lives, and an api
/// that declares none selects by [`crate::state::DEFAULT_API_KEY_SELECTION_EXPRESSION`].
///
/// The expression names one of the two sources the module docs state. A value of the REQUEST
/// is read here, in the spellings this data plane reads a selected value by
/// ([`identity_source_value`]), and an expression that selects nothing out of this handshake
/// presents no key at all; a value the connection request's AUTHORIZER publishes is not read
/// here at all, because it does not exist yet ([`RequiredKey::metered_by`]). The query string
/// is decoded only for a route that requires a key.
pub(crate) fn required<H>(
    selection_expression: &str,
    deployed: &DeployedConfiguration,
    header: H,
    uri: &str,
) -> Option<RequiredKey>
where
    H: Fn(&str) -> Option<String>,
{
    let route = deployed
        .routes
        .values()
        .find(|route| route.route_key == CONNECT_ROUTE_KEY)?;
    if !route.api_key_required {
        return None;
    }
    let expression = match selection_expression.trim() {
        "" => crate::state::DEFAULT_API_KEY_SELECTION_EXPRESSION,
        expression => expression,
    };
    if let Some(member) = authorizer_published_member(expression) {
        return Some(RequiredKey {
            presented: None,
            from_the_authorizer: Some(member.to_string()),
        });
    }
    Some(RequiredKey {
        presented: identity_source_value(expression, header, &query_parameters(uri)),
        from_the_authorizer: None,
    })
}

/// The refusal the api key a connection request's route requires owes this handshake, or
/// `None` when the records admit it.
///
/// `403` `{"message":"Forbidden"}`, the `execute-api` endpoint's own answer for a call it
/// serves nothing for, and answered BEFORE the connection request reaches anything the route
/// fronts: a handshake no key admits establishes no connection and runs no `$connect`
/// integration. Only a stored, enabled, associated key admits the call — a handshake
/// presenting nothing, one presenting a value nothing admits, and one made where there is no
/// store of api keys to admit anybody at all are each refused (see the module docs).
///
/// Call it with this service's own store lock RELEASED: the records are another service's and
/// are locked and released here, ahead of any further lock of this one — the lock order
/// [`crate::state::rest_endpoint`] states.
pub(crate) fn refusal(
    records: &ApiKeyRecords,
    required: &RequiredKey,
    api_id: &str,
    stage_name: &str,
) -> Option<HandshakeRefusal> {
    let refused = || {
        ::tracing::info!(
            %api_id,
            stage = %stage_name,
            presented = required.presented.is_some(),
            "refusing a WebSocket opening handshake: no enabled api key of this api stage \
             admits what its connection request presented"
        );
        Some((FORBIDDEN_STATUS, FORBIDDEN_MESSAGE.into()))
    };
    let Some(presented) = required.presented.as_deref() else {
        // Nothing was presented for the records to be asked about, so the route that requires
        // a key is closed to this caller whatever the records hold.
        return refused();
    };
    match records.admit(presented, api_id, stage_name) {
        Some(true) => None,
        Some(false) => refused(),
        None => {
            // No store of the account's api keys: there is no stored key for this value to be
            // one of, so nothing admits the call. The degraded reading is logged for whoever
            // assembled this emulator, and the caller is refused as every unadmitted caller is.
            ::tracing::warn!(
                %api_id,
                stage = %stage_name,
                "this emulator carries no store of the account's api keys, so no key can admit \
                 a connection request of this key-required route"
            );
            refused()
        }
    }
}

#[cfg(test)]
mod tests {
    //! The pure readings this module owns that a wire case cannot vary cheaply: which route
    //! requires a key, which request value carries it, and which stored key admits it. What a
    //! handshake is ANSWERED with is driven end to end over both addresses of this data plane
    //! in `tests/all/websocket_connect_api_key.rs`.

    use super::*;

    use ::service_com_amazonaws_apigateway_backplanecontrolservice::ops::types::ApiStage;

    use crate::state::Route;

    /// The api and the stage every case below addresses.
    const API_ID: &str = "abc1230000";
    const STAGE: &str = "edge";

    /// The value the key a usage plan maps into that api stage carries.
    const PLANNED_VALUE: &str = "planned-key-value";

    /// A deployed configuration holding one `$connect` route that requires a key as
    /// `api_key_required` says, beside a second route that requires the opposite — so a row
    /// reads the route that serves the CONNECTION REQUEST and no other.
    fn deployed(api_key_required: bool) -> DeployedConfiguration {
        let route = |route_key: &str, api_key_required: bool| Route {
            route_key: route_key.to_string(),
            api_key_required,
            ..Route::default()
        };
        DeployedConfiguration {
            routes: [
                ("r1".to_string(), route(CONNECT_ROUTE_KEY, api_key_required)),
                ("r2".to_string(), route("$default", !api_key_required)),
            ]
            .into_iter()
            .collect(),
            ..DeployedConfiguration::default()
        }
    }

    /// Store one api key of `value` with `enabled`, mapped by a usage plan of its own onto
    /// `stages`, in the records of the service that OWNS api keys.
    fn store_key(
        engine: &::engine::InMemoryEngine,
        id: &str,
        value: &str,
        enabled: bool,
        stages: &[(&str, &str)],
    ) {
        let owner = key_owner::service_state(engine).expect("the api key owner's store");
        let mut records = owner.lock();
        records.api_keys.insert(
            id.to_string(),
            key_owner::ApiKeyEntry {
                id: id.to_string(),
                value: value.to_string(),
                enabled,
                ..key_owner::ApiKeyEntry::default()
            },
        );
        records.usage_plans.insert(
            format!("plan-{id}"),
            key_owner::UsagePlanEntry {
                id: format!("plan-{id}"),
                api_stages: stages
                    .iter()
                    .map(|(api_id, stage)| ApiStage {
                        api_id: Some((*api_id).to_string()),
                        stage: Some((*stage).to_string()),
                        throttle: None,
                    })
                    .collect(),
                keys: [(
                    id.to_string(),
                    key_owner::UsagePlanKeyEntry {
                        key_id: id.to_string(),
                        key_type: key_owner::USAGE_PLAN_KEY_TYPE.to_string(),
                        sequence: 0,
                    },
                )]
                .into_iter()
                .collect(),
                ..key_owner::UsagePlanEntry::default()
            },
        );
    }

    /// The refusal a handshake presenting `header_value` under `x-api-key`, with `uri` as its
    /// target, earns for a route requiring a key as `api_key_required` says — `None` for a
    /// connection request this step admitted.
    fn answered(
        records: &ApiKeyRecords,
        selection_expression: &str,
        api_key_required: bool,
        header_value: Option<&str>,
        uri: &str,
    ) -> Option<(u16, String)> {
        let header = |name: &str| {
            name.eq_ignore_ascii_case("x-api-key")
                .then(|| header_value.map(str::to_string))
                .flatten()
        };
        required(
            selection_expression,
            &deployed(api_key_required),
            header,
            uri,
        )
        .and_then(|required| refusal(records, &required, API_ID, STAGE))
        .map(|(status, message)| (status, message.to_string()))
    }

    /// RULE: a route that requires an api key is served only to a handshake presenting a
    /// value the records resolve to an ENABLED key the account associates with THIS api
    /// stage; a route that requires none asks nothing of the handshake at all.
    #[test]
    fn only_an_enabled_key_of_this_api_stage_admits_a_key_required_connection_request() {
        let engine = ::engine::InMemoryEngine::new();
        store_key(&engine, "planned", PLANNED_VALUE, true, &[(API_ID, STAGE)]);
        store_key(
            &engine,
            "revoked",
            "revoked-key-value",
            false,
            &[(API_ID, STAGE)],
        );
        store_key(
            &engine,
            "elsewhere",
            "other-stage-key-value",
            true,
            &[(API_ID, "other")],
        );
        store_key(
            &engine,
            "another-api",
            "other-api-key-value",
            true,
            &[("zzz9990000", STAGE)],
        );
        let records = ApiKeyRecords::of(&engine);

        // The rows span what the rule generalises over: whether the route requires a key at
        // all, and — where it does — what is presented for it (the planned key, a disabled
        // key, an enabled key of another stage and of another api, a value no key carries,
        // an empty value, none at all).
        let cases: &[(&str, bool, Option<&str>, bool)] = &[
            (
                "the key a usage plan maps into this api stage",
                true,
                Some(PLANNED_VALUE),
                true,
            ),
            (
                "that same key disabled",
                true,
                Some("revoked-key-value"),
                false,
            ),
            (
                "an enabled key of ANOTHER stage of this api",
                true,
                Some("other-stage-key-value"),
                false,
            ),
            (
                "an enabled key of another api's stage of the same name",
                true,
                Some("other-api-key-value"),
                false,
            ),
            (
                "a value no stored key carries",
                true,
                Some("a-value-no-key-carries"),
                false,
            ),
            ("the value present but empty", true, Some(""), false),
            ("no value at all", true, None, false),
            (
                "a route requiring no key, presenting none",
                false,
                None,
                true,
            ),
            (
                "a route requiring no key, presenting an unknown value",
                false,
                Some("a-value-no-key-carries"),
                true,
            ),
        ];
        for (case, api_key_required, presented, admitted) in cases {
            let refused = answered(
                &records,
                crate::state::DEFAULT_API_KEY_SELECTION_EXPRESSION,
                *api_key_required,
                *presented,
                &format!("/{STAGE}"),
            );
            if *admitted {
                assert_eq!(
                    refused, None,
                    "case {case:?}: expected the connection request to be admitted, got \
                     {refused:?}"
                );
                continue;
            }
            assert_eq!(
                refused,
                Some((FORBIDDEN_STATUS, FORBIDDEN_MESSAGE.to_string())),
                "case {case:?}: expected the endpoint's own refusal of a call no key admits, \
                 got {refused:?}"
            );
        }
    }

    /// RULE: the value that carries the key is the one the api's own
    /// `ApiKeySelectionExpression` selects, in the request spellings this data plane reads a
    /// selected value by — and an api that declares none selects by the default expression.
    #[test]
    fn the_apis_selection_expression_names_the_value_that_carries_the_key() {
        let engine = ::engine::InMemoryEngine::new();
        store_key(&engine, "planned", PLANNED_VALUE, true, &[(API_ID, STAGE)]);
        let records = ApiKeyRecords::of(&engine);

        // The rows span what the expression generalises over: no expression at all, the
        // documented default written out, another header name, the query-string form, the
        // older `route.request.…` spelling, and an expression naming no request value —
        // against WHERE this handshake carries the planned value (the `x-api-key` header
        // when the row says so, the query string when it carries one).
        let cases: &[(&str, &str, Option<&str>, &str, bool)] = &[
            (
                "an api that declares no expression at all",
                "",
                Some(PLANNED_VALUE),
                "",
                true,
            ),
            (
                "the documented default, written out",
                "$request.header.x-api-key",
                Some(PLANNED_VALUE),
                "",
                true,
            ),
            (
                "the default expression, the value in the query string instead",
                "$request.header.x-api-key",
                None,
                "x-api-key=planned-key-value",
                false,
            ),
            (
                "an expression naming a header this handshake does not carry",
                "$request.header.x-tenant-key",
                Some(PLANNED_VALUE),
                "",
                false,
            ),
            (
                "an expression naming a query-string parameter the handshake carries",
                "$request.querystring.apikey",
                None,
                "apikey=planned-key-value",
                true,
            ),
            (
                "that same parameter in the older spelling",
                "route.request.querystring.apikey",
                None,
                "apikey=planned-key-value",
                true,
            ),
            (
                "an expression naming no request value at all",
                "$context.identity.apiKeyId",
                Some(PLANNED_VALUE),
                "",
                false,
            ),
        ];
        for (case, expression, header_value, query, admitted) in cases {
            let uri = if query.is_empty() {
                format!("/{STAGE}")
            } else {
                format!("/{STAGE}?{query}")
            };
            let refused = answered(&records, expression, true, *header_value, &uri);
            assert_eq!(
                refused.is_none(),
                *admitted,
                "case {case:?}: expected the connection request to be {}, got {refused:?}",
                if *admitted { "admitted" } else { "refused" }
            );
        }
    }

    /// RULE: a route that requires an api key is closed while nothing can admit one — an
    /// emulator carrying no store of the account's api keys holds no key for a presented value
    /// to be, so every connection request of such a route is refused, while a route requiring
    /// no key is untouched by what the records hold.
    #[test]
    fn a_key_required_connection_request_is_refused_where_no_stored_key_can_exist() {
        let records = ApiKeyRecords::default();

        // The rows span what is presented where no key can exist: a value that admits the call
        // against records that hold the key, a value nothing would admit anywhere, and none at
        // all — against the route that requires no key, which asks nothing either way.
        let cases: &[(&str, bool, Option<&str>, bool)] = &[
            (
                "the value a stored key would carry",
                true,
                Some(PLANNED_VALUE),
                false,
            ),
            (
                "a value no key would carry",
                true,
                Some("a-value-no-key-carries"),
                false,
            ),
            ("no value at all", true, None, false),
            (
                "a route requiring no key",
                false,
                Some(PLANNED_VALUE),
                true,
            ),
        ];
        for (case, api_key_required, presented, admitted) in cases {
            let refused = answered(
                &records,
                crate::state::DEFAULT_API_KEY_SELECTION_EXPRESSION,
                *api_key_required,
                *presented,
                &format!("/{STAGE}"),
            );
            if *admitted {
                assert_eq!(
                    refused, None,
                    "case {case:?}: a route requiring no api key asks nothing of the \
                     handshake, got {refused:?}"
                );
                continue;
            }
            assert_eq!(
                refused,
                Some((FORBIDDEN_STATUS, FORBIDDEN_MESSAGE.to_string())),
                "case {case:?}: expected the endpoint's own refusal where no stored key can \
                 admit the call, got {refused:?}"
            );
        }
    }

    /// RULE: an `ApiKeySelectionExpression` that names a member of what the connection
    /// request's AUTHORIZER published reads the key off that authorizer's answer, not off the
    /// handshake — so the requirement waits for it, and the key it names has to resolve to an
    /// enabled api key of this api stage exactly as a presented one does.
    #[test]
    fn an_expression_naming_the_authorizer_meters_the_connect_under_what_it_published() {
        let engine = ::engine::InMemoryEngine::new();
        store_key(&engine, "planned", PLANNED_VALUE, true, &[(API_ID, STAGE)]);
        let records = ApiKeyRecords::of(&engine);

        // The rows span the EXPRESSION: the member AWS documents an authorizer returning for
        // metering, another member of the context it publishes, and the request forms — which
        // are read off the handshake and so do not wait for the authorizer.
        let waits: &[(&str, &str, bool)] = &[
            (
                "the usage identifier key the answer names",
                "$context.authorizer.usageIdentifierKey",
                true,
            ),
            (
                "another member of the published context",
                "$context.authorizer.tenantKey",
                true,
            ),
            (
                "the namespace written in another case",
                "$Context.Authorizer.usageIdentifierKey",
                true,
            ),
            (
                "the documented default, a value of the request",
                crate::state::DEFAULT_API_KEY_SELECTION_EXPRESSION,
                false,
            ),
            (
                "a query-string parameter of the request",
                "$request.querystring.apikey",
                false,
            ),
            (
                "the authorizer namespace naming no member at all",
                "$context.authorizer.",
                false,
            ),
        ];
        for (case, expression, awaits) in waits {
            let required = required(expression, &deployed(true), |_| None, &format!("/{STAGE}"))
                .expect("the route requires a key");
            assert_eq!(
                required.awaits_the_authorizer(),
                *awaits,
                "case {case:?}: expected awaits_the_authorizer {awaits}, got {required:?}"
            );
        }

        /// One decision of an authorizer: the context it published and the key its answer
        /// named for metering.
        fn decided(
            context: Option<::serde_json::Value>,
            usage_identifier_key: Option<&str>,
        ) -> request_authorizer::Decided {
            request_authorizer::Decided {
                context,
                principal_id: None,
                usage_identifier_key: usage_identifier_key.map(str::to_string),
            }
        }

        // The rows span what the authorizer published for the member the expression names: the
        // key its answer named, the same key in the context it published, a key nothing
        // admits, a member published empty, one published as a number (a value, as it
        // renders), one published null, a context naming no such member, and no decision at
        // all (an api with no authorizer, which publishes nothing).
        let planned_number = PLANNED_VALUE.len();
        let cases: &[(&str, &str, Option<request_authorizer::Decided>, bool)] = &[
            (
                "the key the answer named for metering",
                "$context.authorizer.usageIdentifierKey",
                Some(decided(None, Some(PLANNED_VALUE))),
                true,
            ),
            (
                "that same key published in the context",
                "$context.authorizer.usageIdentifierKey",
                Some(decided(
                    Some(::serde_json::json!({ "usageIdentifierKey": PLANNED_VALUE })),
                    None,
                )),
                true,
            ),
            (
                "another member of the context naming the planned key",
                "$context.authorizer.tenantKey",
                Some(decided(
                    Some(::serde_json::json!({ "tenantKey": PLANNED_VALUE })),
                    None,
                )),
                true,
            ),
            (
                "a key no stored api key carries",
                "$context.authorizer.usageIdentifierKey",
                Some(decided(None, Some("a-key-no-plan-maps"))),
                false,
            ),
            (
                "the member published empty",
                "$context.authorizer.usageIdentifierKey",
                Some(decided(
                    Some(::serde_json::json!({ "usageIdentifierKey": "" })),
                    None,
                )),
                false,
            ),
            (
                "the member published as a number, which is a value and not the key",
                "$context.authorizer.usageIdentifierKey",
                Some(decided(
                    Some(::serde_json::json!({ "usageIdentifierKey": planned_number })),
                    None,
                )),
                false,
            ),
            (
                "the member published null, which publishes no value",
                "$context.authorizer.usageIdentifierKey",
                Some(decided(
                    Some(::serde_json::json!({ "usageIdentifierKey": () })),
                    Some(PLANNED_VALUE),
                )),
                true,
            ),
            (
                "a context naming no such member",
                "$context.authorizer.tenantKey",
                Some(decided(Some(::serde_json::json!({ "other": "x" })), None)),
                false,
            ),
            (
                "no decision at all, so nothing was published",
                "$context.authorizer.usageIdentifierKey",
                None,
                false,
            ),
        ];
        for (case, expression, published, admitted) in cases {
            let required = required(expression, &deployed(true), |_| None, &format!("/{STAGE}"))
                .expect("the route requires a key");
            let metered = required.metered_by(published.as_ref());
            let refused = refusal(&records, &metered, API_ID, STAGE)
                .map(|(status, message)| (status, message.to_string()));
            if *admitted {
                assert_eq!(
                    refused, None,
                    "case {case:?}: expected the connection request to be admitted, got \
                     {refused:?}"
                );
                continue;
            }
            assert_eq!(
                refused,
                Some((FORBIDDEN_STATUS, FORBIDDEN_MESSAGE.to_string())),
                "case {case:?}: expected the endpoint's own refusal of a connect no key \
                 admits, got {refused:?}"
            );
        }
    }
}
