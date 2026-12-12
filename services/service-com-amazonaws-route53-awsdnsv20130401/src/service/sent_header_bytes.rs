// SPDX-License-Identifier: CC0-1.0

//! WHERE this endpoint records what the headers of the request it is serving CARRIED.
//!
//! A SigV4 signature covers the bytes a header arrived with, and the runtime-API copy of a
//! request holds its headers as TEXT, so a value outside UTF-8 is not in that copy at all and
//! reaches this service as no header. The note of what arrived, and the verification that reads
//! it, are the tree's ([`::service_common::sigv4_sent_bytes`], whose module docs carry the rule
//! and everything it declines to judge).
//!
//! What belongs to this endpoint is only WHERE that note is taken:
//! [`super::EmulatedService::can_handle`], the one seam this service is handed the request AS IT
//! ARRIVED. The recorder is named here, beside the other seams of this service's front door, so
//! the call site reads as the front-door step it is.

pub use ::service_common::sigv4_sent_bytes::remember;
