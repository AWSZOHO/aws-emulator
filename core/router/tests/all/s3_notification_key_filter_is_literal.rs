// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays beside the other
//! suites only because an empty module compiles to nothing and this fixer's tool set can write
//! a file but not remove one. The next change to touch this directory should delete it.
//!
//! The rule it used to carry — an object event is published to a configured Lambda destination
//! only when the object's key passes EVERY key-name `FilterRule` the configuration carries, each
//! compared literally, so a key differing from a rule's value only in case, or carrying it
//! anywhere but at the start (or the end), is not published at all — is already spanned row for
//! row by the Amazon S3 crate's own `notification_lambda_handler_run.rs` table (both rules
//! admitting, a key nested deep under the prefix, the suffix in another case, the suffix in mixed
//! case, another suffix entirely, the prefix in another case, another prefix, no prefix at all,
//! and a key failing both rules), with the value-inside-the-key dimension in that crate's
//! `notification_suffix_rule_case_symmetry.rs`. What this file added beside that was the same
//! table on the ASSEMBLED router with a CloudFormation-provisioned function, which
//! `s3_notification_delivers_once_per_object_write.rs` and
//! `s3_notification_converts_csv_into_a_workbook.rs` beside it both still carry — each deploying
//! its estate with one `CreateStack` and each spanning a key that differs from an admitted one
//! only in case. Keeping a third copy of the table cost this test target — the one binary that
//! links every service crate — more than the coverage it added.
