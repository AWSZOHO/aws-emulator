// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the sibling that pins the same rule over
//! the same assembled emulator.
//!
//! It read the Amazon SimpleDB 2009-04-15 API as a conforming Signature Version 2 client
//! reaches it on the assembled emulator with request authentication ON: a request whose
//! parameters sign to the signature it presents is served that action's 2009-04-15 document,
//! and a request this emulator does not accept the credential of is refused in that API's own
//! query error document.
//!
//! Both halves are now rows of [`super::sdb_query_api_claims_its_own_requests`], the one
//! table of that rule for this endpoint — its signed lifecycle spans the same addressings and
//! the same values the canonical signing string has to escape, and its credential table spans
//! every class a refused credential can fail as, including the two this suite did not read (a
//! Signature Version 2 credential whose signature does not verify, and a SigV4 credential the
//! router refuses). The client-side signing this suite owned moved to `zz_sdb_probe.rs`
//! beside the rest of that suite's request plumbing.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
