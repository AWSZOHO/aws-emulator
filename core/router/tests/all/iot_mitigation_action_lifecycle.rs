// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The suite it held — the IoT Device Defender mitigation action routes claimed for the
//! `iot` signing name, and the action one request creates read back and listed by the next
//! — needs ONE service, so it now lives in that service's own crate, as
//! `services/service-com-amazonaws-iot-awsiotservice/tests/all/mitigation_action_routes.rs`,
//! with its assertions unchanged. This target links every service crate, so a
//! single-service suite kept here costs the one binary whose size is bounded and buys
//! nothing a suite in the owning crate does not already prove.
