// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is pinned by the sibling that reads
//! the same edge over the UNTAGGED create and by the owning crate's own tag suites.
//!
//! What it held — `CreateDistributionWithTags` over a private Amazon S3 origin fronted by a
//! legacy origin access identity — is the COMPOSITION of two rules that are each read in full
//! elsewhere. The identity half (an `S3OriginConfig$OriginAccessIdentity` in the documented
//! form served the object when the bucket's own policy grants that identity, by either
//! spelling AWS publishes for it, and answered the origin's own refusal when nothing granted
//! it) is [`super::cloudfront_oai_s3_origin_edge`]'s whole table, over the same bucket, the
//! same spellings and the same key forms. The tagged create's own half — that it runs the
//! create `CreateDistribution` runs and stores exactly the submitted tag set, for a tag set of
//! two, of one and of none — is read by the CloudFront crate's own suites over
//! `CreateDistributionWithTags` and `ListTagsForResource`, which span the tag sets a create may
//! carry rather than one row each. So nothing it asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! second reading of one rule is that budget spent twice.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
