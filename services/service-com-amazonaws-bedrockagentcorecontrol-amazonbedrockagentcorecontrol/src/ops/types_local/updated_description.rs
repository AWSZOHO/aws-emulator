// SPDX-License-Identifier: CC0-1.0

//! The PATCH rule the `UpdatedDescription` wrapper carries, as one function every
//! operation that takes the wrapper applies.
//!
//! WHY THIS MODULE EXISTS. `UpdatedDescription` is a modelled shape, so its declaration is
//! rendered into `types/shared_types.rs`, which carries `@generated` and is rewritten from
//! the model by every model refresh — an inherent method added beside the declaration there
//! is dropped by the next one. An inherent impl does not have to live in the module that
//! declares the type, only in the same crate, so the rule lives here, in a module the
//! generator does not write, and every `crate::ops::types::UpdatedDescription` carries it.

use crate::ops::types::UpdatedDescription;

impl UpdatedDescription {
    /// The description a resource holds after this wrapper was applied to the one it held.
    ///
    /// The wrapper's own rule: a request that sends the wrapper WITH a value replaces the
    /// description with that value, and a wrapper that carries no value applies nothing, so
    /// the resource keeps the description it already held. A request that sends no wrapper
    /// at all never reaches here — the caller applies this only for a wrapper the request
    /// carried, which is what leaves the description unchanged when the member is absent.
    ///
    /// Args:
    ///     current: The description the resource holds now, if any.
    ///
    /// Returns:
    ///     The description the resource holds after the wrapper is applied.
    pub fn patched(&self, current: Option<String>) -> Option<String> {
        self.optional_value.clone().or(current)
    }
}
