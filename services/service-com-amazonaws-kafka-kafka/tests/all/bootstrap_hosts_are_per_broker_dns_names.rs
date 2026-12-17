// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED, and deliberately empty: the rule this suite asserted — that every entry of every
//! `bootstrapBrokerString*` member carries a broker node's own `b-<index>.<cluster DNS name>`
//! name — was itself the defect. A published `host:port` is handed to a client that holds
//! nothing of this emulator's naming: it goes to that client's OWN resolver and then to its
//! socket, and a resolver answers the single label the loopback zone reserves and not labels
//! prepended to it (`service_common::data_plane_addressing::announced_dns_host` states that
//! reading for the whole workspace), so a name minted under that zone is no address at all for
//! the customer a bootstrap string exists for.
//!
//! The corrected rule — every published pair names a socket this emulator BOUND, while each
//! node's own name stays the identity `ListNodes` reports and the DNS of the cluster's client
//! VPC and the register of the planes served in process answer as that node — is asserted by
//! `published_broker_pairs_name_an_own_host`, which also keeps the one reading this crate has of
//! what the platform's own resolver answers a published host with
//! (`assert_the_name_resolves_here`, moved there from here). The per-broker FORM of the names
//! `ListNodes` reports is asserted by `broker_endpoint_names` and `node_listing`.
