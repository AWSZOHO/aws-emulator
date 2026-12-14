// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It asserted how Route 53 Resolver refuses a DNS Firewall domain-list change issued
//! while that list's last change is still running — the `ConflictException`, the service
//! code and the sentence naming the step and quoting the `FirewallDomainListId` the
//! request carried — with the running import's domain file stored in the account's own
//! Amazon S3 inventory.
//!
//! That rule is pinned where the operation that states it lives, over the same wire and
//! with the same code, status and sentence:
//! `services/service-com-amazonaws-route53resolver-route53resolver/tests/all/
//! firewall_domain_import_refusals.rs`
//! (`a_list_with_a_change_in_flight_refuses_the_next_one_and_names_the_step` and
//! `a_second_import_while_the_first_is_running_is_refused`), beside the import harness of
//! `firewall_domain_imports.rs`, so nothing this suite reported about the refusal is
//! unreported now.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
