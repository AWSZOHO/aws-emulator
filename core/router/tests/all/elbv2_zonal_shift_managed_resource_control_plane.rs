// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rules the OWNING crates already carry.
//!
//! What it held — the ARC control plane reached through a load balancer its own service had
//! registered: the registration as one of `ListManagedResources`'s items, a practice run
//! configuration written for such a resource and reported by every later read of it, the
//! zonal autoshift status derived from that configuration, and the two refusals ARC states
//! around the pair — is asserted, rule for rule, by the two crates that own the halves:
//!
//! * the REGISTRATION hand-off, which is the only part that needs three services, stays in
//!   `elbv2_zonal_shift_managed_resource.rs` beside this file: an Elastic Load Balancing
//!   load balancer whose `zonal_shift.config.enabled` attribute is `true` becoming a managed
//!   resource ARC answers 200 for, with one weight per Availability Zone Amazon EC2 reports
//!   for its subnets, and a zonal shift's whole life driven over it;
//! * the ARC control plane OVER a registered resource is
//!   `services/service-com-amazonaws-arczonalshift-percdataplane/tests/all/zonal_autoshift_configuration.rs`
//!   (`the_status_an_update_sets_is_persisted_and_every_later_read_reports_it`,
//!   `enabling_zonal_autoshift_without_a_practice_run_configuration_is_refused_409`,
//!   `an_update_for_a_target_arc_holds_nothing_for_is_refused_403`) and
//!   `.../tests/all/registered_managed_resources.rs`, which drive the resource read, the
//!   listing and the configuration writes over a registry written exactly as an owning
//!   service writes it, across more kinds of resource and more zone counts than this file
//!   had rows. So nothing it asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does
//! not link blocks every release. A second driving of rules the owning crates already span
//! is where that reach is bought most cheaply.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
