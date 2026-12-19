// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! pins in process over a wider table.
//!
//! What it held: a CloudFormation-declared `AWS::Pipes::Pipe` with a Lambda target, driven
//! against the emulator a client starts (the built binary, on its own port, with request
//! authentication on, over TLS with SigV4-signed calls) — ONE deployment.
//!
//! `cloudformation_deployed_pipe_filter_lambda_target` pins that rule — a stack declaring a
//! queue, a function and a pipe between them leaves a LIVE pipe that polls the source with no
//! client action, admits exactly the records its declared `FilterCriteria` match, invokes the
//! declared target with them and consumes every record it polled — over a router assembled
//! inside the test process, across the WIDER table of clause forms, declaration spellings,
//! admitted shares, batch sizes and a deployment made through a change set, and
//! `crate::pipes_declared_filter_delivery_to_a_polling_client_on_a_started_emulator` keeps a
//! declared pipe's delivery on the started binary. So the rule itself stays asserted, on both
//! configurations.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins over a wider table is
//! what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
