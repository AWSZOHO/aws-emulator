// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both halves of the rule it read are pinned beside it
//! and in the crate that owns the operations, and this crate's one integration-test target
//! links every service crate of the workspace, so its compiled code has to stay inside the
//! link budget.
//!
//! It read WHICH member an Amazon MSK create blames when more than one thing about the
//! request could be wrong — an Apache Kafka version the broker category is not offered, and
//! client subnets Amazon EC2 holds none of. Each half is read where it belongs:
//!
//! * the PLACEMENT half — a create whose client subnets EC2 holds no subnet for refused with
//!   `brokerNodeGroupInfo` at fault and MSK's fixed sentence, over every operation that names
//!   a placement and every id form, grounded in subnets the real EC2 operations minted on the
//!   same engine — is read by `kafka_placement_subnets_resolve_in_ec2`;
//! * the VERSION half — every version the catalog publishes as offered to the request's
//!   broker category admitted, and anything else refused from the REQUEST alone with
//!   `kafkaVersion` at fault and that category's advertised list — is read exhaustively over
//!   the published catalog in the owning crate, by
//!   `services/service-com-amazonaws-kafka-kafka/tests/all/create_and_update_input_gates.rs`
//!   and `.../version_status_governs_every_answer.rs`.
