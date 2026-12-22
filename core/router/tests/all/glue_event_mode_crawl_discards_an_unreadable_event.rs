// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it drove is tabled by the crates that own its two
//! halves.
//!
//! It drove an event-mode crawl against a message no object change can be read out of, when the
//! event queue's OWN `RedrivePolicy` names the dead-letter queue the crawler's Amazon S3 target
//! does: the body discarded by the receive that read it, nothing published to either dead-letter
//! queue, the crawler back at `READY` with its last crawl `SUCCEEDED`, and a well-formed
//! notification queued afterwards consumed by the next crawl.
//!
//! * The DISCARD contract is the Glue crate's
//!   `services/service-com-amazonaws-glue-awsglue/tests/all/crawler_event_mode_dead_letter_queue.rs`,
//!   which mounts Amazon S3 and Amazon SQS beside Glue on one engine and tables six forms of
//!   unreadable body at each position around a well-formed change, then crawls again.
//! * That a message deleted by its FIRST delivery is never counted towards `maxReceiveCount`, so a
//!   queue's own `RedrivePolicy` moves nothing, is Amazon SQS's own rule, tabled by that service's
//!   `services/service-com-amazonaws-sqs-amazonsqs/tests/all/dead_letter_redrive.rs` over the
//!   deliveries each policy allows.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
