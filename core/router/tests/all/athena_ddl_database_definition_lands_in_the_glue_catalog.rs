// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove WHAT a Data Catalog record an Athena DDL statement wrote HOLDS, read back through
//! AWS Glue — a database's description, location URI and properties, an external table's
//! columns and storage location, and the not-found refusal that follows the drop. The Glue
//! crate is a dependency of the Athena crate (Athena's `AwsDataCatalog` IS that catalog), so
//! both services mount on one engine inside that crate's own test target, where the suite now
//! is, as `services/service-com-amazonaws-athena-amazonathena/tests/all/\
//! ddl_database_definition_lands_in_the_glue_catalog.rs` — same rule, same rows, same reads.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite the
//! services of one crate's own closure can state end to end belongs in that crate.
