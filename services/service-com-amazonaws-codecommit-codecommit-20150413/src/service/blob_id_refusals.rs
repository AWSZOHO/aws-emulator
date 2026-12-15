// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a request whose BLOB ID member is absent with:
//! `BlobIdRequiredException`, the error code and the status alone, carrying no
//! `message` member at all.
//!
//! # The rule
//!
//! `BlobIdRequiredException` is the refusal for a blob id member the request did not
//! send, and the service answers it with the code and the status and nothing else — no
//! `message` member is serialized for it, so a client can tell a refusal the service
//! associated no message with from one it did
//! ([`crate::state::BLOB_ID_REQUIRED_MESSAGE`], where this crate words that code). An
//! error shape's DOCUMENTATION sentence is not a wire message: it states the refusal
//! for a reader of the model, while the member is "any message associated with the
//! exception", which this refusal associates none with. Nothing of the request reaches
//! the wire either: the refusal is earned by the ABSENCE of a member, and a caller
//! reading a comparison's refusal learns which side it left out from the request it
//! sent, not from the service — an empty `message` member would still be a member,
//! which is what the recorded body does not carry.
//!
//! A blob id that IS present and does not name a git object is a different refusal
//! and carries a message of its own: `InvalidBlobIdException` naming the rejected
//! value ([`crate::state::invalid_blob_id_message`]), raised by the handler that reads
//! the member, because `ObjectId` carries no modelled constraint and such a value
//! reaches the handler.
//!
//! This module states WHICH members and WHICH modelled error that class of refusal is;
//! why it is answered before dispatch rather than at the refusal seam, and how, lives
//! once in [`super::absent_required_member`].

/// The members that carry the object name of a blob and that the model marks
/// `@required`: `GetBlob`'s `blobId` and `GetBlobDifferences`'s `afterBlobId`. Every
/// other member of the service that carries an `ObjectId` naming a blob is optional
/// (a comparison's `beforeBlobId`) or belongs to an output, so no request can leave
/// one of those out.
const REQUIRED_BLOB_ID_MEMBERS: &[&str] = &["blobId", "afterBlobId"];

super::absent_required_member::messageless_absence!(BlobIdRequiredException {
    members: REQUIRED_BLOB_ID_MEMBERS,
    message: crate::state::BLOB_ID_REQUIRED_MESSAGE,
    operations: [
        get_blob::GetBlob / GetBlobErrorModeled,
        get_blob_differences::GetBlobDifferences / GetBlobDifferencesErrorModeled,
    ],
});
