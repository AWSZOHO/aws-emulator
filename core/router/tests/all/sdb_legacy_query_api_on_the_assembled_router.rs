// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is pinned by the suites named
//! below, and it needed no second service to read them.
//!
//! It drove the Amazon SimpleDB 2009-04-15 query API and the modelled `/v2/*` export
//! operations against one assembled router and asserted that both are served from one store:
//! a domain created on the query wire is the domain `StartDomainExport` resolves, `GetExport`
//! reports it, `ListDomains` enumerates it, and deleting it there refuses the export again.
//!
//! * The owning crate's own suite asserts exactly that sequence, over a TABLE of admitted
//!   domain-name forms rather than two:
//!   `services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/simpledb_query_api.rs`.
//!   One service answers both APIs, so that sequence needs nothing else mounted.
//! * What needed the ASSEMBLED router — that no peer claiming the same query wire form takes
//!   a 2009-04-15 request first, under every way a request names this endpoint, and that a
//!   credential this emulator refuses is answered in this API's own document — is
//!   `sdb_query_api_claims_its_own_requests`, which mounts a peer and covers a credential
//!   scope, the endpoint host, a request naming nothing at all, and the whole lifecycle as a
//!   Signature Version 2 client signs it with authentication on.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
