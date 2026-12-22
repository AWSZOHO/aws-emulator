// SPDX-License-Identifier: CC0-1.0

//! The rules this suite held — a Greengrass V2 deployment is recorded only for a target the
//! AWS IoT control plane answers for, and the identical call follows that plane's records —
//! are now rows of `all/greengrass_deployment_iot_job.rs`, which drives the same two
//! services through the same front door.
//!
//! They were merged into that suite's harness rather than kept beside a second copy of it:
//! every router suite links into ONE test binary, so a duplicated `Emulator`, `Answer` and
//! per-service call helper is paid for in that binary's size. This file is left as the
//! pointer to where the coverage went.
