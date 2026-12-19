// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! pins in process.
//!
//! What it held: which calls on an EBS volume publish an `EBS Volume Notification`, driven
//! against the emulator a client starts (the built binary, on its own port, with request
//! authentication on, over TLS with SigV4-signed calls).
//!
//! `ec2_volume_attachment_calls_publish_no_notification` pins that rule — a notification
//! reports an outcome of the VOLUME's own lifecycle, published once onto the default bus as
//! `aws.ec2` / `EBS Volume Notification`, while a call that only changes which instance holds
//! the volume and succeeds publishes nothing — over a router assembled inside the test process,
//! with the same positive and negative legs. So the rule itself stays asserted. The
//! configuration this suite added, the emulator as a client STARTS it, stays pinned by the many
//! sibling suites that drive the same started binary through the shared harness
//! (`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`), EventBridge delivery among
//! them.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
