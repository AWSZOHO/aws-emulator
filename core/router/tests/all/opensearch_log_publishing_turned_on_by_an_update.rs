// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the way the other empty suite files beside it are
//! (`opensearch_fresh_domain_readiness_and_upgrade`,
//! `cloudtrail_read_write_class_of_another_services_call`): `automod` declares it as a module
//! of this target with nothing in it.
//!
//! The three rules it drove — that configuring a log type's publishing proves the wiring of
//! the destination it names whichever call configured it, that a record a domain publishes is
//! the line the engine's own appender writes, and that a group receives the records of the log
//! type its option names and no others — are each pinned in the owning service's OWN crate,
//! which mounts Amazon CloudWatch Logs beside Amazon OpenSearch Service on one shared engine
//! and reads every record back through that service's own `FilterLogEvents`:
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/`
//! `log_publishing_enabled_by_an_update.rs` holds the first two over the same rows,
//! `log_publishing_a_client_turns_on.rs` holds the record's layout clause by clause, and
//! `log_publishing_delivery.rs` and `log_publishing_turned_on_later.rs` hold the third over
//! every log type, operation and threshold — beside the twin index at the engine's disabled
//! default this suite paired each row with.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside
//! the link budget the merge gate may link: a second copy of a rule the owning crate already
//! pins is budget spent twice.
