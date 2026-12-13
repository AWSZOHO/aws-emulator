// SPDX-License-Identifier: CC0-1.0

//! Retired suite, already covered by the crate that owns the service it drove.
//!
//! It mounted Directory Service ALONE on a fresh engine and drove `EnableRadius`,
//! `DisableRadius` and what `DescribeDirectories` then reports about a directory's RADIUS
//! multi-factor authentication configuration — one service, so nothing it reported needed the
//! assembled router, and the crate's own harness mounts that service the same way. Those
//! rules, over tables of directory types, settings blocks, status convergence and refusal
//! classes, are asserted in
//! `services/service-com-amazonaws-directoryservice-directoryservice-20150416/tests/all/directory_networking_and_settings.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
