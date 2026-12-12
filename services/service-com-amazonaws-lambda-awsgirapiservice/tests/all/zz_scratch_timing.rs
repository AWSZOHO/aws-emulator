// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty: this file holds no suite.
//!
//! The rules this crate asserts about an Amazon MSK event source mapping live in the suites
//! named for them — `msk_event_source_mapping_delivery`,
//! `msk_sasl_iam_event_source_mapping_delivery`, `msk_mapping_catch_up_and_header_bytes`,
//! `msk_mapping_partitions_are_read_independently`,
//! `msk_mapping_pause_leaves_its_consumer_group` and
//! `msk_mappings_sharing_a_consumer_group` — and the reading of one record and of one
//! mapping is a unit test beside the reader itself (`src/state/kafka_poller/tests.rs`).
