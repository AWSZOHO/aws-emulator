// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read ONE service's rule — that a buffered outbound request's id is minted from the
//! ConnectCampaignsV2 store's own counter rather than from a campaign's buffer — and drove
//! only that service's operations, mounting Amazon Connect beside it solely so the fixture
//! could register the instance its campaigns belong to. That registration is a write through
//! the Connect crate's own seam, which the owning crate's test harness makes as well, so the
//! suite needed no second service on the router. Every rule it read, over the same two
//! buffers, two regions, two campaigns each and batch sizes, is read by
//! `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/buffered_request_ids_come_from_one_store_counter.rs`,
//! which replaces it.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
