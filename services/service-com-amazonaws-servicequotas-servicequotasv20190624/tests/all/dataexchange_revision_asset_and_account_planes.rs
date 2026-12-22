// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the rows it held were merged into the sibling suite that already owns
//! this service code's rule.
//!
//! What it held — the `dataexchange` codes whose published facts became citable (the Amazon
//! API Gateway API and Amazon S3 data access asset planes of one revision, the concurrency
//! plane of the jobs that import assets from a signed URL, and the data-set plane of one
//! account) — is driven by `dataexchange_job_and_container_planes.rs`, which already owns
//! `each_code_answers_the_quota_published_under_it` over the same two Regions, the same
//! served-member comparison, the same `QuotaArn` form, the same one-code-per-quota identity
//! and the same `GetAWSDefaultServiceQuota` round trip, and whose class tables now carry the
//! two new per-revision asset kinds beside the containers they are counted in. The
//! job-concurrency class test there reads every row of that class off the served catalog, so
//! the signed-URL plane is asserted by it without a row of its own. Nothing this file
//! asserted is unasserted now, and the crate keeps ONE harness for the rule instead of two.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
