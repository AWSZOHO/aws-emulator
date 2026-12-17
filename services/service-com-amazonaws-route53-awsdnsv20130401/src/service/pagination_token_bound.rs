// SPDX-License-Identifier: CC0-1.0

//! The length of pagination token the CIDR collection APIs ACCEPT, which is
//! narrower than the length their model declares for the field.
//!
//! `ListCidrBlocks`, `ListCidrCollections` and `ListCidrLocations` are the three
//! listings of this API that page on an opaque `NextToken`, each binding it to the
//! `nexttoken` query parameter and each targeting `PaginationToken`, modelled
//! `@length 0..1024` (`smithy_query(query="operation",operation="ListCidrBlocks,\
//! ListCidrCollections,ListCidrLocations")`). The CIDR collection APIs accept a
//! shorter token than that field bound: a token past [`MAX_TOKEN_LENGTH`] is
//! refused, and the refusal is the parameter-validation clause naming the member
//! and the length it accepts — the same envelope every other bound of this service
//! is stated in, so a paginating client that concatenated or corrupted a token can
//! read which parameter failed and what the limit is.
//!
//! The accepted length is REFERENCE DATA about those APIs, not something the model
//! records — a model carries the field's bound, and this is the bound the service
//! enforces inside it — so it is read off the answers they give, the way the other
//! reference data of this service is (`crate::service::STATED_VALUE_ORDERS`). It is
//! stated for the CIDR collection listings alone: the listings of the other
//! resources of this API page on a token of their own and are held to the bound
//! their model declares.
//!
//! WHY HERE rather than in the three handlers: the framework's constraint walk runs
//! before a handler, so a token inside the modelled field bound but past the accepted
//! length would reach the handler with the request already read, where the clause can
//! no longer be stated in the envelope the boundary states one in. The two bounds are
//! LAYERED, and each answers the tokens it is about: a token past the FIELD bound is
//! refused against that bound by the walk itself, which is the front door's answer,
//! and this seam answers the tokens inside it that the APIs still do not accept.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::LengthTrait;
use aws_smithy_schema_server::{ProtocolError, Violation, ViolationKind};
use smithy_server_runtime::{Refused, Service};

/// The wire error code Route 53 refuses an input it cannot use with — the
/// `InvalidInput` (HTTP 400) every one of these listings declares.
const INVALID_INPUT: &str = "InvalidInput";

/// The query parameter the `NextToken` of each of these listings is bound to
/// (`@httpQuery("nexttoken")`).
const NEXT_TOKEN_QUERY: &str = "nexttoken";

/// The member path a clause about that token is stated at: the member's name in
/// lowerCamel, as the framework's own walk spells one
/// (`aws_smithy_schema_server::constraints::path::member`).
const NEXT_TOKEN_MEMBER: &str = "nextToken";

/// The member of each of these listings' input shapes that carries the token, as the
/// model names it.
const NEXT_TOKEN_MEMBER_NAME: &str = "NextToken";

/// The longest pagination token the CIDR collection APIs accept.
///
/// See the module docs: the field is modelled `@length 0..1024` and the service
/// accepts a token up to this length inside that bound.
pub const MAX_TOKEN_LENGTH: usize = 256;

/// The listings this bound is stated for, by the `@http` route each one's model
/// publishes — read off the model rather than copied into literals, so a route that
/// moves in the model moves here with it.
fn paged_on_a_cidr_token() -> [&'static Schema; 3] {
    [
        crate::ops::types::LIST_CIDR_BLOCKS_INPUT_SCHEMA,
        crate::ops::types::LIST_CIDR_COLLECTIONS_INPUT_SCHEMA,
        crate::ops::types::LIST_CIDR_LOCATIONS_INPUT_SCHEMA,
    ]
}

/// The value `req` carries at the `nexttoken` query parameter, read the way the
/// protocol's own deserializer binds a query member
/// ([`service_common::bound_query_parameter`], the shared reader that owns that
/// grammar), or `None` when the request carries none.
fn submitted_token(req: &RtRequest) -> Option<String> {
    let query = service_common::request_query(req.uri())?;
    service_common::bound_query_parameter(query, NEXT_TOKEN_QUERY)
}

/// The modelled maximum length of the token FIELD of one of these listings, read off
/// that operation's own input schema — the `@length` the generated schema carries for
/// its `NextToken` member — so the layering below is stated against the model rather
/// than against a literal that could drift from it.
fn modelled_field_bound(input_schema: &Schema) -> Option<usize> {
    let member = input_schema
        .members()
        .iter()
        .copied()
        .find(|member| member.member_name() == Some(NEXT_TOKEN_MEMBER_NAME))?;
    let length = member
        .traits()?
        .get(&LengthTrait::TRAIT_ID)?
        .as_any()
        .downcast_ref::<LengthTrait>()?;
    usize::try_from(length.max?).ok()
}

/// The refusal `token` earns from the accepted length, or `None` when it is inside it
/// — or past the modelled `field_bound`, which is the walk's own clause to state.
///
/// The clause is the framework's own rendering of a `@length` maximum
/// ([`Violation::message`], wrapped in the envelope the framework builds), so a token
/// refused here and a value refused by the constraint walk are stated in one voice:
/// only the LIMIT is this module's.
pub fn over_the_accepted_length(token: &str, field_bound: Option<usize>) -> Option<String> {
    let length = token.chars().count();
    if length <= MAX_TOKEN_LENGTH || field_bound.is_some_and(|bound| length > bound) {
        return None;
    }
    aws_smithy_schema_server::envelope(&[Violation {
        path: NEXT_TOKEN_MEMBER.to_string(),
        kind: ViolationKind::MaxLength(i64::try_from(MAX_TOKEN_LENGTH).unwrap_or(i64::MAX)),
        // The whole token the request carried: the clause is the only place the
        // service reports the offending input back.
        value: Some(token.to_string()),
        sensitive: false,
    }])
}

/// The refusal `req` earns from that bound, or `None` when it is not one of these
/// requests — which is every request of every other operation, and every one of
/// these whose token is inside the accepted length (the absent token included).
///
/// Rendered through the service's own refusal renderer, so the document is the
/// `<ErrorResponse>` envelope every other refusal this service answers is rendered
/// in, naming the request it answers.
pub fn refusal(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let addressed = paged_on_a_cidr_token()
        .into_iter()
        .find(|schema| service_common::addresses_modeled_http_route(req, schema))?;
    let message =
        over_the_accepted_length(&submitted_token(req)?, modelled_field_bound(addressed))?;
    // `Invalid` with no violation of its own: the STATUS (400) is the protocol's for
    // an input this service refused, and the code and the clause are this service's,
    // which `chosen` carries.
    Some(svc.definition().refusal_response(
        ProtocolError::Invalid(Vec::new()),
        Some(Refused {
            code: INVALID_INPUT.to_string(),
            message,
        }),
        req,
    ))
}

#[cfg(test)]
mod tests {
    //! The token read off a request and the clause it earns, with the envelope and
    //! the operations it refuses covered end to end by the crate's integration
    //! suite.

    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// A GET request to `uri` with no body.
    fn request(uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method("GET").expect("the method must be valid");
        req.set_uri(uri).expect("the uri must be valid");
        req
    }

    /// A token of `length` ASCII letters.
    fn token_of(length: usize) -> String {
        "A".repeat(length)
    }

    /// A token at the accepted length is accepted; one past it is refused, and the
    /// clause names the member, the whole token and the limit — while a token past the
    /// modelled FIELD bound is left to the walk that states that bound.
    #[test]
    fn only_a_token_past_the_accepted_length_is_refused() {
        // The field bound of these listings, read off the model rather than restated.
        let field_bound = modelled_field_bound(crate::ops::types::LIST_CIDR_BLOCKS_INPUT_SCHEMA);
        assert!(
            field_bound.is_some_and(|bound| bound > MAX_TOKEN_LENGTH),
            "the modelled field bound must be readable and wider than the accepted length, \
             got {field_bound:?}"
        );
        let bound = field_bound.unwrap_or_default();
        for accepted in [0, 1, MAX_TOKEN_LENGTH - 1, MAX_TOKEN_LENGTH] {
            let token = token_of(accepted);
            assert_eq!(
                over_the_accepted_length(&token, field_bound),
                None,
                "case {accepted} characters: a token inside the accepted length must be accepted"
            );
        }
        for refused in [MAX_TOKEN_LENGTH + 1, MAX_TOKEN_LENGTH + 64, bound] {
            let token = token_of(refused);
            let clause = over_the_accepted_length(&token, field_bound).unwrap_or_else(|| {
                panic!("case {refused} characters: a token past the accepted length must be refused")
            });
            assert_eq!(
                clause,
                format!(
                    "1 validation error detected: Value '{token}' at '{NEXT_TOKEN_MEMBER}' failed \
                     to satisfy constraint: Member must have length less than or equal to \
                     {MAX_TOKEN_LENGTH}"
                ),
                "case {refused} characters: expected the clause naming the member, the whole \
                 token and the limit, got {clause:?}"
            );
        }
        for past_the_field in [bound + 1, bound + 1024] {
            let token = token_of(past_the_field);
            assert_eq!(
                over_the_accepted_length(&token, field_bound),
                None,
                "case {past_the_field} characters: a token past the modelled field bound is the \
                 walk's own to refuse"
            );
        }
    }

    /// The token is read off the `nexttoken` parameter wherever it sits in the query
    /// and however it was encoded; a request carrying another parameter carries no
    /// token.
    #[test]
    fn the_token_is_the_nexttoken_parameter_of_the_request() {
        // (case, the request's URI, the token it carries)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the only parameter",
                "/2013-04-01/cidrcollection?nexttoken=abc",
                Some("abc"),
            ),
            (
                "a parameter after another",
                "/2013-04-01/cidrcollection?maxresults=7&nexttoken=abc",
                Some("abc"),
            ),
            (
                "a percent-encoded value",
                "/2013-04-01/cidrcollection?nexttoken=a%20b%7Cc",
                Some("a b|c"),
            ),
            ("no query at all", "/2013-04-01/cidrcollection", None),
            (
                "another parameter only",
                "/2013-04-01/cidrcollection?maxresults=7",
                None,
            ),
        ];
        for (case, uri, expected) in rows {
            let read = submitted_token(&request(uri));
            assert_eq!(
                read.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
