// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the suites that already pin every rule it
//! read.
//!
//! It drove a started emulator in a Region that is not the partition's leader one and asserted
//! the rule its sibling
//! [`super::cloudtrail_cognito_identity_trail_delivery_on_a_started_emulator`] asserts: while a
//! trail is logging, a management call is delivered into its bucket under the documented key
//! layout, and a call on the CONTENTS of a resource is delivered only while one of that trail's
//! advanced event selectors admits that record. That suite keeps the rule on the STARTED binary,
//! which is the axis only this test crate reaches.
//!
//! The axes this one added beside it are pinned where the trail's own reader lives, in the
//! CloudTrail crate: `tests/all/trail_delivery_in_the_region_a_trail_is_homed_in.rs` drives a
//! trail homed outside the leader Region, a trail carrying no key prefix, and an advanced event
//! selector narrowed to ONE identity pool's ARN; `tests/all/trail_log_file_delivery_of_data_events.rs`
//! drives the identity flow's data events with a credential. What no test asserts any more is
//! the COMBINATION only this crate reaches — the started binary serving a Region that is not the
//! partition's leader one — and the rule itself is not about the Region: the leader Region is
//! where a partition's GLOBAL services record, which is a fact about those services' events.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
