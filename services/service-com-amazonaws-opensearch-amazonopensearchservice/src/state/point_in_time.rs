// SPDX-License-Identifier: CC0-1.0

//! The POINT-IN-TIME readers a domain's cluster holds open: the view of its indexes a client
//! froze, and the searches taken against that view rather than against the indexes as they
//! stand.
//!
//! "A point in time (PIT) is a lightweight view of the state of the data as it existed when
//! initiated": a client opens one over the indexes it is about to walk, every search carrying
//! that reader's id is answered from the documents those indexes held WHEN IT WAS OPENED, and
//! the reader is closed when the client is finished with it or when its keep-alive runs out.
//!
//! So a walk paged with `search_after` over a reader is isolated from concurrent writing: a
//! document written after the reader was opened is in no page of it, and every document it
//! froze stays in the walk for as long as the reader lives — whatever the live index does to
//! that document meanwhile. That is what makes paging a changing index consistent, and is the
//! difference between a reader and re-running the query.
//!
//! What a reader holds is the DOCUMENTS it froze, per index ([`PointInTime::frozen`]) — each
//! as the view that index's last refresh published at the instant the reader was opened — so
//! a search through it is answered from that view and not from the indexes as they stand. A
//! write, an overwrite or a DELETE taken on the live index afterwards reaches no page of the
//! walk: the pages a client walks are the segments the open froze, which is what makes a long
//! walk, a reindex or a consistent export read one stable set.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use super::index_refresh::Searchable;
use super::Domain;

/// How many point-in-time readers one domain may hold open before an open is refused.
///
/// The emulator's OWN bound on what the readers a client opens may cost this process: every
/// open reader holds the documents it froze until it is closed, so their number is a constant
/// rather than how many readers a client opens.
pub const READER_QUOTA: usize = 20;

/// How many documents ONE reader may freeze — the documents one index of this emulator may
/// hold ([`super::ingest::INDEX_DOCUMENT_QUOTA`]), for the same reason.
pub const MAX_FROZEN_DOCUMENTS: usize = super::ingest::INDEX_DOCUMENT_QUOTA;

/// How many bytes of document ONE reader may freeze, for the same reason again — and it is
/// the bound that CAPS what the readers a client opens may cost, because the count above
/// bounds the product of two caller-chosen factors only as loosely as the largest document
/// this cluster takes in ([`super::ingest::MAX_DOCUMENT_BYTES`]) allows.
///
/// A view is frozen by VALUE, so a reader holds its own copy of every document it froze: the
/// bytes a client can hold open are otherwise its own to choose, by writing large documents
/// and opening a reader per view it wants. Far above what any view of this emulator's own
/// bounded indexes needs, and finite, so the cost of a reader is a constant of this process.
pub const MAX_FROZEN_BYTES: usize = 32 * 1024 * 1024;

/// The longest keep-alive a reader is held for, whatever a request asks for: the same kind of
/// ceiling a scroll context is held to ([`super::scrolls::MAX_SCROLL_KEEP_ALIVE`]).
pub const MAX_READER_KEEP_ALIVE: Duration = super::scrolls::MAX_SCROLL_KEEP_ALIVE;

/// ONE document as a reader froze it: the revision of it a search of its index saw when the
/// reader was opened.
///
/// Held by VALUE rather than read from the index when a page is served, because that is what
/// a frozen view IS: the document the open saw stays answerable to the reader's walk after
/// the live index has moved on from it — overwritten with another revision, or deleted
/// outright — exactly as the segments a real reader pins do.
#[derive(Debug, Clone)]
pub struct FrozenDocument {
    /// The document's `_id`.
    pub id: String,
    /// The `_source` the searchable view held for it when the reader was opened.
    pub source: ::serde_json::Value,
    /// The `_version` that source was written under, which is what a hit reports.
    pub version: u64,
    /// The `_routing` the write that stored it named, which decides the shard it sits on;
    /// `None` for a document routed by its id.
    pub routing: Option<String>,
}

impl FrozenDocument {
    /// This frozen document as a search of it reads one — the same shape the live searchable
    /// view hands the scan, so a page served from a reader and one served from an index are
    /// built by one code path.
    #[must_use]
    pub fn searchable(&self) -> Searchable<'_> {
        Searchable {
            id: self.id.as_str(),
            source: &self.source,
            version: self.version,
            routing: self.routing.as_deref(),
        }
    }
}

/// One point-in-time reader: the documents it froze, and when the clock closes it.
#[derive(Debug, Clone)]
pub struct PointInTime {
    /// The `pit_id` the cluster minted for it, which is how a search names it.
    pub pit_id: String,
    /// The documents it froze, keyed by the index holding them and in that index's own id
    /// order: the whole of what a search through this reader may see.
    pub frozen: BTreeMap<String, Vec<FrozenDocument>>,
    /// When it was opened, which `creation_time` reports.
    pub created_at: SystemTime,
    /// The keep-alive the last request that touched it asked for, which a listing reports.
    pub keep_alive: Duration,
    /// When the clock closes it.
    pub expires_at: SystemTime,
}

impl PointInTime {
    /// The documents of `index_name` this reader froze, as a search reads them — the WHOLE
    /// hit set a search through this reader may consider for that index, in id order.
    ///
    /// An index the reader did not freeze contributes nothing: a search through a reader sees
    /// the view the open took and no other, so an index created after the open is not in it.
    pub fn searchable(&self, index_name: &str) -> impl Iterator<Item = Searchable<'_>> {
        self.frozen
            .get(index_name)
            .into_iter()
            .flatten()
            .map(FrozenDocument::searchable)
    }

    /// How many documents it froze in all.
    #[must_use]
    pub fn frozen_documents(&self) -> usize {
        self.frozen.values().map(Vec::len).sum()
    }

    /// Hold this reader open for `keep_alive` from `now`, which is what a request naming it
    /// asks for.
    pub fn held_for(&mut self, now: SystemTime, keep_alive: Duration) {
        self.keep_alive = keep_alive.min(MAX_READER_KEEP_ALIVE);
        self.expires_at = now.checked_add(self.keep_alive).unwrap_or(now);
    }
}

impl Domain {
    /// Close the point-in-time readers whose keep-alive has run out by `now`.
    ///
    /// The only write a reporting call makes about this domain's readers, and it writes only
    /// what was already owed at the same instant had nobody called.
    pub(crate) fn settle_readers(&mut self, now: SystemTime) {
        self.readers.retain(|_, reader| now < reader.expires_at);
    }

    /// Freeze the documents the indexes `named` hold now, for a reader being opened over
    /// them.
    ///
    /// The documents a SEARCH of those indexes sees are what is frozen — the view each
    /// index's last refresh published ([`super::index_refresh`]) — because that is the view a
    /// search through the reader is answered from. Each is taken by VALUE
    /// ([`FrozenDocument`]), so what the reader answers cannot be changed by a later write to
    /// the live index.
    pub fn frozen_documents(&self, named: &[&str]) -> BTreeMap<String, Vec<FrozenDocument>> {
        let mut frozen: BTreeMap<String, Vec<FrozenDocument>> = BTreeMap::new();
        let mut taken = 0_usize;
        let mut bytes = 0_usize;
        for index in named.iter().filter_map(|name| self.indexes.get(*name)) {
            let documents = frozen.entry(index.index_name.clone()).or_default();
            for searchable in index.searchable() {
                bytes = bytes.saturating_add(frozen_bytes(searchable.source));
                if taken >= MAX_FROZEN_DOCUMENTS || bytes > MAX_FROZEN_BYTES {
                    return frozen;
                }
                taken = taken.saturating_add(1);
                documents.push(FrozenDocument {
                    id: searchable.id.to_string(),
                    source: searchable.source.clone(),
                    version: searchable.version,
                    routing: searchable.routing.map(str::to_string),
                });
            }
        }
        frozen
    }
}

/// How many bytes freezing `source` costs this process, charged against
/// [`MAX_FROZEN_BYTES`]: the bytes the document occupies as it is written and read.
///
/// A value that cannot be rendered is charged the whole budget, so it cannot be frozen for
/// free.
fn frozen_bytes(source: &::serde_json::Value) -> usize {
    ::serde_json::to_vec(source).map_or(usize::MAX, |rendered| rendered.len())
}
