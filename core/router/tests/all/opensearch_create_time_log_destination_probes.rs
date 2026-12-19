// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the way the other empty suite files beside it are
//! (`opensearch_fresh_domain_readiness_and_upgrade`,
//! `opensearch_log_publishing_turned_on_by_an_update`): `automod` declares it as a module of
//! this target with nothing in it.
//!
//! The rule it drove — that the service PROBES the destination of each enabled log type as it
//! resolves it, opening its own test stream only where the CloudWatch Logs resource policies
//! let its principal create a stream and put events, and refusing a destination that withholds
//! that grant — is pinned in the owning service's OWN crate, which mounts Amazon CloudWatch
//! Logs beside Amazon OpenSearch Service on one shared engine and reads every group back
//! through that service's own `FilterLogEvents` and `DescribeLogStreams`:
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/`
//! `log_destination_grants.rs` holds the grant over a wider table than this suite carried —
//! whether the policy is attached to the group or held by the account, which principal and
//! which of the two actions it grants, which resource form it names, wildcards and an explicit
//! deny beside the grant, each row driven through BOTH operations that take the map — and
//! `log_publishing_enabled_by_an_update.rs` holds the probe streams themselves, the caller's
//! beside the service's, including the destination that is left holding the caller's alone.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside
//! the link budget the merge gate may link: a second copy of a rule the owning crate already
//! pins is budget spent twice.
