// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the response headers an Application Load Balancer's listener sends — the
//! `routing.http.response.server.enabled` switch and the
//! `routing.http.response.strict_transport_security.header_value` value, over the three states
//! that pair can be in against the three kinds of answer a listener sends — on the emulator a
//! client STARTS. That rule is stated and spanned in process by the Elastic Load Balancing v2
//! crate's own
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/alb_https_listener_response_headers.rs`,
//! whose rows carry the same table, so what this file held was that rule driven a second time
//! through the heaviest harness in this target. The started binary's own front door — a stock
//! client reading answers off a socket of a process no test is inside, with request
//! authentication on — stays driven by [`crate::elbv2_https_listener_on_a_started_emulator`],
//! which this file borrowed its estate from, and by [`crate::boot_serve`].
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! started-binary suite is the most expensive shape of suite in this directory, so it is where
//! that reach is bought most cheaply. It asserts nothing, on purpose.
