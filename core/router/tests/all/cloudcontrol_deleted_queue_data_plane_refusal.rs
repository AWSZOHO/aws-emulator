// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both halves of what it read are read elsewhere.
//!
//! It held that a queue removed through Cloud Control API is gone from Amazon SQS's own data
//! plane — the control-plane half (the removal, and the modelled refusal a later Cloud Control
//! read answers) is read by the cloudcontrol crate's own `deleted_resource_refusal`,
//! `owning_service_delete_refusal` and `sqs_queue_read_through` suites, with the owning service
//! mounted beside it on one engine exactly as this suite mounted it; the data-plane half is read
//! by the two siblings that say so in their own headers,
//! `cfn_stack_removed_queue_data_plane_refusal` and
//! `pipes_lifecycle_cleanup_proves_its_queues_gone`, each after a removal driven by a different
//! API.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that mounts
//! the owning service and the API over it belongs in the crate that owns that API, whose test
//! target links far less, and whose `tests/all/main.rs` root now declares every suite file
//! automatically.
