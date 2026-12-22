// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, in RACING ROUNDS, of an outcome a sibling pins
//! deterministically.
//!
//! What it held: both doors of one DB cluster — the Data API and the engine endpoint — issuing
//! statements AT THE SAME TIME, asserting that every statement of both was served and that the
//! rows both wrote are all there afterwards.
//!
//! The rule stays asserted, by the two siblings this file's own header named. What one door
//! reads back of what the OTHER door committed is pinned, one statement at a time, by
//! `all/rds_cluster_one_database_behind_both_doors.rs`, whose harness this file borrowed; and
//! the meeting a racing round can land on — one door's commit arriving while the other holds a
//! transaction open over the same table — is driven in a FIXED order by
//! `all/rds_cluster_commit_adds_to_the_other_doors_rows.rs`, "so that outcome is pinned
//! whatever the host does with these rounds". What this file added was the interleaving
//! itself, which is the host's to choose rather than the emulator's to answer.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of an outcome a sibling already pins deterministically
//! is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one; `automod` declares it as an empty module, which runs no test, and
//! the next change able to delete a file should delete it.
