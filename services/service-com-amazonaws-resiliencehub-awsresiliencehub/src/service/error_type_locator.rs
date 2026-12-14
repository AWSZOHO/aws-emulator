// SPDX-License-Identifier: CC0-1.0

//! WHERE a failure of this service names its error SHAPE: in the `x-amzn-errortype` response
//! header a REST client resolves it from, and in the body's [`SHAPE_DISCRIMINATOR`] member
//! beside the error shape's own modelled members.
//!
//! What that body carries, and why both places, is [`super::rest_json_error_body`]'s.
//!
//! This module only NAMES the two places, so a suite asserting either reads them from the one
//! place in the tree that owns both ([`::service_common::error_type_locator`]) rather than
//! from a literal of its own.

/// The header a REST-JSON client resolves a failure's error shape from.
pub use ::service_common::error_type_locator::ERROR_TYPE_HEADER;

/// The member a JSON error envelope names that same shape in, which a failure of this service
/// carries as well as the header.
pub use ::service_common::error_type_locator::SHAPE_DISCRIMINATOR;
