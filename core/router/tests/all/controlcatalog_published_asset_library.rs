// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! The Control Catalog suites that read the PUBLISHED library — the paragraph of a common
//! control, the identity of each library entry, the objective wording, the config-rule
//! records, their designators and their grading, and a control's release record — need the
//! Control Catalog alone, so they live in that service's own test target
//! (`services/service-com-amazonaws-controlcatalog-controlcatalog/tests/all/`), which picks
//! a suite up with nothing to declare. Each one is unchanged there: the same rows, the same
//! router with the service mounted on one engine, and the same assertions off the wire.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
