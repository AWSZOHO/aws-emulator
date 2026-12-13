// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It needs the Control Catalog alone, so it lives unchanged in that service's own test
//! target (`services/service-com-amazonaws-controlcatalog-controlcatalog/tests/all/`), which
//! picks a suite up with nothing to declare.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
