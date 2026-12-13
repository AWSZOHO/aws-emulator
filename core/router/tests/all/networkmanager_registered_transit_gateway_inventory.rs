// SPDX-License-Identifier: CC0-1.0

//! The resources a global network reaches through a REGISTERED transit gateway are covered
//! by the Network Manager crate's own suite, not from here.
//!
//! The inventory reads the gateway out of Amazon EC2 — the service that owns it — so the
//! test mounts that service beside Network Manager on one shared engine, which a service
//! crate's own suite does just as well as this target and without adding to the router test
//! binary's link size. It lives at
//! `services/service-com-amazonaws-networkmanager-networkmanager/tests/all/transit_gateway_registration_lifecycle.rs`
//! (`a_registered_transit_gateway_is_the_network_resource_amazon_ec2_holds`), beside the rest
//! of the registration slice it belongs to.
