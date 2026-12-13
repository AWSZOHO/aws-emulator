// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite whose rows the OWNING crate already
//! carries.
//!
//! What it held — the refusal of a `maxResults` the bound in force for the request does not
//! admit, on an Agent Registry discovery read — needs the Agent Registry data plane and
//! nothing else (its rows create no registry: the served control row is the data plane's own
//! not-found refusal). That crate's own suite
//! `services/service-com-amazonaws-agentregistry-agentregistry/tests/all/registry_read_refusals.rs`
//! drives the same rule over a SUPERSET of these rows, as
//! `a_page_size_past_the_bound_in_force_states_that_bound_and_quotes_no_value`: both
//! paginated reads, each ranking method the member doc publishes a narrower bound for and a
//! request naming none, the modelled `@range` maximum beside those, and the same
//! constraint-violation sentence with no echo of the rejected value. So nothing it asserted
//! is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget: a suite that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
