// SPDX-License-Identifier: CC0-1.0

//! Retired: the cases this suite drove live in
//! `crate::a_call_omitting_the_idempotency_token_is_served`, which is where the rule about this
//! service's idempotency token lives — the member is optional on every input that declares it,
//! so a call stating it not at all is SERVED and mints its resource once, idempotent on
//! nothing.
//!
//! The payload table this suite drove — a create carrying nothing but the required member, a
//! description, tags, a storage configuration at each published retention bound, and the
//! published bounds of the name grammar — is there too;
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and what a create refused for one leaves behind; and
//! `crate::a_refused_create_joins_no_enumeration` keeps what a create refused in any of this
//! service's modelled classes leaves for a later read of the collection it would have joined.
