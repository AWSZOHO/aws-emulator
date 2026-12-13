// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a scratch estate, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and nothing in this checkout can remove a file.
//!
//! It deployed the reference RabbitMQ-consumer estate as one stack — a generated secret, the
//! Amazon MQ broker whose initial user takes its password from that secret, the consumer's role
//! and function, and the event source mapping that wires the broker to the function — and
//! asserted the rule that a stack whose declarations the owning services accept reaches
//! `CREATE_COMPLETE` with every declared resource `CREATE_COMPLETE`, each published identifier
//! the one the owning service answers to.
//!
//! Every part of it is stated and spanned by the suites that own those resources, each over a
//! table rather than over the one estate this file deployed:
//! [`crate::cloudformation_provisions_mq_brokers`] owns the broker a declaration really creates
//! and the identifier it is answered for by,
//! [`crate::cloudformation_secretsmanager_dynamic_references`] owns the generated secret a
//! broker's initial user takes its password from, and
//! [`crate::rabbitmq_absent_queue_mapping_records_its_connect_failure`] owns the event source
//! mapping over such a broker. So what this file held was a second driving of rules those
//! suites already assert.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A scratch estate whose
//! rules the owning suites already span is where that reach is bought most cheaply. It asserts
//! nothing, on purpose.
