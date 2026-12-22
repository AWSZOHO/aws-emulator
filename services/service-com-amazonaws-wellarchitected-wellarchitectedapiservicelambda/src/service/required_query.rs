// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — superseded, and kept only because this tool set can write a file but
//! not remove one.
//!
//! It listed the one route of this model whose `@required` `@httpQuery` member the routing
//! table selects the route by, so a request leaving that member out could be answered as the
//! field validation it is rather than as a request naming no operation. That question is now
//! asked of EVERY operation's own `@http` binding instead
//! ([`super::EmulatedService::addressed_operation`], through
//! `::service_common::addresses_modeled_http_route`), so a route the model adds is covered
//! without a list changing — which is what this module could not promise.
