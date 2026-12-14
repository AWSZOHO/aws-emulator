// SPDX-License-Identifier: CC0-1.0

//! What the BODY of a failure this service answers carries.
//!
//! RULE: a failure of this service names its error SHAPE in BOTH places a JSON failure can
//! name it — the [`super::error_type_locator::ERROR_TYPE_HEADER`] response header a REST
//! client resolves it from, AND the body's
//! [`super::error_type_locator::SHAPE_DISCRIMINATOR`] member, written first, beside the error
//! shape's own modelled members. Both carry the same token: the error shape's NAME, which is
//! what a client matches the class on, with no request- or state-derived part in it.
//!
//! That is what this service's recorded wire carries on a modelled failure, and it is what the
//! framework's shared `restJson1` renderer
//! (`vendor/smithy-schema-server/src/rest_json.rs`'s `serialize_error`) writes, so this crate
//! holds no codec of its own and takes no
//! [`smithy_server_runtime::Service::override_protocol`] seam: the generated definition and
//! the model's own protocol answer every failure, the ones a HANDLER raises and the ones the
//! definition's own renderers write (a request naming no modelled operation, a transport
//! failure detected up front, a refusal the dispatch walk renders before a handler runs).
//!
//! The consequence for THIS model: a 404 carries the discriminator naming
//! `ResourceNotFoundException` plus that shape's `message` and, where the refusal attributes
//! one, its `resourceId` and `resourceType`
//! (`smithy_query(query="shape",shape="ResourceNotFoundException")` declares exactly those
//! three); a 409 carries `ConflictException`'s same three; a 400 carries
//! `ValidationException`'s `message`.
//!
//! WHY it matters: a client that resolves the error class from the body rather than from the
//! header — an older SDK, a parser that falls back to the discriminator, anything that logs,
//! compares or round-trips the raw error document — identifies the exception class by what the
//! body names. A body that names none degrades a typed refusal to an unclassified error, so
//! retry, branch and assertion logic keyed on the error class behaves differently here than
//! against the service.
//!
//! Nothing else about an answer changes: the status, every header including the error-type
//! header, request deserialization and the whole SUCCESS path are the framework renderer's.
