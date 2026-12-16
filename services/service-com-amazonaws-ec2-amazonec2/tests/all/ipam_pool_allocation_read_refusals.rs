// SPDX-License-Identifier: CC0-1.0

//! Intentionally EMPTY: the page-size rule this file once asserted for the per-pool read of an
//! IPAM pool's allocations is asserted by
//! `a_page_size_outside_the_published_range_is_refused_in_this_surfaces_sentence` in
//! [`super::get_ipam_pool_allocations`], over a wider set of page sizes and against the same
//! sentence, so a second copy would only re-assert it.
//!
//! The file is left here rather than removed because the issue-fixing tools cannot delete a
//! file; it declares no test and compiles to an empty module.
