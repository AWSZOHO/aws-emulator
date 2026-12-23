// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of a second home for the `Server` this service names itself as.
//!
//! What it held: the fixed `AmazonS3` name and the two helpers that write it onto a response.
//! Mainline grew the same rule under `service/server_header.rs` while this change was open, so
//! the name, the helpers and their table live there — one module, so every response path of
//! this service states the name once and states the same one. Nothing declares this file, and
//! it holds no code; it is left as the marker of where the rule used to be headed.
