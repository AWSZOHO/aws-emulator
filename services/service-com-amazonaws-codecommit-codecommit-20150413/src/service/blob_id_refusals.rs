// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a request whose BLOB ID member is absent with:
//! `BlobIdRequiredException`, naming the member the request left out.
//!
//! # The rule
//!
//! `BlobIdRequiredException` is the refusal for a blob id member the request did not
//! send, worded by the one rule every refusal this service earns from an absent
//! `@required` member shares ([`crate::state::absent_required_member_message`]): the
//! member as the request carries it on the wire, then that it is required. One request
//! may carry TWO blob ids (`GetBlobDifferences` takes a before and an after side), so
//! naming the absent one is how a caller learns which side it left out.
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

super::absent_required_member::absent_member_refusal!(BlobIdRequiredException {
    members: REQUIRED_BLOB_ID_MEMBERS,
    message: crate::state::absent_required_member_message,
    operations: [
        get_blob::GetBlob / GetBlobErrorModeled,
        get_blob_differences::GetBlobDifferences / GetBlobDifferencesErrorModeled,
    ],
});
