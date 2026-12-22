// SPDX-License-Identifier: CC0-1.0

//! @op InvokeWebSearch
//!
//! Searches the pages this service's own index holds and answers the ranked list of the ones
//! the request's query names.
//!
//! The order of the call, each step decided before the next one runs:
//!
//! 1. **IAM decides first.** The operation's documentation names the permission it takes and
//!    the resource it takes it on — `bedrock-agentcore:InvokeWebSearch` on
//!    `arn:${Partition}:bedrock-agentcore:${Region}:aws:tool/web-search.v1` — so the
//!    identity-based policies in force on the calling principal are decided against the tool
//!    the REQUEST addresses ([`crate::state::web_search_tool_arn`]) before this service
//!    resolves anything, and a refusal therefore discloses nothing about which tools exist.
//!    The refusal carries the sentence this surface states for every reason IAM withheld the
//!    call ([`crate::state::WEB_SEARCH_NOT_AUTHORIZED`]).
//! 2. **The request's own rules.** What one invocation may SPEND is bounded before anything
//!    proportional to it runs: a `searchQuery` past the `@length` the member declares and a
//!    `domainFilter` list past its own are refused `ValidationException` in the validating
//!    walk's own words, restated here so this crate bounds its work itself
//!    ([`crate::state::refused_search_query`], [`crate::state::refused_domain_filter`]). Then
//!    the two rules the model states that its constraint traits cannot express — a
//!    `userLocation.country` the ISO 3166-1 register assigns to no country, and a
//!    `publishedDateFilter` whose `publishedAfter` is later than its `publishedBefore` — which
//!    the boundary walk passes through to here.
//! 3. **Which tool was addressed.** The Amazon Web Services-managed `web-search.v1` is the
//!    one web search tool this service holds and no operation of either AgentCore plane
//!    creates another, so any other `webSearchId` addresses nothing and earns
//!    `ResourceNotFoundException`.
//! 4. **The search itself**, out of the index in this service's state
//!    ([`crate::state::WebIndex`]), read out of the store and searched with the store
//!    released: the pages the filters admit, ranked by the share of the query each one
//!    carries and cut to `maxResults`, each reported with an extract of its own text around
//!    the match.
//!
//! Nothing is written: a search REPORTS what the index holds, so two identical invocations
//! answer alike and nothing a caller reads changes what the next caller sees.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. The store is
//! reached through [`crate::state::service_state`] and read through the guard it hands back;
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only.
//!
//! ---
//!
//! # Modeled contract for `InvokeWebSearch`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json")
//! ```
//!
//! Searches the web and returns a ranked list of results. Each result includes a text
//! extract from the page. You can filter the results by domain and by publication date. To
//! use this operation, you must have the bedrock-agentcore:InvokeWebSearch permission on
//! the resource arn:${Partition}:bedrock-agentcore:${Region}:aws:tool/web-search.v1.
//!
//! ## Input
//!
//! * `filters` (WebSearchFilters) — The filters to apply to the search results.
//! * `maxResults` (Integer) — The maximum number of results to return. Defaults to 25.
//! * `searchQuery` (String) **required** — The text to search for.
//! * `userLocation` (WebSearchUserLocation) — userLocation may allow for Web Search results
//!   to be refined for that location. This is done by supplying a country. The field is
//!   optional. The value is checked against assigned ISO 3166-1 alpha-2 codes, so unassigned
//!   and user-assigned codes such as UK and XK, empty or whitespace-only values are rejected.
//!   An omitted value is treated as absent. Without location, as a fallback Web Search may
//!   use your query to localize results or default to en_US.
//! * `webSearchId` (WebSearchId, len 1..100, pattern ^[a-z0-9]+([.-][a-z0-9]+)*$)
//!   **required** — The identifier of the web search tool to invoke. The Amazon Web
//!   Services-managed web search tool is web-search.v1.
//!
//! ## Output
//!
//! * `results` (WebSearchResultList) **required** — The search results, in ranked order.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The exception that occurs when you do not have
//!   sufficient permissions to perform an action. Verify that your IAM policy includes the
//!   necessary permissions for the operation you are trying to perform.
//! * `InternalServerException` (HTTP 500) — The exception that occurs when the service
//!   encounters an unexpected internal error. This is a temporary condition that will resolve
//!   itself with retries. We recommend implementing exponential backoff retry logic in your
//!   application.
//! * `ResourceNotFoundException` (HTTP 404) — The exception that occurs when the specified
//!   resource does not exist. This can happen when using an invalid identifier or when trying
//!   to access a resource that has been deleted.
//! * `ServiceUnavailableException` (HTTP 503) — The service can't handle the request right
//!   now. Retry the request. If the response includes retryAfterSeconds, wait that many
//!   seconds before you retry.
//! * `ThrottlingException` (HTTP 429) — The exception that occurs when the request was denied
//!   due to request throttling. This happens when you exceed the allowed request rate for an
//!   operation. Reduce the frequency of requests or implement exponential backoff retry logic
//!   in your application.
//! * `ValidationException` (HTTP 400) — The exception that occurs when the input fails to
//!   satisfy the constraints specified by the service. Check the error message for details
//!   about which input parameter is invalid and correct your request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `InvokeWebSearchError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation.
#[smithy_macros::operation_error("com.amazonaws.bedrockagentcore#InvokeWebSearch")]
#[derive(Debug)]
pub enum InvokeWebSearchErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceUnavailableException(ServiceUnavailableException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::invoke_web_search::InvokeWebSearchError`). The wrapper is kept on an
/// implemented operation because it is also the only place a refusal this operation's model
/// does not declare could be answered from; every refusal below is a MODELED one.
pub type InvokeWebSearchError = crate::scaffolded::Scaffolded<InvokeWebSearchErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so the handler
/// writes `Err(SomeModeledError.into())` rather than naming the wrapper variant.
impl From<InvokeWebSearchErrorModeled> for InvokeWebSearchError {
    fn from(modeled: InvokeWebSearchErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The modelled 400 for a request whose values break a rule the model states but its
/// constraint traits cannot express.
///
/// `reason` is `ValidationExceptionReason`'s `FieldValidationFailed` (source:
/// `smithy_query(query="shape", shape="ValidationExceptionReason")`), which is the
/// member-level failure each case here is, and `fieldList` names the member at fault — the
/// member path a client has to fix, as every other member-level refusal of this service
/// states one.
fn validation(member: &str, message: String) -> InvokeWebSearchError {
    InvokeWebSearchErrorModeled::ValidationException(ValidationException {
        message: message.clone(),
        reason: crate::service::validation::FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: member.to_string(),
            message,
        }]),
    })
    .into()
}

/// The `InvokeWebSearch` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct InvokeWebSearch<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> InvokeWebSearch<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for InvokeWebSearch<Eng>
{
    type Input = InvokeWebSearchInput;
    type Output = InvokeWebSearchOutput;
    type Error = InvokeWebSearchError;

    const NAME: &'static str = "InvokeWebSearch";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::INVOKE_WEB_SEARCH_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::INVOKE_WEB_SEARCH_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // The resource this call addresses, built from the REQUEST alone: the web search tool
        // the `webSearchId` names, in the region the request was signed for.
        let region = crate::state::request_region(ctx.parts());
        let resource = crate::state::web_search_tool_arn(&region, &input.web_search_id);
        // IAM decides BEFORE anything the request named is resolved, so a refused call says
        // nothing about which tools this service holds — and the refusal of this surface
        // states the fact alone ([`crate::state::WEB_SEARCH_NOT_AUTHORIZED`]), which is the
        // sentence a refused invocation of this tool carries.
        crate::state::authorize(&*self.engine, ctx, Self::NAME, &resource).map_err(|_refused| {
            InvokeWebSearchErrorModeled::AccessDeniedException(AccessDeniedException {
                message: Some(crate::state::WEB_SEARCH_NOT_AUTHORIZED.to_string()),
            })
        })?;

        // The rules the model states on the request's own members. The first two bound what
        // this invocation may SPEND before anything proportional to them runs — the query's
        // size and the domains one filter names are both the caller's — and the other two are
        // rules its constraint traits cannot express, so the boundary walk passed them through.
        if let Some(message) = crate::state::refused_search_query(&input.search_query) {
            return Err(validation("searchQuery", message));
        }
        if let Some(message) = crate::state::refused_domain_filter(input.filters.as_ref()) {
            return Err(validation("filters.domainFilter", message));
        }
        if let Some(message) = crate::state::refused_user_location(input.user_location.as_ref()) {
            return Err(validation("userLocation.country", message));
        }
        if let Some(message) = crate::state::refused_published_date_filter(input.filters.as_ref()) {
            return Err(validation(
                "filters.publishedDateFilter.publishedAfter",
                message,
            ));
        }

        // WHICH tool was addressed: the managed one is the only web search tool this service
        // holds, and no call of either AgentCore plane creates another.
        if input.web_search_id != crate::state::WEB_SEARCH_TOOL_ID {
            return Err(InvokeWebSearchErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(crate::state::web_search_tool_not_found(
                        &input.web_search_id,
                    )),
                },
            )
            .into());
        }

        // "The maximum number of results to return. Defaults to 25" — the member declares
        // `@range(min: 1, max: 25)` (source: `smithy_query(query="shape",
        // shape="InvokeWebSearchInput")`), and the answer is held to that maximum here
        // ([`crate::state::MAX_WEB_SEARCH_RESULTS`]) rather than to what a request asks for.
        let max_results = input
            .max_results
            .and_then(|asked| usize::try_from(asked).ok())
            .unwrap_or(crate::state::DEFAULT_WEB_SEARCH_MAX_RESULTS)
            .min(crate::state::MAX_WEB_SEARCH_RESULTS);

        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            InvokeWebSearchErrorModeled::InternalServerException(InternalServerException {
                message: Some("the shared engine does not carry this service's state".to_string()),
            })
        })?;
        // The index is read OUT of the store and the store released before the search runs, so
        // no caller's query is scanned while another caller waits for this service's lock.
        let index = state.lock().web_index.snapshot();
        let results = index.search(&input.search_query, input.filters.as_ref(), max_results);

        Ok(InvokeWebSearchOutput { results })
    }
}
