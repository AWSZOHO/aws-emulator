// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It read the internet path an account's default VPC comes with — the attached internet
//! gateway and the main route table's route to it — with ONE service mounted, Amazon EC2 and
//! nothing else, so nothing it reported was about more than one service. It now lives in the
//! owning crate, at
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/default_vpc_internet_path.rs`,
//! where that crate's `tests/all/main.rs` picks it up with nothing to declare; its rows, its
//! rule and its assertions moved with it, read through that crate's own ec2Query harness.
//! What a workload placed in a default subnet then does stays where it was pinned
//! (`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/
//! image_pull_placement.rs` and `.../default_network_alb_service.rs`).
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
