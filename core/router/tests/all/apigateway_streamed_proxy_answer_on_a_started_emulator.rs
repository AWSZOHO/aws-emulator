// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a relay the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: an `AWS_PROXY` integration whose `uri` names Lambda's response-streaming
//! invocation resource relaying a streamed answer — the prelude's `statusCode` and `headers`
//! serving as the caller's status and headers, every byte after the terminator as the body, and
//! the `502` with the fixed `{"message": "Internal server error"}` body for a prelude that
//! describes no response or is absent — reached over a real TLS connection to the built binary.
//!
//! Who holds that relay now: `service-com-amazonaws-apigateway-backplanecontrolservice`'s own
//! `stage_lambda_proxy_response_stream` suite, which pins it with two services mounted on one
//! engine inside the test process.
//!
//! What is knowingly given up: the same answer crossing a real socket with request-signature
//! verification on. The emulator is still built, booted and served on every submit by the merge
//! gate's own boot-and-serve check, and the started-binary api suites that remain beside this
//! file still serve a published invoke address over that front door.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
