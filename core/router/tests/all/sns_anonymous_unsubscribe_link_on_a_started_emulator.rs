// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: the self-service unsubscribe a delivered notification announces — an
//! `Unsubscribe` whose requester is not the subscription's owner answered, the subscription
//! deleted, exactly one final cancellation POSTed to the endpoint and its token accepted by
//! `ConfirmSubscription` — driven against the built binary, with the link itself dialled
//! without a credential.
//!
//! Who holds that rule now: Amazon SNS's own `https_subscription_delivery` and
//! `announced_link_address` suites, which span the protocols, the endpoint kinds, a subscription
//! that requires authentication for deletion and the address every announced link names, on a
//! router they assemble in process; the anonymous visit to an announced link is driven on the
//! STARTED binary beside this file by
//! [`crate::sns_anonymous_unsubscribe_on_a_verifying_https_subscriber`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
