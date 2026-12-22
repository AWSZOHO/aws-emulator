// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the crate that owns what it tested already holds it.
//!
//! It drove what an event-mode crawl does with a message on its event queue that is no
//! object-change notification when the Amazon S3 target also names a dead-letter queue: the body
//! deleted by the receive that read it, no folder contributed, the crawler back at `READY` with
//! its last crawl `SUCCEEDED`, and the `DlqEventQueueArn` queue left holding nothing. The Glue
//! crate's own suite over that rule,
//! `services/service-com-amazonaws-glue-awsglue/tests/all/crawler_event_mode_dead_letter_queue.rs`,
//! mounts Amazon S3 and Amazon SQS beside Glue on one engine, consumes the same real queues
//! through that service's own API, and tables a WIDER set of unreadable bodies (no JSON at all, an
//! empty body, a JSON document that is no notification, a `Records` envelope with no `s3` member,
//! one naming no bucket, an EventBridge envelope with no `detail`) at each position around a
//! well-formed change, then crawls again to show the unreadable body broke no later crawl.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
