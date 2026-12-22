// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a toggle its
//! siblings already pin, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a pipe consuming its source only while its own record rests in `RUNNING` —
//! `UpdatePipe(DesiredState="STOPPED")` suspending the consumption and `"RUNNING"` resuming it,
//! delivering what the stop withheld, with the payload relayed byte for byte through the
//! `<$.body>` input template.
//!
//! Who holds that toggle now:
//! `services/service-com-amazonaws-pipes-pipes/tests/all/pipe_desired_state.rs`, which spans it
//! in process over a table of batching parameters and backlog sizes, and
//! [`crate::pipes_stopped_pipe_holds_its_state_under_repeated_reads`], which spans what a client
//! polling the record over the whole withholding span is told.
//!
//! What is knowingly given up: the client's own path — create, toggle and describe over signed
//! HTTPS against the started binary, with each queue drained as it is read. The emulator is
//! still built, booted and served on every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
