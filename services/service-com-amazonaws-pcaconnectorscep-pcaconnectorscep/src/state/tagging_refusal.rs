// SPDX-License-Identifier: CC0-1.0

//! The error CHANNEL a tagging operation of this service answers through: its own modelled
//! errors, or one of the resource-tagging layer's refusals.
//!
//! The three tagging operations share ONE route (`/tags/{ResourceArn}`, by method) and are
//! answered by the resource-tagging layer in front of this service rather than by its own
//! resource operations. That layer answers its failures with its OWN error classes, none of
//! which is one this service's resource operations answer:
//!
//! * a `ResourceArn` it cannot PARSE as an ARN — the shared
//!   [`::service_common::tagging_refusal::TAG_BAD_REQUEST`] class
//!   ([`TaggingError::malformed_resource_arn`]);
//! * an ARN it parsed and resolved to no resource — the shared
//!   [`::service_common::tagging_refusal::TAG_NOT_FOUND`] class
//!   ([`TaggingError::not_found`]), answered at the status this service's front door is
//!   recorded answering that class with ([`TAGGING_NOT_FOUND_STATUS`]); and
//! * a write that would leave the resource carrying more tags than one may hold — the same
//!   bad-request CLASS as the first, in this family's own sentence
//!   [`TAG_LIMIT_EXCEEDED_MESSAGE`] ([`TaggingError::tag_limit_exceeded`]). The ceiling
//!   belongs to the tagging layer rather than to this service's input model, so it is that
//!   layer's class a caller branches on and not the `ValidationException` a modelled input
//!   constraint is refused with.
//!
//! The refusals THEMSELVES — their codes, fixed sentences and the
//! `smithy.framework` shapes they are written through — are the shared
//! [`::service_common::tagging_refusal`]: the same layer fronts several services, so two of
//! them must not drift in code or wording, and a family's own sentence over one of
//! those classes is what [`::service_common::tagging_refusal::TaggingRefusal::worded`] is
//! for. What is left here is what a service chooses, because each names something of the
//! service itself: the channel [`TaggingError`], which every tagging operation of this
//! crate uses as its `Error` type, and the status its own front door answers the layer's
//! not-found class with ([`TAGGING_NOT_FOUND_STATUS`]).

use ::aws_smithy_schema::serde::SerializableStruct;
use ::aws_smithy_schema::Schema;
use ::service_common::tagging_refusal::{TaggingRefusal, TAG_BAD_REQUEST};
use ::smithy_server_runtime::OperationError;

use crate::scaffolded::Scaffolded;

/// The sentence the tagging layer refuses a write over the per-resource tag ceiling with:
/// fixed text, naming neither the resource, the keys sent nor the count they would reach.
///
/// The one thing this service adds to the shared classes above, worded over the layer's
/// bad-request class. The number in it is [`crate::state::MAX_TAGS_PER_RESOURCE`] — the
/// ceiling this service enforces — spelled into the sentence, which the assertion below keeps
/// the two agreeing on.
pub const TAG_LIMIT_EXCEEDED_MESSAGE: &str =
    "The resultant tag set must not have more than 50 user tags.";

/// The sentence states the ceiling as a word, so it is held to the constant the handlers
/// enforce: a change to one that is not a change to the other does not compile.
const _: () = assert!(crate::state::MAX_TAGS_PER_RESOURCE == 50);

/// The HTTP status THIS service's tagging front door answers the layer's not-found class
/// with: the 400 of a client error, which is what it is recorded answering a well-formed
/// `ResourceArn` that resolves to no resource of this service with.
///
/// The CODE, the fixed sentence and the shape stay the shared layer's
/// ([`::service_common::tagging_refusal::TAG_NOT_FOUND`]) — they are what a client branches
/// on, and two services fronted by that layer must not differ in them — while the status a
/// family answers a class in is a fact of the family's own front door, exactly as its
/// sentence can be ([`::service_common::tagging_refusal::TaggingRefusal::worded`]).
pub const TAGGING_NOT_FOUND_STATUS: u16 = 400;

/// The error channel of a tagging operation: two channels, not one.
///
/// [`Self::Scaffolded`] is the usual one — the operation's own modelled errors, plus the
/// `ValidationException` a handler needs for a refusal its model cannot express — and
/// [`Self::Tagging`] is the resource-tagging layer's own refusal, which the model declares on
/// no shape. Generic over the operation's modelled error enum, so all three tagging operations
/// share one spelling of the second channel.
#[derive(Debug)]
pub enum TaggingError<E> {
    /// A modelled error, or a refusal the scaffold channel words.
    Scaffolded(Scaffolded<E>),
    /// One of the resource-tagging layer's own refusals, carried at the HTTP status THIS
    /// service's front door answers that class with.
    Tagging(TaggingRefusal, u16),
}

impl<E> TaggingError<E> {
    /// The tagging layer's refusal of an ARN naming no resource of this service, at the
    /// status this service answers it with ([`TAGGING_NOT_FOUND_STATUS`]).
    pub fn not_found() -> Self {
        Self::Tagging(TaggingRefusal::not_found(), TAGGING_NOT_FOUND_STATUS)
    }

    /// The tagging layer's refusal of a `ResourceArn` it could not parse as an ARN, which it
    /// answers before any resource is looked up.
    pub fn malformed_resource_arn() -> Self {
        let refusal = TaggingRefusal::malformed_resource_arn();
        let status = refusal.http_status();
        Self::Tagging(refusal, status)
    }

    /// The tagging layer's refusal of a write whose RESULTANT tag set would be over the
    /// per-resource ceiling, answered from the very map the write would have landed on so the
    /// refused batch leaves nothing behind.
    ///
    /// The layer states an over-limit tag set as a bad request about what was asked for, so
    /// the code, the status and the shape are that shared class's, with this family's own
    /// sentence for this cause.
    pub fn tag_limit_exceeded() -> Self {
        let refusal = TaggingRefusal::worded(&TAG_BAD_REQUEST, TAG_LIMIT_EXCEEDED_MESSAGE);
        let status = refusal.http_status();
        Self::Tagging(refusal, status)
    }
}

impl<E: ::std::fmt::Display> ::std::fmt::Display for TaggingError<E> {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            Self::Scaffolded(error) => write!(f, "{error}"),
            Self::Tagging(error, _) => write!(f, "{error}"),
        }
    }
}

impl<E: ::std::error::Error + 'static> ::std::error::Error for TaggingError<E> {
    fn source(&self) -> Option<&(dyn ::std::error::Error + 'static)> {
        match self {
            Self::Scaffolded(error) => error.source(),
            Self::Tagging(error, _) => error.source(),
        }
    }
}

/// Every method delegates to the channel the active variant belongs to, so the scaffold
/// wrapper keeps rendering exactly as it does for every other operation and only the tagging
/// layer's own variant answers its own code and status.
impl<E: OperationError> OperationError for TaggingError<E> {
    fn as_serializable(&self) -> &dyn SerializableStruct {
        match self {
            Self::Scaffolded(error) => error.as_serializable(),
            Self::Tagging(error, _) => error,
        }
    }

    fn variant_schema(&self) -> &'static Schema {
        match self {
            Self::Scaffolded(error) => error.variant_schema(),
            Self::Tagging(error, _) => error.schema(),
        }
    }

    fn shape_name(&self) -> &'static str {
        match self {
            Self::Scaffolded(error) => error.shape_name(),
            Self::Tagging(error, _) => error.error_code(),
        }
    }

    fn http_status(&self) -> u16 {
        match self {
            Self::Scaffolded(error) => error.http_status(),
            // The status this service's front door answers the class with, which the
            // constructor above chose: the layer's own for every class but its not-found one.
            Self::Tagging(_, status) => *status,
        }
    }

    fn query_error_code(&self) -> Option<&'static str> {
        match self {
            Self::Scaffolded(error) => error.query_error_code(),
            // No `awsQueryError` trait to honour: neither shape is in a model, and this
            // service speaks restJson1 in any case.
            Self::Tagging(..) => None,
        }
    }
}

/// Lets a refusal the scaffold channel words (`Scaffolded::validation`) lift into this
/// channel, so a handler keeps writing `?` and `.into()`.
impl<E> From<Scaffolded<E>> for TaggingError<E> {
    fn from(scaffolded: Scaffolded<E>) -> Self {
        Self::Scaffolded(scaffolded)
    }
}
