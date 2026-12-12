// SPDX-License-Identifier: CC0-1.0

//! The header values the request this service is serving SENT, as the bytes it sent them.
//!
//! A SigV4 signature covers the request AS IT ARRIVED: the canonical request names each
//! header its `SignedHeaders` element lists and states the value that header carried. The
//! ROUTING COPY of a request this service is handed is not that request, in two ways that
//! both fall on headers a signed request signs:
//!
//! * its headers are TEXT, and a header field value is a byte string — "words of \*TEXT MAY
//!   contain characters from character sets other than ISO-8859-1 only when encoded" (RFC
//!   2616, *Message Headers*) — so a `Content-Disposition` naming a file whose name is written
//!   in ISO-8859-1 is in no text copy of the request at all, and reaches this service as no
//!   header;
//! * the `aws-chunked` TRANSFER FRAMING of a streamed write is stripped off that copy before
//!   any operation is reached, which rewrites `content-length` to the payload length, folds
//!   `x-amz-decoded-content-length` away and drops the framing token from
//!   `content-encoding` — three values a streaming SDK write signs, and none of which then
//!   says what the request said.
//!
//! So the one seam this service is handed the request AS IT ARRIVED
//! ([`super::EmulatedService::can_handle`]) records what its headers carried, and the
//! verification this service performs over a signature reads the signed values from here
//! ([`super::sigv4`]) — which is what keeps a correctly signed request from being refused for
//! a byte of one of its own header values, or for the framing of its own body.
//!
//! The NOTE itself is the tree's ([`::service_common::sigv4_sent_bytes`], whose module docs
//! carry the rule it serves): every endpoint whose callers send such a header records the same
//! thing, so it is kept once and named here, where this service's own seams read it. Not
//! state: a request-scoped note, recorded for EVERY request this service is offered the way the
//! framing note and the SigV4 note are ([`super::chunked_upload`], [`super::sigv4`]), so it can
//! never be read as a previous request's.

pub(super) use ::service_common::sigv4_sent_bytes::{
    remember, sent_header_names as names, sent_header_value as value_of,
};
