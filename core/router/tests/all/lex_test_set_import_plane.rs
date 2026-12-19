// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that now lives in the crate that owns the plane it
//! reads.
//!
//! What it held — the Lex Models V2 TEST SET import plane: that `StartImport` serves a
//! `testSetImportResourceSpecification` by reading the CSV its `importInputLocation` names
//! and creating the test set out of it, over the table of file forms that rule generalises
//! over; that a file wider than one import reads is refused at the published bound; that an
//! input location that cannot be read as a test set leaves the store untouched; that the
//! test set an import created is renamed, paged and deleted as a resource of that control
//! plane; and which sentence a read of an absent import states — now lives as
//! `services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/tests/all/\
//! test_set_import_plane.rs`, with every assertion it was moved with and the same rows.
//!
//! It moved rather than being kept here because this crate's one integration-test target
//! links every service crate of the workspace, and its compiled code has to stay inside the
//! link budget, while the owning crate already mounts the object store beside itself on one
//! engine (its own `tests/all/bot_lifecycle.rs` harness and its `[dev-dependencies]`), which
//! is everything this plane needs to be read end to end.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
