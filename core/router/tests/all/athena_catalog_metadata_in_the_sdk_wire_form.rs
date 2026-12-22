// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove Athena's CATALOG-METADATA reads — `ListDatabases`, `ListTableMetadata` and
//! `GetTableMetadata` over databases and tables written through the Glue Data Catalog —
//! addressed in the wire form an AWS SDK and the AWS CLI send. The Glue crate is a dependency
//! of the Athena crate (Athena's `AwsDataCatalog` IS that catalog), so both services mount on
//! one engine inside that crate's own test target, where the suite now is, as
//! `services/service-com-amazonaws-athena-amazonathena/tests/all/\
//! catalog_metadata_in_the_sdk_wire_form.rs` — same rule, same rows, same reads.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite the
//! services of one crate's own closure can state end to end belongs in that crate.
