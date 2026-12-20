// SPDX-License-Identifier: CC0-1.0

//! Retired: the cases this suite drove live in `crate::an_idempotency_token_is_required`, which
//! is where the rule about this service's idempotency token lives — recorded behaviour requires
//! the member on the wire on every input that declares it, so a call stating it not at all is
//! REFUSED and writes nothing.
//!
//! The payload table this suite drove — a create carrying nothing but the required member, a
//! description, tags, a storage configuration at each published retention bound, and the
//! published bounds of the name grammar — is there too;
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and what a create refused for one leaves behind; and
//! `crate::a_refused_create_joins_no_enumeration` keeps what a create refused in any of this
//! service's modelled classes leaves for a later read of the collection it would have joined.
