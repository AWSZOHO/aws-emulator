// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe of the JavaScript engine's job queue.
//!
//! What it held: a check that evaluated a promise continuation and then asked the engine
//! whether a job was still pending, to establish whether entering a context settles the
//! queue. It answered that question (it does not) and holds no rule of this service, so
//! nothing is asserted here. It is left empty because this toolset cannot remove a file.
