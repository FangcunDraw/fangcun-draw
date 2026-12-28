//! Favourites and one to five ratings of AI generation results (E106,
//! issue #422).
//!
//! A result card can be starred and rated from one to five. This module is
//! the pure logic behind both: [`FavoriteStore`] keeps a favourite flag and
//! an optional rating for each result id, answers filtered and ordered lists
//! of ids, and offers a versioned, strict export and import for persistence.
//!
//! The store never holds or changes a result: an entry is an id plus a flag
//! and a rating, nothing else. Rating a result therefore cannot alter the
//! picture, the prompt or any other part of the result data, and a favourite
//! travels with the document instead of leaving the machine.
//!
//! Nothing here touches the interface, the language table, the file system,
//! the environment, the clock, a thread or the network, so it compiles for
//! wasm32 and is tested on its own.
//!
//! What it offers:
//! - [`FavoriteStore`]: the store. [`FavoriteStore::set_favorite`] and
//!   [`FavoriteStore::toggle_favorite`] report the flag the store holds
//!   afterwards, [`FavoriteStore::set_rating`] and
//!   [`FavoriteStore::clear_rating`] keep the rating independent of the
//!   flag, [`FavoriteStore::entry`] and [`FavoriteStore::remove`] work on an
//!   id the store holds, [`FavoriteStore::entries`],
//!   [`FavoriteStore::select`] and [`FavoriteStore::select_ids`] list ids in
//!   one deterministic order, and [`FavoriteStore::export_json`] and
//!   [`FavoriteStore::import_json`] persist the store.
//! - [`FavoriteEntry`]: one id with its flag and its rating.
//! - [`FavoriteFilter`]: which entries a filter call returns.
//! - [`FavoriteError`]: the typed refusal, each with a unique stable
//!   snake_case [`FavoriteError::code`], an English
//!   [`Display`](std::fmt::Display) message that never repeats the input,
//!   and [`std::error::Error`].
//!
//! Rules the store keeps:
//! - A rating is a whole number from [`MIN_RATING`] to [`MAX_RATING`]. Zero
//!   and anything above [`MAX_RATING`] is refused, and
//!   [`FavoriteStore::clear_rating`] takes a rating away again.
//! - The rating and the favourite flag are independent: changing one never
//!   changes the other.
//! - An entry always holds something. An id whose flag is false and whose
//!   rating is gone is taken out, so the store never fills up with empty
//!   entries, and an import that lists such an entry is refused.
//! - Every id is checked before anything is stored: it is not empty, not
//!   longer than [`MAX_ID_BYTES`] bytes and holds no control character.
//! - The order of every list is the same: favourites first, then the higher
//!   rating, then the smaller id. An id without a rating counts as zero.
//! - Everything is bounded: at most [`MAX_ENTRIES`] ids, an import document
//!   of at most [`MAX_JSON_BYTES`] bytes and [`MAX_NESTING_DEPTH`] nesting
//!   levels, and at most [`MAX_FILTER_RESULTS`] ids out of one filter call.
//! - An import is read whole into a new store and only then swapped in, so a
//!   refused document leaves the store exactly as it was.
//!
//! See `docs/fangcun/e106-result-favorites.md`.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value;

/// The only document version this build writes and reads.
pub const FAVORITES_VERSION: u64 = 1;

/// The smallest rating a result may carry.
pub const MIN_RATING: u8 = 1;

/// The largest rating a result may carry.
pub const MAX_RATING: u8 = 5;

/// The most ids the store keeps. A new id is refused once the store holds
/// this many; an id the store holds already always takes a change.
pub const MAX_ENTRIES: usize = 256;

/// The longest id the store accepts, in bytes.
pub const MAX_ID_BYTES: usize = 64;

/// The longest document [`FavoriteStore::import_json`] accepts, in bytes.
/// A store of [`MAX_ENTRIES`] ids of [`MAX_ID_BYTES`] bytes each, every one
/// of them holding the two characters that need an escape, still writes a
/// shorter document than this.
pub const MAX_JSON_BYTES: usize = 65_536;

/// The deepest nesting [`FavoriteStore::import_json`] accepts. The format
/// nests three levels, so anything deeper is refused before it is parsed,
/// which keeps a hostile document from driving the JSON reader into deep
/// recursion.
pub const MAX_NESTING_DEPTH: usize = 8;

/// The most ids one filter call returns, whatever limit the caller asks
/// for.
pub const MAX_FILTER_RESULTS: usize = 128;

/// The fields a version 1 document may carry at its top level.
const ALLOWED_FIELDS: [&str; 2] = ["version", "entries"];

/// The fields one entry of a version 1 document may carry.
const ALLOWED_ENTRY_FIELDS: [&str; 3] = ["id", "favorite", "rating"];

/// The flag and the rating of one id, as the store keeps them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
struct Mark {
    /// Whether the result is starred.
    favorite: bool,
    /// The rating of the result, `None` when it carries none.
    rating: Option<u8>,
}

/// One result id with its favourite flag and its rating.
///
/// This is the whole of what the store knows about a result: the id, the
/// flag and the rating. No part of the result data itself is held here.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FavoriteEntry {
    /// The id of the result the entry belongs to.
    pub id: String,
    /// Whether the result is starred.
    pub favorite: bool,
    /// The rating of the result, `None` when it carries none.
    pub rating: Option<u8>,
}

/// Which entries a filter call returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FavoriteFilter {
    /// Every entry the store holds.
    All,
    /// Only the entries whose flag is set.
    FavoritesOnly,
    /// Only the entries whose rating is at least this one.
    MinRating(u8),
    /// Only the starred entries whose rating is at least this one.
    FavoritesWithMinRating(u8),
}

/// Why a rating, an id or a document was refused.
///
/// Every variant carries a unique stable snake_case [`FavoriteError::code`]
/// and a fixed English message that never repeats the refused input, so a
/// long or hostile document cannot reach a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FavoriteError {
    /// A rating was zero or above [`MAX_RATING`], or was not a whole
    /// number.
    RatingOutOfRange,
    /// An id was empty or longer than [`MAX_ID_BYTES`] bytes.
    InvalidId,
    /// An id held a control character.
    ForbiddenCharacter,
    /// A new id was asked for while the store already holds
    /// [`MAX_ENTRIES`] ids, or a document listed more entries than that.
    TooManyEntries,
    /// The store holds no entry for the id.
    UnknownId,
    /// A document listed the same id twice.
    DuplicateId,
    /// A document listed an entry that holds neither a favourite nor a
    /// rating.
    EmptyEntry,
    /// The document is not valid JSON text.
    MalformedDocument,
    /// The document is longer than [`MAX_JSON_BYTES`].
    DocumentTooLarge,
    /// The document nests deeper than [`MAX_NESTING_DEPTH`].
    DocumentTooDeep,
    /// The top level of the document is not a JSON object.
    NotAnObject,
    /// The document carries a field version 1 does not know.
    UnknownField,
    /// The document lacks a field version 1 requires.
    MissingField,
    /// A field of the document has the wrong JSON type.
    WrongType,
    /// The version of the document is not the one this build reads.
    UnsupportedVersion,
}

impl FavoriteError {
    /// Every error, in declaration order, for tests and documentation.
    pub const ALL: [FavoriteError; 15] = [
        FavoriteError::RatingOutOfRange,
        FavoriteError::InvalidId,
        FavoriteError::ForbiddenCharacter,
        FavoriteError::TooManyEntries,
        FavoriteError::UnknownId,
        FavoriteError::DuplicateId,
        FavoriteError::EmptyEntry,
        FavoriteError::MalformedDocument,
        FavoriteError::DocumentTooLarge,
        FavoriteError::DocumentTooDeep,
        FavoriteError::NotAnObject,
        FavoriteError::UnknownField,
        FavoriteError::MissingField,
        FavoriteError::WrongType,
        FavoriteError::UnsupportedVersion,
    ];

    /// The error as a stable snake_case code, for the interface and tests.
    pub fn code(&self) -> &'static str {
        match self {
            FavoriteError::RatingOutOfRange => "rating_out_of_range",
            FavoriteError::InvalidId => "invalid_id",
            FavoriteError::ForbiddenCharacter => "forbidden_character",
            FavoriteError::TooManyEntries => "too_many_entries",
            FavoriteError::UnknownId => "unknown_id",
            FavoriteError::DuplicateId => "duplicate_id",
            FavoriteError::EmptyEntry => "empty_entry",
            FavoriteError::MalformedDocument => "malformed_document",
            FavoriteError::DocumentTooLarge => "document_too_large",
            FavoriteError::DocumentTooDeep => "document_too_deep",
            FavoriteError::NotAnObject => "not_an_object",
            FavoriteError::UnknownField => "unknown_field",
            FavoriteError::MissingField => "missing_field",
            FavoriteError::WrongType => "wrong_type",
            FavoriteError::UnsupportedVersion => "unsupported_version",
        }
    }
}

impl fmt::Display for FavoriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            FavoriteError::RatingOutOfRange => {
                "the rating must be a whole number from 1 to 5"
            }
            FavoriteError::InvalidId => {
                "the result id is empty or longer than the allowed length"
            }
            FavoriteError::ForbiddenCharacter => {
                "the result id holds a control character"
            }
            FavoriteError::TooManyEntries => {
                "the store already holds the most entries it may keep"
            }
            FavoriteError::UnknownId => "the store holds no entry for this result id",
            FavoriteError::DuplicateId => "the document lists the same result id twice",
            FavoriteError::EmptyEntry => {
                "a document entry holds neither a favourite nor a rating"
            }
            FavoriteError::MalformedDocument => "the favourites document is not valid JSON",
            FavoriteError::DocumentTooLarge => {
                "the favourites document is larger than the allowed size"
            }
            FavoriteError::DocumentTooDeep => {
                "the favourites document is nested too deeply"
            }
            FavoriteError::NotAnObject => "the favourites document is not a JSON object",
            FavoriteError::UnknownField => {
                "the favourites document carries an unknown field"
            }
            FavoriteError::MissingField => {
                "the favourites document is missing a required field"
            }
            FavoriteError::WrongType => {
                "a field of the favourites document has the wrong type"
            }
            FavoriteError::UnsupportedVersion => {
                "the favourites document version is not supported"
            }
        };
        f.write_str(text)
    }
}

impl std::error::Error for FavoriteError {}

/// The favourite flag and the rating of every result the user marked.
///
/// The store holds ids and marks only. It never holds the result data, so
/// nothing done here can change a picture, a prompt or any other part of a
/// result.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FavoriteStore {
    marks: BTreeMap<String, Mark>,
}

impl FavoriteStore {
    /// An empty store.
    pub fn new() -> FavoriteStore {
        FavoriteStore::default()
    }

    /// How many ids the store holds.
    pub fn len(&self) -> usize {
        self.marks.len()
    }

    /// Whether the store holds no id.
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// Whether the store holds an entry for this id.
    pub fn contains(&self, id: &str) -> bool {
        self.marks.contains_key(id)
    }

    /// Whether the id is starred. An id the store does not hold is not.
    pub fn is_favorite(&self, id: &str) -> bool {
        self.mark_of(id).favorite
    }

    /// The rating of the id, `None` when it carries none or when the store
    /// does not hold it.
    pub fn rating(&self, id: &str) -> Option<u8> {
        self.mark_of(id).rating
    }

    /// The entry of an id the store holds.
    ///
    /// An id that is empty, longer than [`MAX_ID_BYTES`] bytes or holds a
    /// control character is refused, and so is an id the store does not hold
    /// ([`FavoriteError::UnknownId`]).
    pub fn entry(&self, id: &str) -> Result<FavoriteEntry, FavoriteError> {
        check_id(id)?;
        let mark = self.marks.get(id).ok_or(FavoriteError::UnknownId)?;
        Ok(FavoriteEntry {
            id: id.to_string(),
            favorite: mark.favorite,
            rating: mark.rating,
        })
    }

    /// Star or unstar an id and report the flag the store holds afterwards.
    ///
    /// Setting the flag the id already has changes nothing, so the call is
    /// safe to repeat. A new id is refused when the store already holds
    /// [`MAX_ENTRIES`] ids, and the rating of the id is never touched.
    pub fn set_favorite(&mut self, id: &str, favorite: bool) -> Result<bool, FavoriteError> {
        check_id(id)?;
        self.room_for(id)?;
        let mut mark = self.mark_of(id);
        mark.favorite = favorite;
        self.write_mark(id, mark);
        Ok(favorite)
    }

    /// Turn the flag of an id around and report the flag the store holds
    /// afterwards.
    ///
    /// Two calls come back to the flag the id had. An id the store does not
    /// hold is starred, so the call may be refused with
    /// [`FavoriteError::TooManyEntries`] when the store is full.
    pub fn toggle_favorite(&mut self, id: &str) -> Result<bool, FavoriteError> {
        let next = !self.is_favorite(id);
        self.set_favorite(id, next)
    }

    /// Give an id the rating `rating`, which must be from [`MIN_RATING`] to
    /// [`MAX_RATING`].
    ///
    /// A rating outside that range is refused and nothing is stored. The
    /// favourite flag of the id is never touched.
    pub fn set_rating(&mut self, id: &str, rating: u8) -> Result<(), FavoriteError> {
        check_id(id)?;
        check_rating(rating)?;
        self.room_for(id)?;
        let mut mark = self.mark_of(id);
        mark.rating = Some(rating);
        self.write_mark(id, mark);
        Ok(())
    }

    /// Take the rating of an id away.
    ///
    /// The favourite flag of the id stays as it is. An id that holds a
    /// rating only is taken out of the store; an id the store does not hold
    /// is accepted and changes nothing, so the call is safe to repeat.
    pub fn clear_rating(&mut self, id: &str) -> Result<(), FavoriteError> {
        check_id(id)?;
        let mut mark = self.mark_of(id);
        mark.rating = None;
        self.write_mark(id, mark);
        Ok(())
    }

    /// Take the entry of an id out of the store.
    ///
    /// An id the store does not hold is refused with
    /// [`FavoriteError::UnknownId`] and the store stays as it was.
    pub fn remove(&mut self, id: &str) -> Result<(), FavoriteError> {
        check_id(id)?;
        if self.marks.remove(id).is_none() {
            return Err(FavoriteError::UnknownId);
        }
        Ok(())
    }

    /// Take every entry out of the store.
    pub fn clear(&mut self) {
        self.marks.clear();
    }

    /// Every entry the store holds, in the canonical order: favourites
    /// first, then the higher rating, then the smaller id.
    pub fn entries(&self) -> Vec<FavoriteEntry> {
        let mut out: Vec<FavoriteEntry> = Vec::with_capacity(self.marks.len());
        for (id, mark) in &self.marks {
            out.push(FavoriteEntry {
                id: id.clone(),
                favorite: mark.favorite,
                rating: mark.rating,
            });
        }
        out.sort_by(entry_order);
        out
    }

    /// The entries `filter` keeps, in the canonical order, at most `limit`
    /// of them and never more than [`MAX_FILTER_RESULTS`].
    ///
    /// A filter that carries a minimum rating outside [`MIN_RATING`] and
    /// [`MAX_RATING`] is refused with [`FavoriteError::RatingOutOfRange`]
    /// and nothing is returned. A limit larger than the bound is cut down
    /// to the bound, so the count is always bounded.
    pub fn select(
        &self,
        filter: FavoriteFilter,
        limit: usize,
    ) -> Result<Vec<FavoriteEntry>, FavoriteError> {
        let (favorites_only, minimum) = match filter {
            FavoriteFilter::All => (false, 0u8),
            FavoriteFilter::FavoritesOnly => (true, 0u8),
            FavoriteFilter::MinRating(value) => {
                check_rating(value)?;
                (false, value)
            }
            FavoriteFilter::FavoritesWithMinRating(value) => {
                check_rating(value)?;
                (true, value)
            }
        };
        let mut out: Vec<FavoriteEntry> = Vec::new();
        for entry in self.entries() {
            if favorites_only && !entry.favorite {
                continue;
            }
            if minimum > 0 && !entry.rating.is_some_and(|rating| rating >= minimum) {
                continue;
            }
            out.push(entry);
        }
        out.truncate(limit.min(MAX_FILTER_RESULTS));
        Ok(out)
    }

    /// The ids `filter` keeps, in the order [`FavoriteStore::select`] gives.
    pub fn select_ids(
        &self,
        filter: FavoriteFilter,
        limit: usize,
    ) -> Result<Vec<String>, FavoriteError> {
        Ok(self
            .select(filter, limit)?
            .into_iter()
            .map(|entry| entry.id)
            .collect())
    }

    /// The version 1 document of the store:
    /// `{"version":1,"entries":[{"id":"...","favorite":true,"rating":4}]}`.
    ///
    /// The two top level fields and the three fields of every entry are
    /// always written, in this order, and the entries come in the canonical
    /// order, so the same store always writes the same text. The rating of
    /// an entry is `null` when it carries none. Every number written is one
    /// this module accepted, so the text is always shorter than
    /// [`MAX_JSON_BYTES`].
    pub fn export_json(&self) -> String {
        let entries = self.entries();
        let mut parts: Vec<String> = Vec::with_capacity(entries.len());
        for entry in &entries {
            parts.push(entry_text(entry));
        }
        format!(
            "{{\"version\":{},\"entries\":[{}]}}",
            FAVORITES_VERSION,
            parts.join(",")
        )
    }

    /// Read a version 1 document written by [`FavoriteStore::export_json`].
    ///
    /// The reading is strict. A document longer than [`MAX_JSON_BYTES`],
    /// nested deeper than [`MAX_NESTING_DEPTH`], not valid JSON, not an
    /// object, carrying an unknown field, lacking a field, with a field of
    /// the wrong type, with another version, with a rating that is not a
    /// whole number from [`MIN_RATING`] to [`MAX_RATING`], with an id that
    /// is empty, too long or holds a control character, with the same id
    /// twice, with an entry that holds neither a favourite nor a rating, or
    /// with more entries than [`MAX_ENTRIES`] is refused.
    ///
    /// The document is read into a new store and only a document that
    /// passed every check is swapped in, so a refused document leaves this
    /// store exactly as it was and nothing is ever applied in part.
    pub fn import_json(&mut self, text: &str) -> Result<(), FavoriteError> {
        if text.len() > MAX_JSON_BYTES {
            return Err(FavoriteError::DocumentTooLarge);
        }
        if nesting_depth(text) > MAX_NESTING_DEPTH {
            return Err(FavoriteError::DocumentTooDeep);
        }
        let value: Value =
            serde_json::from_str(text).map_err(|_| FavoriteError::MalformedDocument)?;
        let object = value.as_object().ok_or(FavoriteError::NotAnObject)?;
        for key in object.keys() {
            if !ALLOWED_FIELDS.contains(&key.as_str()) {
                return Err(FavoriteError::UnknownField);
            }
        }
        let version_field = object.get("version").ok_or(FavoriteError::MissingField)?;
        if !version_field.is_number() {
            return Err(FavoriteError::WrongType);
        }
        let version = version_field
            .as_u64()
            .ok_or(FavoriteError::UnsupportedVersion)?;
        if version != FAVORITES_VERSION {
            return Err(FavoriteError::UnsupportedVersion);
        }
        let entries_field = object.get("entries").ok_or(FavoriteError::MissingField)?;
        let items = entries_field.as_array().ok_or(FavoriteError::WrongType)?;
        if items.len() > MAX_ENTRIES {
            return Err(FavoriteError::TooManyEntries);
        }

        // Everything is read and checked into a new store first; only a
        // document that passed every check is swapped in.
        let mut candidate: BTreeMap<String, Mark> = BTreeMap::new();
        for item in items {
            let entry_object = item.as_object().ok_or(FavoriteError::WrongType)?;
            for key in entry_object.keys() {
                if !ALLOWED_ENTRY_FIELDS.contains(&key.as_str()) {
                    return Err(FavoriteError::UnknownField);
                }
            }
            let id_field = entry_object.get("id").ok_or(FavoriteError::MissingField)?;
            let id = id_field.as_str().ok_or(FavoriteError::WrongType)?;
            let favorite_field = entry_object
                .get("favorite")
                .ok_or(FavoriteError::MissingField)?;
            let favorite = favorite_field.as_bool().ok_or(FavoriteError::WrongType)?;
            let rating_field = entry_object
                .get("rating")
                .ok_or(FavoriteError::MissingField)?;
            let rating = read_rating(rating_field)?;
            check_id(id)?;
            if !favorite && rating.is_none() {
                return Err(FavoriteError::EmptyEntry);
            }
            if candidate
                .insert(id.to_string(), Mark { favorite, rating })
                .is_some()
            {
                return Err(FavoriteError::DuplicateId);
            }
        }
        self.marks = candidate;
        Ok(())
    }

    /// The mark of an id, or the empty mark when the store holds none.
    fn mark_of(&self, id: &str) -> Mark {
        match self.marks.get(id) {
            Some(mark) => *mark,
            None => Mark::default(),
        }
    }

    /// Refuse a new id when the store is full. An id the store holds
    /// already always fits.
    fn room_for(&self, id: &str) -> Result<(), FavoriteError> {
        if self.marks.contains_key(id) || self.marks.len() < MAX_ENTRIES {
            Ok(())
        } else {
            Err(FavoriteError::TooManyEntries)
        }
    }

    /// Put a mark into the store, or take the id out when the mark holds
    /// neither a favourite nor a rating.
    fn write_mark(&mut self, id: &str, mark: Mark) {
        if mark.favorite || mark.rating.is_some() {
            self.marks.insert(id.to_string(), mark);
        } else {
            self.marks.remove(id);
        }
    }
}

/// The order of every list the store hands out: favourites first, then the
/// higher rating, then the smaller id. An entry without a rating counts as
/// zero.
fn entry_order(left: &FavoriteEntry, right: &FavoriteEntry) -> std::cmp::Ordering {
    right
        .favorite
        .cmp(&left.favorite)
        .then_with(|| {
            right
                .rating
                .unwrap_or_default()
                .cmp(&left.rating.unwrap_or_default())
        })
        .then_with(|| left.id.cmp(&right.id))
}

/// The text of one entry of a document.
fn entry_text(entry: &FavoriteEntry) -> String {
    let rating = match entry.rating {
        Some(value) => value.to_string(),
        None => String::from("null"),
    };
    format!(
        "{{\"id\":\"{}\",\"favorite\":{},\"rating\":{}}}",
        escape_text(&entry.id),
        entry.favorite,
        rating
    )
}

/// The text of an id inside a document. Only the quote and the backslash
/// need an escape here: a control character never reaches this point,
/// because every id was checked before it went into the store.
fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            _ => out.push(ch),
        }
    }
    out
}

/// The rating of one entry of a document: `null` becomes `None`, a whole
/// number from [`MIN_RATING`] to [`MAX_RATING`] becomes `Some`, and any
/// other number is out of range. Anything that is not a number at all is a
/// type error.
fn read_rating(field: &Value) -> Result<Option<u8>, FavoriteError> {
    if field.is_null() {
        return Ok(None);
    }
    if !field.is_number() {
        return Err(FavoriteError::WrongType);
    }
    let Some(value) = field.as_u64() else {
        return Err(FavoriteError::RatingOutOfRange);
    };
    if !(u64::from(MIN_RATING)..=u64::from(MAX_RATING)).contains(&value) {
        return Err(FavoriteError::RatingOutOfRange);
    }
    match u8::try_from(value) {
        Ok(rating) => Ok(Some(rating)),
        Err(_) => Err(FavoriteError::RatingOutOfRange),
    }
}

/// Refuse an id that is empty, longer than [`MAX_ID_BYTES`] bytes or holds
/// a control character.
fn check_id(id: &str) -> Result<(), FavoriteError> {
    if id.is_empty() || id.len() > MAX_ID_BYTES {
        return Err(FavoriteError::InvalidId);
    }
    if id.chars().any(|ch| ch.is_control()) {
        return Err(FavoriteError::ForbiddenCharacter);
    }
    Ok(())
}

/// Refuse a rating outside [`MIN_RATING`] and [`MAX_RATING`].
fn check_rating(rating: u8) -> Result<(), FavoriteError> {
    if (MIN_RATING..=MAX_RATING).contains(&rating) {
        Ok(())
    } else {
        Err(FavoriteError::RatingOutOfRange)
    }
}

/// The deepest nesting of the JSON text, counting the brackets outside
/// strings. Used to refuse a document before it is parsed.
fn nesting_depth(text: &str) -> usize {
    let mut depth = 0usize;
    let mut deepest = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for byte in text.bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'[' | b'{' => {
                depth += 1;
                if depth > deepest {
                    deepest = depth;
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version 1 document with the given raw entry texts.
    fn doc(version: &str, entries: &str) -> String {
        format!("{{\"version\":{version},\"entries\":[{entries}]}}")
    }

    /// One entry of a document, with the given raw field texts.
    fn entry(id: &str, favorite: &str, rating: &str) -> String {
        format!("{{\"id\":\"{id}\",\"favorite\":{favorite},\"rating\":{rating}}}")
    }

    /// The store read from a document that must be accepted.
    fn imported(text: &str) -> FavoriteStore {
        let mut store = FavoriteStore::new();
        match store.import_json(text) {
            Ok(()) => store,
            Err(error) => panic!("the document should be accepted, got {error}"),
        }
    }

    /// The ids a filter must return.
    fn ids(store: &FavoriteStore, filter: FavoriteFilter, limit: usize) -> Vec<String> {
        match store.select_ids(filter, limit) {
            Ok(list) => list,
            Err(error) => panic!("the filter should be accepted, got {error}"),
        }
    }

    /// The five entries the filter tests use: `a` starred and rated 3, `b`
    /// not starred and rated 5, `c` starred with no rating, `d` not starred
    /// and rated 1, `e` starred and rated 3.
    fn fixture() -> FavoriteStore {
        let mut store = FavoriteStore::new();
        assert_eq!(store.set_favorite("a", true), Ok(true));
        assert_eq!(store.set_rating("a", 3), Ok(()));
        assert_eq!(store.set_rating("b", 5), Ok(()));
        assert_eq!(store.set_favorite("c", true), Ok(true));
        assert_eq!(store.set_rating("d", 1), Ok(()));
        assert_eq!(store.set_favorite("e", true), Ok(true));
        assert_eq!(store.set_rating("e", 3), Ok(()));
        store
    }

    #[test]
    fn an_empty_store_holds_nothing() {
        let store = FavoriteStore::new();
        assert_eq!(store, FavoriteStore::default());
        assert_eq!(store.len(), 0);
        assert!(store.is_empty());
        assert!(!store.contains("a"));
        assert!(!store.is_favorite("a"));
        assert_eq!(store.rating("a"), None);
        assert!(store.entries().is_empty());
        assert_eq!(store.export_json(), "{\"version\":1,\"entries\":[]}");
        assert_eq!(
            store.select(FavoriteFilter::All, usize::MAX).map(|list| list.len()),
            Ok(0)
        );
        assert!(ids(&store, FavoriteFilter::FavoritesOnly, 10).is_empty());
        // The document of an empty store reads back as an empty store.
        let read = imported(&store.export_json());
        assert!(read.is_empty());
        assert_eq!(read.len(), 0);
    }

    #[test]
    fn a_rating_must_be_a_whole_number_from_one_to_five() {
        assert_eq!(MIN_RATING, 1);
        assert_eq!(MAX_RATING, 5);
        let mut store = FavoriteStore::new();
        for bad in [0u8, 6, 7, 255] {
            assert_eq!(
                store.set_rating("a", bad),
                Err(FavoriteError::RatingOutOfRange)
            );
        }
        // Nothing of a refused rating is stored.
        assert!(store.is_empty());
        assert_eq!(store.rating("a"), None);
        for good in MIN_RATING..=MAX_RATING {
            assert_eq!(store.set_rating("a", good), Ok(()));
            assert_eq!(store.rating("a"), Some(good));
        }
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn a_rating_can_be_cleared() {
        let mut store = FavoriteStore::new();
        assert_eq!(store.set_rating("a", 4), Ok(()));
        assert_eq!(store.set_rating("b", 2), Ok(()));
        assert_eq!(store.set_favorite("b", true), Ok(true));
        assert_eq!(store.clear_rating("a"), Ok(()));
        // Nothing is left of an id that held a rating only.
        assert_eq!(store.rating("a"), None);
        assert!(!store.contains("a"));
        assert_eq!(store.len(), 1);
        // A starred id keeps its entry when its rating goes.
        assert_eq!(store.clear_rating("b"), Ok(()));
        assert_eq!(store.rating("b"), None);
        assert!(store.is_favorite("b"));
        assert_eq!(store.len(), 1);
        // Clearing again, and clearing an id the store never held, are
        // accepted and change nothing.
        assert_eq!(store.clear_rating("b"), Ok(()));
        assert_eq!(store.clear_rating("zzz"), Ok(()));
        assert_eq!(store.len(), 1);
        assert!(store.is_favorite("b"));
    }

    #[test]
    fn the_favorite_flag_toggles_and_reports_the_new_state() {
        let mut store = FavoriteStore::new();
        assert_eq!(store.toggle_favorite("a"), Ok(true));
        assert!(store.is_favorite("a"));
        assert_eq!(store.toggle_favorite("a"), Ok(false));
        assert!(!store.is_favorite("a"));
        // Two toggles come back to the flag the id had, and an id that
        // holds nothing else is gone again.
        assert!(!store.contains("a"));
        assert!(store.is_empty());
        // Setting the flag the id already has changes nothing.
        assert_eq!(store.set_favorite("b", true), Ok(true));
        assert_eq!(store.set_favorite("b", true), Ok(true));
        assert_eq!(store.len(), 1);
        assert_eq!(store.set_favorite("b", false), Ok(false));
        assert!(store.is_empty());
        // The reported flag is the flag the store holds afterwards.
        assert_eq!(store.set_favorite("c", true), Ok(true));
        assert!(store.is_favorite("c"));
        assert_eq!(store.set_favorite("c", false), Ok(false));
        assert!(!store.is_favorite("c"));
    }

    #[test]
    fn the_rating_does_not_depend_on_the_favorite_flag() {
        let mut store = FavoriteStore::new();
        assert_eq!(store.set_rating("a", 4), Ok(()));
        assert_eq!(store.set_favorite("a", false), Ok(false));
        assert_eq!(store.rating("a"), Some(4));
        assert!(!store.is_favorite("a"));
        assert_eq!(store.set_favorite("a", true), Ok(true));
        assert_eq!(store.rating("a"), Some(4));
        assert_eq!(store.set_rating("a", 1), Ok(()));
        assert!(store.is_favorite("a"));
        // The flag never changes the rating and the rating never changes
        // the flag; only taking both away drops the entry.
        assert_eq!(store.clear_rating("a"), Ok(()));
        assert!(store.is_favorite("a"));
        assert_eq!(store.set_favorite("a", false), Ok(false));
        assert!(!store.contains("a"));
        // An entry carries the id, the flag and the rating, nothing else.
        assert_eq!(store.set_favorite("z", true), Ok(true));
        assert_eq!(store.set_rating("z", 5), Ok(()));
        let found = match store.entry("z") {
            Ok(value) => value,
            Err(error) => panic!("the entry should be there, got {error}"),
        };
        assert_eq!(found.id, "z");
        assert!(found.favorite);
        assert_eq!(found.rating, Some(5));
    }

    #[test]
    fn an_unknown_id_is_refused() {
        let mut store = FavoriteStore::new();
        assert_eq!(store.set_favorite("a", true), Ok(true));
        assert_eq!(store.entry("a").map(|found| found.id), Ok("a".to_string()));
        assert_eq!(store.entry("b"), Err(FavoriteError::UnknownId));
        assert_eq!(store.remove("b"), Err(FavoriteError::UnknownId));
        // The refused calls changed nothing.
        assert_eq!(store.len(), 1);
        assert!(store.is_favorite("a"));
        // An id that is not valid at all is told from an id that is unknown.
        assert_eq!(store.entry(""), Err(FavoriteError::InvalidId));
        assert_eq!(store.remove(""), Err(FavoriteError::InvalidId));
        assert_eq!(store.remove("a"), Ok(()));
        assert!(store.is_empty());
        assert_eq!(store.remove("a"), Err(FavoriteError::UnknownId));
    }

    #[test]
    fn an_id_is_checked_before_anything_is_stored() {
        let mut store = FavoriteStore::new();
        let too_long = "x".repeat(MAX_ID_BYTES + 1);
        for bad in ["", too_long.as_str(), "a\u{7}b", "\u{0}"] {
            assert!(store.set_favorite(bad, true).is_err());
            assert!(store.set_rating(bad, 3).is_err());
            assert!(store.toggle_favorite(bad).is_err());
            assert!(store.clear_rating(bad).is_err());
        }
        assert!(store.is_empty());
        assert_eq!(
            store.set_favorite("a\u{7}b", true),
            Err(FavoriteError::ForbiddenCharacter)
        );
        assert_eq!(
            store.set_rating("\u{0}", 3),
            Err(FavoriteError::ForbiddenCharacter)
        );
        assert_eq!(store.set_favorite("", true), Err(FavoriteError::InvalidId));
        assert_eq!(
            store.set_favorite(too_long.as_str(), true),
            Err(FavoriteError::InvalidId)
        );
        // An id of the longest allowed length is accepted, and a space is
        // not a control character.
        let longest = "y".repeat(MAX_ID_BYTES);
        assert_eq!(longest.len(), MAX_ID_BYTES);
        assert_eq!(store.set_favorite(longest.as_str(), true), Ok(true));
        assert_eq!(store.set_favorite("with space", true), Ok(true));
        assert_eq!(store.len(), 2);
    }

    #[test]
    fn the_store_keeps_at_most_max_entries() {
        let mut store = FavoriteStore::new();
        for index in 0..MAX_ENTRIES {
            let id = format!("r{index}");
            assert_eq!(store.set_favorite(id.as_str(), true), Ok(true));
        }
        assert_eq!(store.len(), MAX_ENTRIES);
        // A new id does not fit any more.
        assert_eq!(
            store.set_favorite("new", true),
            Err(FavoriteError::TooManyEntries)
        );
        assert_eq!(
            store.set_rating("new", 3),
            Err(FavoriteError::TooManyEntries)
        );
        assert_eq!(
            store.toggle_favorite("new"),
            Err(FavoriteError::TooManyEntries)
        );
        assert!(!store.contains("new"));
        assert_eq!(store.len(), MAX_ENTRIES);
        // An id the store holds already still takes a change.
        assert_eq!(store.set_rating("r0", 5), Ok(()));
        assert_eq!(store.set_favorite("r0", false), Ok(false));
        assert_eq!(store.len(), MAX_ENTRIES);
        // Taking one out makes room for one more.
        assert_eq!(store.remove("r1"), Ok(()));
        assert_eq!(store.set_favorite("new", true), Ok(true));
        assert_eq!(store.len(), MAX_ENTRIES);
        // Clearing the store makes room for everything again.
        store.clear();
        assert!(store.is_empty());
        assert_eq!(store.set_favorite("new", true), Ok(true));
    }

    #[test]
    fn every_filter_returns_the_matching_entries() {
        let store = fixture();
        assert_eq!(store.len(), 5);
        // The canonical order: favourites first, then the higher rating,
        // then the smaller id. An entry without a rating counts as zero.
        assert_eq!(
            ids(&store, FavoriteFilter::All, MAX_ENTRIES),
            ["a", "e", "c", "b", "d"]
        );
        assert_eq!(
            ids(&store, FavoriteFilter::FavoritesOnly, MAX_ENTRIES),
            ["a", "e", "c"]
        );
        assert_eq!(
            ids(&store, FavoriteFilter::MinRating(1), MAX_ENTRIES),
            ["a", "e", "b", "d"]
        );
        assert_eq!(
            ids(&store, FavoriteFilter::MinRating(3), MAX_ENTRIES),
            ["a", "e", "b"]
        );
        assert_eq!(
            ids(&store, FavoriteFilter::MinRating(4), MAX_ENTRIES),
            ["b"]
        );
        assert_eq!(
            ids(&store, FavoriteFilter::MinRating(5), MAX_ENTRIES),
            ["b"]
        );
        assert_eq!(
            ids(&store, FavoriteFilter::FavoritesWithMinRating(1), MAX_ENTRIES),
            ["a", "e"]
        );
        assert_eq!(
            ids(&store, FavoriteFilter::FavoritesWithMinRating(3), MAX_ENTRIES),
            ["a", "e"]
        );
        assert!(ids(&store, FavoriteFilter::FavoritesWithMinRating(4), MAX_ENTRIES).is_empty());
        assert!(ids(&store, FavoriteFilter::FavoritesWithMinRating(5), MAX_ENTRIES).is_empty());
        // The entries carry the same ids in the same order.
        let list = match store.select(FavoriteFilter::All, MAX_ENTRIES) {
            Ok(value) => value,
            Err(error) => panic!("the filter should be accepted, got {error}"),
        };
        assert_eq!(list.len(), 5);
        assert_eq!(list.first().map(|found| found.id.as_str()), Some("a"));
        assert_eq!(list.last().map(|found| found.id.as_str()), Some("d"));
    }

    #[test]
    fn the_order_is_favorites_then_rating_then_id() {
        let mut store = FavoriteStore::new();
        // Three ids with the same rating and no flag: the smaller id
        // comes first.
        for id in ["m", "a", "z"] {
            assert_eq!(store.set_rating(id, 3), Ok(()));
        }
        // One with a lower and one with a higher rating, and one starred
        // id with no rating at all.
        assert_eq!(store.set_rating("low", 1), Ok(()));
        assert_eq!(store.set_rating("high", 5), Ok(()));
        assert_eq!(store.set_favorite("star", true), Ok(true));
        assert_eq!(
            ids(&store, FavoriteFilter::All, MAX_ENTRIES),
            ["star", "high", "a", "m", "z", "low"]
        );
        // Starring an id moves it into the favourite group, where the
        // rating decides; its rating itself does not change.
        assert_eq!(store.set_favorite("low", true), Ok(true));
        assert_eq!(store.rating("low"), Some(1));
        assert_eq!(
            ids(&store, FavoriteFilter::All, MAX_ENTRIES),
            ["low", "star", "high", "a", "m", "z"]
        );
        // Taking the flag away puts it back where its rating says.
        assert_eq!(store.set_favorite("low", false), Ok(false));
        assert_eq!(
            ids(&store, FavoriteFilter::All, MAX_ENTRIES),
            ["star", "high", "a", "m", "z", "low"]
        );
    }

    #[test]
    fn a_filter_result_is_bounded() {
        let mut store = FavoriteStore::new();
        let wanted = MAX_FILTER_RESULTS + 20;
        for index in 0..wanted {
            let id = format!("id{index:03}");
            assert_eq!(store.set_favorite(id.as_str(), true), Ok(true));
        }
        assert_eq!(store.len(), wanted);
        // A limit larger than the bound is cut down to the bound.
        let list = ids(&store, FavoriteFilter::All, usize::MAX);
        assert_eq!(list.len(), MAX_FILTER_RESULTS);
        // The cut keeps the first ids of the canonical order.
        assert_eq!(list.first().map(|id| id.as_str()), Some("id000"));
        assert_eq!(list.last().map(|id| id.as_str()), Some("id127"));
        // A smaller limit is honoured and a limit of zero gives nothing.
        assert_eq!(ids(&store, FavoriteFilter::All, 5).len(), 5);
        assert!(ids(&store, FavoriteFilter::All, 0).is_empty());
        // The id list and the entry list agree.
        let entries = match store.select(FavoriteFilter::All, usize::MAX) {
            Ok(value) => value,
            Err(error) => panic!("the filter should be accepted, got {error}"),
        };
        assert_eq!(entries.len(), MAX_FILTER_RESULTS);
        assert_eq!(
            store
                .select_ids(FavoriteFilter::All, usize::MAX)
                .map(|value| value.len()),
            Ok(MAX_FILTER_RESULTS)
        );
    }

    #[test]
    fn a_minimum_rating_outside_the_bounds_is_refused() {
        let store = fixture();
        for bad in [0u8, 6, 200] {
            assert_eq!(
                store.select(FavoriteFilter::MinRating(bad), MAX_ENTRIES),
                Err(FavoriteError::RatingOutOfRange)
            );
            assert_eq!(
                store.select_ids(FavoriteFilter::FavoritesWithMinRating(bad), MAX_ENTRIES),
                Err(FavoriteError::RatingOutOfRange)
            );
        }
        // The filters that carry no rating never refuse.
        assert!(store.select(FavoriteFilter::All, MAX_ENTRIES).is_ok());
        assert!(store
            .select(FavoriteFilter::FavoritesOnly, MAX_ENTRIES)
            .is_ok());
    }

    #[test]
    fn export_and_import_round_trip_keeps_every_field() {
        let mut store = FavoriteStore::new();
        assert_eq!(store.set_favorite("r1", true), Ok(true));
        assert_eq!(store.set_rating("r1", 4), Ok(()));
        assert_eq!(store.set_rating("r2", 5), Ok(()));
        assert_eq!(store.set_favorite("r3", true), Ok(true));
        assert_eq!(store.set_rating("r4", 1), Ok(()));
        let text = store.export_json();
        assert!(text.len() <= MAX_JSON_BYTES);
        let mut read = FavoriteStore::new();
        assert_eq!(read.import_json(&text), Ok(()));
        assert_eq!(read.len(), 4);
        assert_eq!(read.len(), store.len());
        // Every field of every entry came back as it went in.
        for marked in store.entries() {
            let back = match read.entry(marked.id.as_str()) {
                Ok(value) => value,
                Err(error) => panic!("the id should be there, got {error}"),
            };
            assert_eq!(back.id, marked.id);
            assert_eq!(back.favorite, marked.favorite);
            assert_eq!(back.rating, marked.rating);
            assert_eq!(read.is_favorite(marked.id.as_str()), marked.favorite);
            assert_eq!(read.rating(marked.id.as_str()), marked.rating);
        }
        // The order and the text are the same on both sides.
        assert_eq!(read.entries(), store.entries());
        assert_eq!(store.export_json(), text);
        assert_eq!(read.export_json(), text);
        // An id that needs an escape comes back unchanged.
        let mut odd = FavoriteStore::new();
        assert_eq!(odd.set_favorite("a\"b\\c", true), Ok(true));
        assert_eq!(odd.set_rating("a\"b\\c", 2), Ok(()));
        let odd_text = odd.export_json();
        let odd_read = imported(&odd_text);
        assert_eq!(odd_read.len(), 1);
        assert!(odd_read.is_favorite("a\"b\\c"));
        assert_eq!(odd_read.rating("a\"b\\c"), Some(2));
        assert_eq!(odd_read.export_json(), odd_text);
    }

    #[test]
    fn an_export_of_a_full_store_fits_the_document_bound() {
        let mut store = FavoriteStore::new();
        for index in 0..MAX_ENTRIES {
            // An id of the longest allowed length, holding the character
            // that needs an escape: the longest text one entry can give.
            let id = format!("{index:03}{}", "\"".repeat(MAX_ID_BYTES - 3));
            assert_eq!(id.len(), MAX_ID_BYTES);
            assert_eq!(store.set_favorite(id.as_str(), true), Ok(true));
        }
        assert_eq!(store.len(), MAX_ENTRIES);
        let text = store.export_json();
        assert!(text.len() <= MAX_JSON_BYTES, "{}", text.len());
        let read = imported(&text);
        assert_eq!(read.len(), MAX_ENTRIES);
        for marked in store.entries() {
            assert_eq!(
                read.entry(marked.id.as_str()).map(|back| back.favorite),
                Ok(true)
            );
            assert_eq!(
                read.entry(marked.id.as_str()).map(|back| back.rating),
                Ok(None)
            );
        }
    }

    #[test]
    fn a_strict_import_refuses_and_leaves_the_store_untouched() {
        /// A document that must be refused with this error, and a store
        /// that must stay exactly as it was.
        fn refused(
            store: &mut FavoriteStore,
            before: &[FavoriteEntry],
            text: &str,
            expected: FavoriteError,
        ) {
            assert_eq!(
                store.import_json(text),
                Err(expected),
                "the document {text:?} was not refused as it should be"
            );
            assert_eq!(
                store.entries(),
                before,
                "the document {text:?} changed the store"
            );
        }

        let mut store = FavoriteStore::new();
        assert_eq!(store.set_favorite("keep", true), Ok(true));
        assert_eq!(store.set_rating("keep", 4), Ok(()));
        assert_eq!(store.set_rating("other", 2), Ok(()));
        let before = store.entries();
        let too_long = "x".repeat(MAX_ID_BYTES + 1);

        // The text is not JSON, or its top level is not an object.
        refused(&mut store, before.as_slice(), "", FavoriteError::MalformedDocument);
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,",
            FavoriteError::MalformedDocument,
        );
        refused(
            &mut store,
            before.as_slice(),
            "[1,2,3]",
            FavoriteError::NotAnObject,
        );
        refused(
            &mut store,
            before.as_slice(),
            "\"entries\"",
            FavoriteError::NotAnObject,
        );

        // A field version 1 does not know.
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":[],\"extra\":1}",
            FavoriteError::UnknownField,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":[{\"id\":\"a\",\"favorite\":true,\"rating\":null,\"extra\":1}]}",
            FavoriteError::UnknownField,
        );

        // A field version 1 requires is missing.
        refused(
            &mut store,
            before.as_slice(),
            "{\"entries\":[]}",
            FavoriteError::MissingField,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1}",
            FavoriteError::MissingField,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":[{\"favorite\":true,\"rating\":null}]}",
            FavoriteError::MissingField,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":[{\"id\":\"a\",\"rating\":null}]}",
            FavoriteError::MissingField,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":[{\"id\":\"a\",\"favorite\":true}]}",
            FavoriteError::MissingField,
        );

        // A field has the wrong type.
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":\"1\",\"entries\":[]}",
            FavoriteError::WrongType,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":{}}",
            FavoriteError::WrongType,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":[1]}",
            FavoriteError::WrongType,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":[{\"id\":1,\"favorite\":true,\"rating\":null}]}",
            FavoriteError::WrongType,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":[{\"id\":\"a\",\"favorite\":\"yes\",\"rating\":null}]}",
            FavoriteError::WrongType,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":[{\"id\":\"a\",\"favorite\":true,\"rating\":\"5\"}]}",
            FavoriteError::WrongType,
        );

        // Another version, or a version that is not a whole number.
        refused(
            &mut store,
            before.as_slice(),
            doc("2", "").as_str(),
            FavoriteError::UnsupportedVersion,
        );
        refused(
            &mut store,
            before.as_slice(),
            doc("1.5", "").as_str(),
            FavoriteError::UnsupportedVersion,
        );
        refused(
            &mut store,
            before.as_slice(),
            doc("-1", "").as_str(),
            FavoriteError::UnsupportedVersion,
        );

        // A rating that is not a whole number from 1 to 5.
        refused(
            &mut store,
            before.as_slice(),
            doc("1", entry("a", "true", "0").as_str()).as_str(),
            FavoriteError::RatingOutOfRange,
        );
        refused(
            &mut store,
            before.as_slice(),
            doc("1", entry("a", "true", "6").as_str()).as_str(),
            FavoriteError::RatingOutOfRange,
        );
        refused(
            &mut store,
            before.as_slice(),
            doc("1", entry("a", "true", "-1").as_str()).as_str(),
            FavoriteError::RatingOutOfRange,
        );
        refused(
            &mut store,
            before.as_slice(),
            doc("1", entry("a", "true", "4.5").as_str()).as_str(),
            FavoriteError::RatingOutOfRange,
        );
        refused(
            &mut store,
            before.as_slice(),
            doc("1", entry("a", "true", "99999999999999999999").as_str()).as_str(),
            FavoriteError::RatingOutOfRange,
        );

        // An id that is empty, too long or holds a control character.
        refused(
            &mut store,
            before.as_slice(),
            doc("1", entry("", "true", "null").as_str()).as_str(),
            FavoriteError::InvalidId,
        );
        refused(
            &mut store,
            before.as_slice(),
            doc("1", entry(too_long.as_str(), "true", "null").as_str()).as_str(),
            FavoriteError::InvalidId,
        );
        refused(
            &mut store,
            before.as_slice(),
            "{\"version\":1,\"entries\":[{\"id\":\"a\\u0007b\",\"favorite\":true,\"rating\":null}]}",
            FavoriteError::ForbiddenCharacter,
        );

        // An entry that holds neither a favourite nor a rating.
        refused(
            &mut store,
            before.as_slice(),
            doc("1", entry("a", "false", "null").as_str()).as_str(),
            FavoriteError::EmptyEntry,
        );

        // Every refusal left the store exactly as it was.
        assert_eq!(store.len(), 2);
        assert!(store.is_favorite("keep"));
        assert_eq!(store.rating("keep"), Some(4));
        assert_eq!(store.rating("other"), Some(2));
        // A good document still reads after all those refusals.
        let good = doc("1", entry("fresh", "true", "3").as_str());
        assert_eq!(store.import_json(good.as_str()), Ok(()));
        assert_eq!(store.len(), 1);
        assert!(store.is_favorite("fresh"));
        assert_eq!(store.rating("fresh"), Some(3));
    }

    #[test]
    fn a_duplicate_id_is_refused() {
        let mut store = FavoriteStore::new();
        assert_eq!(store.set_favorite("keep", true), Ok(true));
        let twice = doc(
            "1",
            format!(
                "{},{}",
                entry("a", "true", "null"),
                entry("a", "false", "3")
            )
            .as_str(),
        );
        assert_eq!(
            store.import_json(twice.as_str()),
            Err(FavoriteError::DuplicateId)
        );
        // The same id twice with the same fields is refused as well.
        let same = doc(
            "1",
            format!(
                "{},{}",
                entry("b", "true", "5"),
                entry("b", "true", "5")
            )
            .as_str(),
        );
        assert_eq!(
            store.import_json(same.as_str()),
            Err(FavoriteError::DuplicateId)
        );
        // Nothing of either document was applied.
        assert_eq!(store.len(), 1);
        assert!(store.is_favorite("keep"));
        assert!(!store.contains("a"));
        assert!(!store.contains("b"));
        // A document that lists each id once is accepted.
        let good = doc(
            "1",
            format!(
                "{},{}",
                entry("b", "true", "5"),
                entry("c", "false", "1")
            )
            .as_str(),
        );
        assert_eq!(store.import_json(good.as_str()), Ok(()));
        assert_eq!(store.len(), 2);
        assert!(!store.contains("keep"));
        assert!(store.is_favorite("b"));
        assert_eq!(store.rating("c"), Some(1));
    }

    #[test]
    fn an_oversized_document_is_refused() {
        let mut store = FavoriteStore::new();
        assert_eq!(store.set_rating("keep", 3), Ok(()));
        let oversized = " ".repeat(MAX_JSON_BYTES + 1);
        assert_eq!(
            store.import_json(oversized.as_str()),
            Err(FavoriteError::DocumentTooLarge)
        );
        assert_eq!(store.len(), 1);
        // A document of exactly the largest allowed size is read on and is
        // not refused for its size.
        let exported = store.export_json();
        let padded = format!("{}{}", " ".repeat(MAX_JSON_BYTES - exported.len()), exported);
        assert_eq!(padded.len(), MAX_JSON_BYTES);
        assert_eq!(store.import_json(padded.as_str()), Ok(()));
        assert_eq!(store.len(), 1);
        assert_eq!(store.rating("keep"), Some(3));
        // A document that nests deeper than the bound is refused before it
        // is parsed.
        let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        assert_eq!(
            store.import_json(deep.as_str()),
            Err(FavoriteError::DocumentTooDeep)
        );
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn an_accepted_import_replaces_the_whole_store() {
        let mut store = FavoriteStore::new();
        assert_eq!(store.set_favorite("old", true), Ok(true));
        assert_eq!(store.set_rating("old", 5), Ok(()));
        let text = doc("1", entry("new", "false", "2").as_str());
        assert_eq!(store.import_json(text.as_str()), Ok(()));
        assert_eq!(store.len(), 1);
        assert!(!store.contains("old"));
        assert!(store.contains("new"));
        assert!(!store.is_favorite("new"));
        assert_eq!(store.rating("new"), Some(2));
    }

    #[test]
    fn a_document_with_too_many_entries_is_refused() {
        let mut store = FavoriteStore::new();
        assert_eq!(store.set_favorite("keep", true), Ok(true));
        let mut parts: Vec<String> = Vec::new();
        for index in 0..(MAX_ENTRIES + 1) {
            parts.push(entry(format!("r{index}").as_str(), "true", "null"));
        }
        let text = doc("1", parts.join(",").as_str());
        assert!(text.len() <= MAX_JSON_BYTES, "{}", text.len());
        assert_eq!(
            store.import_json(text.as_str()),
            Err(FavoriteError::TooManyEntries)
        );
        assert_eq!(store.len(), 1);
        assert!(store.is_favorite("keep"));
        // One entry fewer is within the bound.
        parts.pop();
        let good = doc("1", parts.join(",").as_str());
        assert_eq!(store.import_json(good.as_str()), Ok(()));
        assert_eq!(store.len(), MAX_ENTRIES);
    }

    #[test]
    fn error_codes_are_unique_and_the_messages_are_fixed_english() {
        assert_eq!(FavoriteError::ALL.len(), 15);
        let mut seen: Vec<&str> = Vec::new();
        for error in FavoriteError::ALL {
            let code = error.code();
            assert!(!code.is_empty());
            assert!(
                code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "{code}"
            );
            assert!(!seen.contains(&code), "the code {code} is used twice");
            seen.push(code);
            let text = error.to_string();
            assert!(!text.is_empty());
            assert!(text.is_ascii(), "{text}");
            // The message never repeats the refused input.
            assert!(!text.contains('{') && !text.contains('}'), "{text}");
            assert!(!text.contains('"'), "{text}");
            let as_error: &dyn std::error::Error = &error;
            assert_eq!(as_error.to_string(), text);
            assert!(std::error::Error::source(as_error).is_none());
        }
        assert_eq!(seen.len(), FavoriteError::ALL.len());
        assert_eq!(
            FavoriteError::RatingOutOfRange.code(),
            "rating_out_of_range"
        );
        assert_eq!(FavoriteError::DuplicateId.code(), "duplicate_id");
        assert_eq!(FavoriteError::UnknownId.code(), "unknown_id");
        assert_eq!(FavoriteError::EmptyEntry.code(), "empty_entry");
        assert_eq!(
            FavoriteError::DocumentTooLarge.to_string(),
            "the favourites document is larger than the allowed size"
        );
        assert_eq!(
            FavoriteError::RatingOutOfRange.to_string(),
            "the rating must be a whole number from 1 to 5"
        );
    }

    #[test]
    fn extreme_and_malformed_documents_never_panic() {
        let mut store = FavoriteStore::new();
        assert_eq!(store.set_favorite("keep", true), Ok(true));
        let inputs = [
            "",
            " ",
            "{",
            "}",
            "[]",
            "null",
            "true",
            "0",
            "-0",
            "\"text\"",
            "{\"version\":1}",
            "{\"entries\":[]}",
            "{\"version\":1,\"entries\":[]",
            "{\"version\":1,\"entries\":[],}",
            "{\"version\":1,\"entries\":[]} trailing",
            "{\"version\":1e999,\"entries\":[]}",
            "{\"version\":18446744073709551616,\"entries\":[]}",
            "{\"version\":1,\"entries\":[{\"id\":\"a\",\"favorite\":true,\"rating\":1e999}]}",
            "{\"version\":1,\"entries\":[{\"id\":\"a\",\"favorite\":true,\"rating\":-99999999999999999999}]}",
            "{\"version\":1,\"entries\":[{\"id\":\"a\",\"favorite\":true,\"rating\":null},{\"id\":\"a\",\"favorite\":true,\"rating\":null}]}",
            "\u{0}\u{1}\u{2}",
            "{\"version\":1,\"entries\":[{\"id\":\"a\\u0000b\",\"favorite\":true,\"rating\":null}]}",
            "[\"[\",\"{\"]",
            "{\"version\":1,\"entries\":[{\"id\":\"\\ud800\",\"favorite\":true,\"rating\":null}]}",
        ];
        for text in inputs {
            let result = store.import_json(text);
            assert!(result.is_err(), "the document {text:?} was accepted");
        }
        // Every refusal left the store as it was.
        assert_eq!(store.len(), 1);
        assert!(store.is_favorite("keep"));
        // The nesting scan counts the brackets outside strings only.
        assert_eq!(nesting_depth("{}"), 1);
        assert_eq!(nesting_depth("{\"a\":\"[[[[\"}"), 1);
        assert_eq!(nesting_depth("[[[]]]"), 3);
        assert_eq!(nesting_depth(""), 0);
        assert_eq!(nesting_depth("\"\\\""), 0);
    }
}
