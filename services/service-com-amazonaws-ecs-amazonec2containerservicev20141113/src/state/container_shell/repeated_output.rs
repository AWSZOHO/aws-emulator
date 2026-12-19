// SPDX-License-Identifier: CC0-1.0

//! The program of a container's session that writes a string OVER AND OVER: `yes`.
//!
//! # The rule this program is here under
//!
//! "yes — output a string repeatedly until killed": the utility writes the words it was given,
//! on a line, again and again — `y` when it was given none — and its whole effect is the bytes
//! it writes, which is why every session of this workspace that performs caller-supplied shell
//! text performs it ([`::service_common::posix_shell_session::REPEAT_COMMAND`]). A container's
//! program uses it exactly the way a shell program generates a block of a stated size with no
//! file to read one from: `yes <pattern> | head -c <n>`, the companion of the character devices
//! a tree publishes for the same purpose.
//!
//! What STOPS it is the READER at the other end of its stream: this session materialises what
//! one stage of a pipeline hands the next ([`MAX_CAPTURED_BYTES`]), so the repetition stops
//! where that stage can take no more, and never past the ceiling the workspace holds one
//! invocation to ([`::service_common::posix_shell_session::MAX_REPEATED_OUTPUT_BYTES`]) — the
//! same reading, and the same cut of the last repetition, every other session of this workspace
//! performs. A container's own output is bounded beside that by the budget its run delivers
//! under ([`super::super::MAX_CONTAINER_LOG_LINES`]), so a program written as an endless
//! repetition cannot grow this process or the log store without end.

use ::service_common::posix_shell_session::{
    repeated_text, DEFAULT_REPEATED_STRING, MAX_REPEATED_OUTPUT_BYTES,
};

use super::*;

impl ContainerShell {
    /// Perform `yes` ([`::service_common::posix_shell_session::REPEAT_COMMAND`]): its operands
    /// joined by a space, written on a line over and over, as far as the stream it writes into
    /// can take them ([`Self::repetition_room`]).
    pub(super) async fn run_repeat(
        &mut self,
        arguments: &[String],
        redirections: &Redirections,
    ) -> i32 {
        let string = if arguments.is_empty() {
            DEFAULT_REPEATED_STRING.to_string()
        } else {
            arguments.join(" ")
        };
        let written = repeated_text(&string, self.repetition_room(redirections));
        if self.write_stdout(&written, redirections).await {
            EXIT_SUCCESS
        } else {
            EXIT_FAILURE
        }
    }

    /// How many bytes one such invocation may write: what the stream it writes into can still
    /// take — for a stage of a pipeline the room left in the capture collecting it, and for
    /// every other stream this workspace's own ceiling.
    fn repetition_room(&self, redirections: &Redirections) -> usize {
        // A command whose own output is redirected writes to that file rather than to the
        // capture, so the capture's room is not what stops it there.
        let piped = (redirections.out.is_none() && !redirections.out_to_error)
            .then(|| self.captures.last())
            .flatten()
            .map(|capture| capture.limit.saturating_sub(capture.text.len()));
        piped
            .unwrap_or(MAX_REPEATED_OUTPUT_BYTES)
            .min(MAX_REPEATED_OUTPUT_BYTES)
    }
}
