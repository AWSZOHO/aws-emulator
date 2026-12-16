// SPDX-License-Identifier: CC0-1.0

//! The idempotency token this service requires of every call whose input declares it, read
//! off the REQUEST.
//!
//! The rule: a call whose input declares the idempotency-token member (`ClientToken`,
//! `@idempotencyToken`) is served only when the request carries a value in that member. A
//! request that reaches this service stating the member not at all is refused for the
//! parameter — `InvalidInputException` ("A request parameter is missing or not valid."), the
//! error the model declares for every operation of this service, on its own `@httpError` 400 —
//! from the request alone, before anything the request says about a resource is read and
//! without writing anything.
//!
//! The model leaves the member optional and documents it as one "The SDK generates \[…\]
//! automatically when the field is omitted" — that is what a code-generated CLIENT does, and
//! it is why every call made through one carries a token and is served. The requirement is
//! about the value PRESENT ON THE WIRE, so a raw caller, a hand-rolled signer or a client path
//! that fills nothing in is the request this refuses; a request stating a value the member
//! cannot carry — outside its `@length` 1..64 or its `@pattern` — is refused for the member's
//! OWN constraints instead, in the constraint envelope every other bad value is stated in
//! ([`super::validation`]), which is read first.
//!
//! Which calls the rule reaches is read off each operation's own input: a call whose input
//! declares the member states one through [`StatesClientToken`], and every other call of this
//! service never sees it.

use aws_smithy_runtime_api::http::Request as WireRequest;
use smithy_server_runtime::{Operation, ServerHttpProtocol};

use crate::service::request_input::read_input;

use crate::ops::types::{
    CreateEventBusInput, CreateEventSourceInput, CreateSubscriberInput,
    RotateWebhookCredentialsInput,
};

/// The idempotency token an input of this service carries, for the inputs whose shape the
/// model declares that member on.
///
/// Implemented for those inputs and for no others, so the front door reads the member on
/// exactly the calls the model gives it to.
pub(super) trait StatesClientToken {
    /// The value this request states in that member, or `None` for a request that states it
    /// not at all.
    fn stated_client_token(&self) -> Option<&str>;
}

impl StatesClientToken for CreateEventBusInput {
    fn stated_client_token(&self) -> Option<&str> {
        self.client_token.as_deref()
    }
}

impl StatesClientToken for CreateEventSourceInput {
    fn stated_client_token(&self) -> Option<&str> {
        self.client_token.as_deref()
    }
}

impl StatesClientToken for CreateSubscriberInput {
    fn stated_client_token(&self) -> Option<&str> {
        self.client_token.as_deref()
    }
}

impl StatesClientToken for RotateWebhookCredentialsInput {
    fn stated_client_token(&self) -> Option<&str> {
        self.client_token.as_deref()
    }
}

/// How a request's own token is read off the input of one operation: the reading
/// [`StatesClientToken`] gives that operation's input shape, carried as a plain function so
/// the front door can hold it for an operation whose input declares the member and hold
/// nothing for one whose input does not.
pub(super) type ReadingTheToken<Input> = fn(&Input) -> Option<&str>;

/// Whether `req` states NO token this service can hold a call idempotent on, under the
/// operation `Op` whose input declares the member: `true` only for a request this service
/// READ and that stated no value there.
///
/// The reading of the member is the one every handler of this service reads it with
/// ([`crate::state::idempotency_token_of`]), so the front door and the handlers behind it
/// cannot disagree about which call is idempotent on a token.
///
/// A body the codec cannot read at all, and a request omitting a member the model requires,
/// leave nothing built to read the member off ([`read_input`]): those are refusals the model's
/// own rules already state ([`super::validation`], which runs first), so nothing is claimed
/// about the token for them.
pub(super) fn states_no_token<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &WireRequest,
    read: ReadingTheToken<Op::Input>,
) -> bool {
    let Some(input) = read_input::<Op>(protocol, req) else {
        return false;
    };
    crate::state::idempotency_token_of(read(&input)).is_none()
}
