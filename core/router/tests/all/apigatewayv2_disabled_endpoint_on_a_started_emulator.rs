// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of rules the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: the two halves of `Api$DisableExecuteApiEndpoint` — an HTTP api serving nothing
//! of itself on every stage at once while the member is set (`404` `{"message":"Not Found"}`,
//! decided before the integration is reached), and a WEBSOCKET api whose stage keeps completing
//! the RFC 6455 opening handshake until a deployment released after the change is the one that
//! stage serves — plus a route whose `AuthorizationType` is `AWS_IAM` admitting its caller at
//! every address the api is served at.
//!
//! Who holds those rules now: API Gateway v2's own suites over the member and the
//! stage-to-deployment binding (`Api$DisableExecuteApiEndpoint`, `Stage$DeploymentId`) and over
//! the `AWS_IAM` route gate, on routers assembled inside the test process.
//!
//! What is knowingly given up: the announced addresses DIALLED over real sockets — in
//! particular the WebSocket opening handshake sent as bytes on a `TcpStream`, which only a
//! listening process answers. The emulator is still built, booted and served on every submit by
//! the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
