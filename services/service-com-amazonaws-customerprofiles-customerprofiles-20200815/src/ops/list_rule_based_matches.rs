// SPDX-License-Identifier: CC0-1.0

//! @op ListRuleBasedMatches
//!
//! Lists the `MatchId`s of the rule-based match groups a domain's profiles form. The groups
//! are DERIVED from the profiles the domain holds and the rule-based matching it is
//! configured with on every read (`crate::state::match_groups`), so nothing is stored for
//! them and a read changes nothing a later caller sees.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read it through the guard it hands back.
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ListRuleBasedMatches`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json")
//! ```
//!
//! Returns a set of MatchIds that belong to the given domain.
//!
//! ## Input
//!
//! * `DomainName` (name, len 1..64, pattern ^[a-zA-Z0-9_-]+$) **required** — The unique name
//!   of the domain.
//! * `MaxResults` (maxSize100, range 1..100) — The maximum number of MatchIds returned per
//!   page.
//! * `NextToken` (token, len 1..1024) — The pagination token from the previous
//!   ListRuleBasedMatches API call.
//!
//! ## Output
//!
//! * `MatchIds` (MatchIdList) — The list of MatchIds for the given domain.
//! * `NextToken` (token, len 1..1024) — The pagination token from the previous
//!   ListRuleBasedMatches API call.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `BadRequestException` (HTTP 400) — The input you provided is invalid.
//! * `InternalServerException` (HTTP 500) — An internal service error occurred.
//! * `ResourceNotFoundException` (HTTP 404) — The requested resource does not exist, or
//!   access was denied.
//! * `ThrottlingException` (HTTP 429) — You exceeded the maximum number of requests.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListRuleBasedMatchesError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListRuleBasedMatchesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.customerprofiles#ListRuleBasedMatches")]
#[derive(Debug)]
pub enum ListRuleBasedMatchesErrorModeled {
    AccessDeniedException(AccessDeniedException),
    BadRequestException(BadRequestException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_rule_based_matches::ListRuleBasedMatchesError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListRuleBasedMatchesError = crate::scaffolded::Scaffolded<ListRuleBasedMatchesErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListRuleBasedMatchesErrorModeled> for ListRuleBasedMatchesError {
    fn from(modeled: ListRuleBasedMatchesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListRuleBasedMatches` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListRuleBasedMatches<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListRuleBasedMatches<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListRuleBasedMatches<Eng>
{
    type Input = ListRuleBasedMatchesInput;
    type Output = ListRuleBasedMatchesOutput;
    type Error = ListRuleBasedMatchesError;

    const NAME: &'static str = "ListRuleBasedMatches";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_RULE_BASED_MATCHES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_RULE_BASED_MATCHES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // A domain is a regional resource, so its matches are listed in the Region the
        // request was signed for: a domain of this name in another Region is not this
        // request's.
        let region = crate::state::request_region(ctx);
        let state = crate::state::service_state(&*self.engine).ok_or_else(unavailable)?;

        let now = ::std::time::SystemTime::now();
        let store = state.lock();
        let domain = store
            .domain(&region, &input.domain_name)
            .ok_or_else(|| not_found(&input.domain_name))?;
        // A `NextToken` names a position inside this read's own answer, so only a token
        // this store ISSUED resumes one; a value its secret did not mint is refused.
        let resume = match input.next_token.as_deref() {
            Some(token) => {
                Some(crate::state::page_cursor(store.page_tokens, token).ok_or_else(invalid_page)?)
            }
            None => None,
        };

        // Rule-based matching is what forms the matches this lists, so a domain that has
        // not enabled it is refused rather than answered an empty page: there is no
        // rule-based matching process behind the listing to report on.
        if domain
            .rule_based_matching
            .as_ref()
            .and_then(|config| config.enabled)
            != Some(true)
        {
            return Err(bad_request(crate::state::rule_based_matching_not_enabled(
                Self::NAME,
            )));
        }

        // The ids of the domain's rule-based match groups, computed from the profiles it
        // holds and the rules it is configured with, ascending by id so the cursor resumes
        // exactly where the page stopped. A domain whose rule is still being built has no
        // match yet, which is an empty page rather than a refusal.
        let match_ids: ::std::collections::BTreeSet<String> =
            crate::state::match_groups(domain, crate::state::MATCH_TYPE_RULE_BASED, now)
                .into_iter()
                .map(|group| group.match_id)
                .collect();
        let (match_ids, cursor) = crate::state::paginate(
            match_ids
                .into_iter()
                .map(|match_id| (match_id.clone(), match_id)),
            resume.as_deref(),
            input.max_results,
        );
        Ok(ListRuleBasedMatchesOutput {
            match_ids: Some(match_ids),
            next_token: cursor.map(|cursor| crate::state::page_token(store.page_tokens, &cursor)),
        })
    }
}

/// The request named a domain this Region holds no domain of.
///
/// This listing is reached under the domain's PROFILE COLLECTION and names no individual
/// profile, so it belongs to that surface and words the absence in that surface's sentence
/// ([`crate::state::profile_collection_domain_not_found`]) rather than in the one the
/// operations addressing the DOMAIN resource use.
fn not_found(domain_name: &str) -> ListRuleBasedMatchesError {
    ListRuleBasedMatchesErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
        message: Some(crate::state::profile_collection_domain_not_found(
            domain_name,
        )),
    })
    .into()
}

/// The input is invalid — HTTP 400, the error code a client branches on.
fn bad_request(message: String) -> ListRuleBasedMatchesError {
    ListRuleBasedMatchesErrorModeled::BadRequestException(BadRequestException {
        message: Some(message),
    })
    .into()
}

/// The request named a page this read cannot resume: a `NextToken` it did not issue.
///
/// One sentence for the whole pagination argument — the token and the page size together —
/// because that is how the service words it; the page size's own modelled bounds are refused
/// ahead of any handler, so what reaches this is the token.
fn invalid_page() -> ListRuleBasedMatchesError {
    bad_request(format!(
        "{} failed due to the nextToken or the maxResults is invalid",
        <ListRuleBasedMatches<()> as smithy_server_runtime::Operation>::NAME
    ))
}

/// The store is unreachable — a server fault, not a bad request.
fn unavailable() -> ListRuleBasedMatchesError {
    ListRuleBasedMatchesErrorModeled::InternalServerException(crate::state::store_unavailable())
        .into()
}
