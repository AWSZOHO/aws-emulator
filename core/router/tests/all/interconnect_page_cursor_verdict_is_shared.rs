// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove the one page-cursor judgement of the Interconnect service through that
//! service's three paginated listings, and every call it made was answered by the
//! Interconnect service beside the one owning the account's Direct Connect gateways — the
//! pair the owning crate's own integration target already mounts on one engine. The suite
//! now lives there, as
//! `services/service-com-amazonaws-interconnect-interconnect/tests/all/page_cursor_verdict_is_shared.rs`,
//! with every row and assertion unchanged; nothing of it was dropped.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
