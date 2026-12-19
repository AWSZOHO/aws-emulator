// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule two siblings
//! pin in process.
//!
//! What it held: an Amazon EFS file system mounted into Fargate tasks, driven against the
//! emulator a client starts (the built binary, on its own port, with request authentication on,
//! over TLS with SigV4-signed calls).
//!
//! The rule — a Fargate task whose revision declares an `efsVolumeConfiguration` volume and
//! whose container mounts it runs that container's program against the named file system's own
//! files and reports the run (a stop code that is not a failure to start, `startedAt`/
//! `stoppedAt`, its `awsvpc` attachment, the container's `exitCode`, and the standard output the
//! `awslogs` driver delivers into the configured group), the mount showing the file system's one
//! namespace so a later task's container reads what an earlier one wrote, a `readOnly` mount
//! point still reading it while every write is refused, and the file system metering the bytes it
//! holds — is pinned by `crate::ecs_efs_volume_mounts` and `crate::ecs_efs_metered_size` over a
//! router assembled inside the test process. So the rule itself stays asserted. The configuration
//! this suite added, the emulator as a client STARTS it, stays pinned by the sibling suites that
//! drive the same started binary through the shared harness
//! (`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`), Amazon ECS tasks among them
//! (`crate::ecs_ec2_launched_host_agent_plane_on_a_started_emulator`).
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
