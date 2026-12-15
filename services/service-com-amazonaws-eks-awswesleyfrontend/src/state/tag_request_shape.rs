// SPDX-License-Identifier: CC0-1.0

//! The faults in a TAG request's own SHAPE, and the sentences the tagging front end
//! states them in.
//!
//! A tag request's shape is decided by the request alone — the map it carries, not the
//! resource it names — so such a fault is answered before the `resourceArn` is resolved
//! (`crate::service::tag_contract`), in the one 400 the two tag operations declare
//! (`BadRequestException`).

/// The sentence a tag request earns when the map of tags it would add carries no entry
/// at all.
///
/// FIXED TEXT in its entirety: `TagResource$tags` is `@required` and `TagMap` is
/// `@length {min: 1, max: 50}`, so a map with no entry asks for nothing to be assigned
/// — a fault in the request's own shape, which the tagging front end states by naming
/// the member and the rule rather than as the framework's constrained-leaf report. It
/// echoes nothing the request carried, there being nothing of the map to echo.
pub const EMPTY_TAG_MAP_MESSAGE: &str = "Invalid request input, expected non-empty tags map";
