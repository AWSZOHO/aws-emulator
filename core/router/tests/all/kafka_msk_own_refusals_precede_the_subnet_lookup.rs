// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is pinned beside it, and this
//! crate's one integration-test target links every service crate of the workspace, so its
//! compiled code has to stay inside the link budget.
//!
//! It read that an Amazon MSK create answers its OWN refusal — a name the Region already
//! holds, a service-execution role of another account, a value the service does not accept —
//! ahead of resolving the placement against Amazon EC2. The two halves of that are read
//! where each belongs:
//!
//! * the ORDER of MSK's own decision against the EC2 placement lookup, grounded in subnets
//!   real EC2 operations minted on the same engine, is read by
//!   `kafka_placement_subnets_resolve_in_ec2`: every placement is resolved against EC2's
//!   inventory before anything is minted, over four operations and every id form, so a
//!   create MSK has nothing of its own to say about is the one the resolution answers;
//! * each refusal CLASS is read in the crate that owns the operation — the name already
//!   taken by `kafka_harness::assert_name_already_exists` in every create suite of
//!   `services/service-com-amazonaws-kafka-kafka/tests/all/`, the cross-account pass role by
//!   `cluster_authorization`, the replicator's cluster count by
//!   `replicator_input_cardinality`, and the version gate by `create_and_update_input_gates`
//!   and `version_status_governs_every_answer`.
