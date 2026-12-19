// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read in the crate that owns
//! what it tests.
//!
//! It read which ConnectCampaignsV2 operation states which instance-scoped 404 sentence,
//! driving only that service's operations and mounting Amazon Connect beside it solely so the
//! fixture could register an instance — a write through the Connect crate's own seam, which
//! the owning crate's test harness makes as well, so the suite needed no second service on
//! the router. The owning crate reads the same mapping over a SUPERSET of this suite's rows:
//!
//! * `instance_refusal_messages.rs` holds the same ten instance-scoped operations to the same
//!   four sentences, over four instance-id forms and five reaches of the two stores (this
//!   suite had three), including the configuration deleted since and the read of it beside
//!   its removal, and pins the TEXT of each sentence;
//! * `instance_onboarding_requires_a_connect_instance.rs` holds the onboarding START to the
//!   instance-id sentence over the same id forms, and that the same call is served once the
//!   account's Connect registry holds the instance.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget: a second
//! suite of one rule is that budget spent twice.
