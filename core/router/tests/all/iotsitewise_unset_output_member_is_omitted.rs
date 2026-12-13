// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove ONE service — IoT SiteWise — through the shared projection that leaves an unset
//! `@required` string member out of a response, so it needed no second service and had no
//! reason to live in this crate's target, which links every service crate and whose compiled
//! code has to stay inside the link budget. The suite now runs in the owning crate, with
//! nothing about it changed:
//! `services/service-com-amazonaws-iotsitewise-awsiotsitewise/tests/all/unset_output_member_is_omitted.rs`.
//!
//! The `service-common` module that owns the rule is a dependency of that crate, so both
//! sides of the invariant are still observed together there.
//!
//! The file is left without items because `tests/all/` is declared by `automod`: a suite is
//! picked up by being a file in this directory.
