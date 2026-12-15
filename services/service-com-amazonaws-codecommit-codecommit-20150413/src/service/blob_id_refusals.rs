// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a request whose BLOB ID member is absent with,
//! worded in one place for both operations that take one.
//!
//! # The rule
//!
//! `BlobIdRequiredException` is the refusal for a blob id member the request did not
//! send, and it says which member only where the operation takes MORE THAN ONE blob id
//! member: that is the one thing a caller cannot work out from the code alone when two
//! members could have earned it ([`crate::state::blob_id_required_message`], where this
//! crate words that code). An operation that takes a SINGLE blob id member states the
//! code with nothing beside it — the code already names the member, so no part of the
//! request is left to report.
//!
//! Nothing else of the request reaches the text either way: not the repository, not the
//! other side of a comparison.
//!
//! A blob id that IS present and does not name a git object is a different refusal
//! and carries a message of its own: `InvalidBlobIdException` naming the rejected
//! value ([`crate::state::invalid_blob_id_message`]), raised by the handler that reads
//! the member, because `ObjectId` carries no modelled constraint and such a value
//! reaches the handler.
//!
//! A member the model marks `@required` never reaches a handler — it is non-`Option`
//! on the generated input shape, so the request is refused while it is being read —
//! which is why this refusal is stated at the request boundary
//! ([`super::EmulatedService::override_refusal`], which this module answers for the
//! blob id members) rather than by either handler.

use smithy_server_runtime::{Refused, Violation, ViolationKind};

/// The members that carry the object name of a blob and that the model marks
/// `@required`: `GetBlob`'s `blobId` and `GetBlobDifferences`'s `afterBlobId`. Every
/// other member of the service that carries an `ObjectId` naming a blob is optional
/// (a comparison's `beforeBlobId`) or belongs to an output, so no request can leave
/// one of those out.
const REQUIRED_BLOB_ID_MEMBERS: &[&str] = &["blobId", "afterBlobId"];

/// The required blob id members whose operation takes MORE THAN ONE blob id member, so
/// the refusal has to say which of them was left out: `GetBlobDifferences` compares the
/// blob named by `beforeBlobId` with the one named by `afterBlobId`
/// (`smithy_query(query="operation",operation="GetBlob,GetBlobDifferences")`), and only
/// the second of that pair is required, so a caller reading the code alone cannot tell
/// which side the service was missing.
///
/// `GetBlob` takes `blobId` and no other member of the kind, so its refusal names
/// nothing: the code is the whole answer.
const NAMED_BLOB_ID_MEMBERS: &[&str] = &["afterBlobId"];

/// The error code the model declares for a blob id a request did not send, which is
/// also the `__type` an SDK maps to its typed exception.
const BLOB_ID_REQUIRED: &str = "BlobIdRequiredException";

/// How this service words `violation` when it is a blob id member the request did not
/// send, or `None` when it is about anything else — in which case the member's own
/// error decides ([`super::refusal_for`]).
pub fn refusal_for(violation: &Violation) -> Option<Refused> {
    let absent_blob_id = matches!(violation.kind, ViolationKind::MissingRequiredMember)
        && REQUIRED_BLOB_ID_MEMBERS.contains(&violation.path.as_str());
    absent_blob_id.then(|| Refused {
        code: BLOB_ID_REQUIRED.to_string(),
        // The refusal of a single-member operation says nothing beside the code, which
        // is the empty text here: a refusal worded at the request boundary is rendered
        // with a message member whatever this chooses, so the nearest answer to a code
        // on its own is a code with no text under it.
        message: if NAMED_BLOB_ID_MEMBERS.contains(&violation.path.as_str()) {
            crate::state::blob_id_required_message(&violation.path)
        } else {
            String::new()
        },
    })
}
