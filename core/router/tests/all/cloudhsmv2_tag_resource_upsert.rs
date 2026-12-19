// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of the tagging rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove `TagResource` on AWS CloudHSM V2 over the assembled emulator, with the cluster placed
//! in a subnet Amazon EC2 itself minted. The rule's own table — every character class the modelled
//! tag pattern allows, the modelled length maxima, the tag ceiling and every refusal, each read
//! back through `ListTags` and `DescribeClusters` — is the owning crate's
//! (`services/service-com-amazonaws-cloudhsmv2-baldrapiservice/tests/all/cluster_lifecycle.rs`) and
//! stays; that this service is reached through the whole router is pinned by the sibling
//! `cloudhsm_signing_name_routing.rs`, which stays too. Only the two together in one run was here.
//!
//! Why it is empty rather than carrying its rows: this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release.
