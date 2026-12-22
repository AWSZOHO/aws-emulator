// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove `CreateGameServerGroup` over three services on one engine — Amazon GameLift Servers,
//! Amazon EC2 Auto Scaling and Amazon EC2 — to read back the Auto Scaling group a FleetIQ game
//! server group is linked to: that the service which OWNS Auto Scaling groups really holds one
//! under the game server group's own name, launching from the launch template the create named,
//! bounded by the capacity it asked for, spread over the instance definitions and weights it
//! stated, buying On-Demand or Spot capacity as its balancing strategy states, placed where it
//! said, carrying the scaling policy it asked for, and reported under the ARN that service
//! minted once the group reaches `ACTIVE`.
//!
//! It now lives in the crate that OWNS the game server group, at
//! `services/service-com-amazonaws-gamelift-gamelift/tests/all/game_server_group_auto_scaling_group.rs`,
//! where that crate's `tests/all/main.rs` picks it up with nothing to declare. Its rows, its rule
//! and its assertions moved with it unchanged; the two peer services are mounted on the one engine
//! there as `[dev-dependencies]`, the way that crate's own harness already mounts Amazon S3, the
//! token service, Amazon SNS and Amazon SQS beside GameLift, and the awsQuery request writer and
//! XML element readers it needs are kept in that one suite.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory at once, and the x86-64
//! release refuses to link a binary whose compiled code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A suite that needs no started
//! binary, and whose services a service crate can mount itself, is what moves out of this target
//! first. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a file should delete it.
