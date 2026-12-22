// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned by the sibling it names, and
//! this crate's one integration-test target links every service crate of the workspace, so its
//! compiled code has to stay inside the link budget — a binary that does not link blocks every
//! release.
//!
//! It read that WHICH CALL made a cluster's broker log lines due does not decide whether they
//! reach the destinations `LoggingInfo.BrokerLogs` names: it polled the bring-up with each of
//! the five cluster reads in turn, and it created a topic over the Apache Kafka wire protocol
//! at the published bootstrap address instead of through the control plane.
//!
//! What stays pinned, beside it and in the crate that owns the service:
//!
//! * WHICH destinations receive the lines a cluster's brokers write — over the whole table of
//!   enabled and named destinations, the prefix a bucket destination may declare, and the
//!   groups `BrokerLogs` never names staying empty — by
//!   [`crate::msk_broker_logs_reach_the_declared_destinations`], which polls the bring-up with
//!   `DescribeClusterV2` and creates its topic through the control plane;
//! * that every cluster READ hands over what the cluster holds before it answers, by the same
//!   sibling's rows over that read, and by the `deliver_broker_logs` call every reporting
//!   operation of
//!   `services/service-com-amazonaws-kafka-kafka/src/ops/` makes;
//! * that a topic created over the wire protocol at the published address is created by the
//!   broker that served the frame, by the owning crate's own
//!   `tests/all/broker_topic_administration.rs` and `tests/all/broker_data_plane.rs`.
