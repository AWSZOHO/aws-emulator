// SPDX-License-Identifier: CC0-1.0

//! Why this service serves NO route for a catalog entry's portal icon.
//!
//! `DisplayData$IconUrl` is the address of a published ASSET of the application-provider catalog
//! (`crate::state::provider_icon_url`): the catalog's own icons, published by the service that
//! owns the catalog on its own static asset host, under the asset id the catalog records for the
//! entry. The address is therefore data OF the entry — the same address on every read, in every
//! Region and on every run — and not an address of this emulator: this service holds no artwork
//! for an AWS-owned catalog entry, mints no address of its own for one, and so claims no route
//! for the fetch a portal makes next.
//!
//! That is a deliberate boundary rather than an omission, and it is the reason this module holds
//! documentation and no operation. Every surface this service DOES serve is a modelled operation,
//! resolved through the generated routing table and admitted through the framework's own front
//! door, which is what verifies its caller; nothing is served at an address this service never
//! published.
