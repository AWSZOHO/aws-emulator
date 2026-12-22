// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: what an `https` SUBSCRIPTION's endpoint really receives — the
//! `SubscriptionConfirmation` carrying the token `ConfirmSubscription` is called with, and each
//! `Publish` to a confirmed subscription POSTed as a `Notification` whose
//! `x-amz-sns-message-id` is the id the publish answered with, under the content type the
//! effective delivery policy states — read back out of a capture queue from outside the
//! endpoint, driven against the built binary over TLS with signed calls.
//!
//! Who holds that rule now: Amazon SNS's own `https_subscription_delivery` suite, which spans
//! what it generalises over (the retry budget, the redrive, raw delivery and the final
//! cancellation) on a router it assembles in process; what the STARTED binary does with an
//! `https` subscription stays pinned beside this file by
//! [`crate::sns_verifying_https_subscriber_on_a_started_emulator`] and
//! [`crate::sns_anonymous_unsubscribe_on_a_verifying_https_subscriber`], which is also where the
//! recording endpoint this file used to stand up now lives for its neighbours.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
