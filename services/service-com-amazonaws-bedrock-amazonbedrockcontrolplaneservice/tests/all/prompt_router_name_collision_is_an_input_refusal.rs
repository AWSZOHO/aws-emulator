// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read the duplicate-`promptRouterName` refusal as an INPUT refusal — 400
//! `ValidationException` — which the recorded AWS answer for that request contradicts: the
//! create is refused as a CONFLICT with the router already holding the name, in the sentence
//! naming that router's id. The rule is read in that form, over the same set of names and
//! second-request shapes and with the same no-write assertions, by
//! `prompt_router_name_collision_is_a_conflict`, which replaces this suite.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
