// SPDX-License-Identifier: CC0-1.0

//! The ONE rule that decides how a paginated listing answers a `NextToken` it did not
//! issue, and the ONE way the listing SCOPE such a token is minted and verified under is
//! built.
//!
//! Every paginated operation of this service has the same question to answer before it can
//! serve a page: the request carries a `NextToken` this listing never issued, so which error
//! class and which sentence does the refusal carry. What those handlers cannot share is the
//! error ENUM — each operation's generated enum is its own type — so the decision is stated
//! here once and each handler only wraps it in the variant of its own enum. A change to the
//! rule is then made in one place and the answers of the five listings cannot drift apart.
//!
//! * [`page_position`] resolves the member into the position the page resumes after, or the
//!   ONE refusal a token this listing did not issue earns: the modelled
//!   `BadRequestException` (HTTP 400), carrying [`UNISSUED_PAGE_TOKEN_CODE`] and
//!   [`UNISSUED_PAGE_TOKEN_MESSAGE`]. A token is opaque, authenticated under this store's
//!   own key and scoped to the listing that issued it ([`super::decode_page_token`]), so one
//!   this listing never issued is a bad request rather than an empty page or a page position
//!   nobody was offered.
//! * [`listing_scope`] builds the scope a token is minted and verified under: the serving
//!   operation's name, and the ARN the listing is scoped by where it pages the collection of
//!   ONE parent. One function because four of the five listings are scoped by an ARN and all
//!   five mint and verify under the result: a copy that built it differently — another
//!   separator, or the operation name left out — would let a token one listing minted resume
//!   another over the same store's key, which is the very confusion the scope exists to
//!   prevent.
//!
//! Reads only: whichever way it answers, nothing is written.

use ::service_common::page_tokens::PageTokenKey;

/// The `Code` a refusal of a `NextToken` the serving listing did not issue carries, which is
/// what a client branches on: the request names a page this listing never offered, so what is
/// wrong with it is the INPUT.
///
/// One of the values the model's `ErrorCode` enumerates
/// (`smithy_query(query="shape",shape="ErrorCode")`), and the one the modelled
/// `BadRequestException` (HTTP 400) reports a malformed request member under.
pub const UNISSUED_PAGE_TOKEN_CODE: &str = "BadRequest";

/// The sentence a refusal of a `NextToken` the serving listing did not issue carries, on
/// every listing of this service.
pub const UNISSUED_PAGE_TOKEN_MESSAGE: &str = "NextToken is not a token this listing issued";

/// What separates the operation name from the ARN in a listing's scope
/// ([`listing_scope`]) — stated once, because the scope is what keeps the tokens of two
/// listings of one store apart.
const SCOPE_SEPARATOR: char = ':';

/// The modelled `BadRequestException` (HTTP 400) a `NextToken` the serving listing did not
/// issue earns, as the two members it carries.
///
/// The `Code` and the `Message` rather than an error value: each operation's generated error
/// enum is its own type, so the handler that serves the listing wraps these in the
/// bad-request variant of its OWN enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnissuedPageTokenRefusal {
    /// The refusal's `Code` member, which is what a client branches on.
    pub code: &'static str,
    /// The refusal's `Message` member.
    pub message: &'static str,
}

/// THE statement of the rule: how every listing of this service answers a `NextToken` it did
/// not issue.
#[must_use]
pub fn unissued_page_token_refusal() -> UnissuedPageTokenRefusal {
    UnissuedPageTokenRefusal {
        code: UNISSUED_PAGE_TOKEN_CODE,
        message: UNISSUED_PAGE_TOKEN_MESSAGE,
    }
}

/// The scope a listing mints and verifies its page tokens under: the operation serving the
/// listing, plus the ARN it pages the collection OF, for the listings that page one parent's
/// children rather than the account's own collection.
///
/// `scoped_by` is `None` for the account-wide listing, whose scope is the operation name
/// alone: it pages one collection per store, so there is no parent to tell two of its walks
/// apart.
#[must_use]
pub fn listing_scope(operation: &str, scoped_by: Option<&str>) -> String {
    match scoped_by {
        Some(arn) => format!("{operation}{SCOPE_SEPARATOR}{arn}"),
        None => operation.to_string(),
    }
}

/// The position in `scope`'s walk the requested page resumes after — `None` when the request
/// carries no `NextToken` and so asks for the first page — or the ONE refusal a token this
/// listing did not issue earns.
///
/// `token_key` is the store's own page-token key, read under the caller's guard, and `scope`
/// identifies the listing ([`listing_scope`]). Every paginated handler resolves its
/// `NextToken` member through here and only wraps the refusal in the bad-request variant of
/// its own generated error enum, so no listing can answer an unissued token with another
/// class, another `Code` or another sentence than the rest.
pub fn page_position(
    token_key: &PageTokenKey,
    scope: &str,
    next_token: Option<&str>,
) -> Result<Option<usize>, UnissuedPageTokenRefusal> {
    match next_token {
        Some(token) => super::decode_page_token(token_key, scope, token)
            .map(Some)
            .ok_or_else(unissued_page_token_refusal),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests;
