// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a pair of rows carried, half by the family's own claim suite
//! and half by the owning crate.
//!
//! What it held: that a `media-pipelines-chime` media-insights configuration call reaching the
//! router with all six `chime`-signing services mounted is SERVED by that service — an
//! identifier resolving to no stored configuration answering the modelled 404
//! `NotFoundException`, a stored one round-tripping. Both halves are carried over a superset
//! elsewhere:
//!
//! * the CLAIM-and-DISPATCH half by `chime_family_signing_name_routing`, which mounts the same
//!   six services and holds, in its claim table, the media-pipelines rows
//!   (`POST /media-insights-pipeline-configurations` and the labelled read beside it) and, in
//!   `every_chime_signed_request_is_dispatched_instead_of_refused_as_ambiguous`, the same
//!   requests driven through the router with no answer allowed to be `AmbiguousService` or
//!   `UnknownService` — the refusals the ambiguity produced — plus a served round trip of its
//!   own (`create_app_instance_is_served_by_chime_sdk_identity_and_reads_back`);
//! * the ANSWER half by the owning crate, which needs that service and nothing else:
//!   `services/service-com-amazonaws-chimesdkmediapipelines-chimesdkmediapipelinesservice/tests/all/not_found_message.rs`
//!   holds the modelled 404 — status, `Code` `NotFound`, the one fixed `Message` and the member
//!   set `NotFoundException` declares — over EVERY not-found surface of the service rather than
//!   one configuration read, and `media_insights_pipeline_configuration_lifecycle.rs` holds the
//!   create, the read back and the delete of a configuration.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! row that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
