//! Fonts Windows draws whose files the font database cannot read.
//!
//! A font program may add its fonts to the system from memory, or keep
//! their files in a form only it reads (fonts for Indian scripts sold
//! with their own typing program do), so that every program draws them
//! through the system while the files in the font folder are no fonts
//! at all. Such a family was missing from the font lists, or fell back
//! to another font (#6638). The system hands out the font it draws for
//! a family, so the faces it lists that no loaded face answers to are
//! read from it.
//!
//! These faces are only lent: they are never copied whole into a saved
//! drawing (see [`is_lent`]).

// Only Windows lends faces; elsewhere only `is_lent` is asked.
#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::HashSet;
use std::sync::{Arc, Mutex, Weak};

/// A database can be dropped or reject a face. Its former buffer address
/// must not make an unrelated document font in that allocation non-embeddable.
struct LentFace {
    start: usize,
    owner: Weak<Vec<u8>>,
}

static LENT: Mutex<Vec<LentFace>> = Mutex::new(Vec::new());

/// Mark the buffer while the database owns it, without keeping it alive.
pub(crate) fn mark_lent(data: &Arc<Vec<u8>>) {
    if let Ok(mut lent) = LENT.lock() {
        lent.retain(|entry| entry.owner.strong_count() != 0);
        lent.push(LentFace {
            start: data.as_ptr() as usize,
            owner: Arc::downgrade(data),
        });
    }
}

/// `data` is a face read from the system (not from a file).
pub(crate) fn is_lent(data: &[u8]) -> bool {
    LENT.lock().is_ok_and(|lent| {
        lent.iter()
            .any(|face| face.start == data.as_ptr() as usize && face.owner.strong_count() != 0)
    })
}

/// What the loaded faces answer to: their family names and their
/// PostScript names, in lower case.
pub(crate) struct Known {
    families: HashSet<String>,
    postscript: HashSet<String>,
}

impl Known {
    pub(crate) fn of(db: &fontdb::Database) -> Known {
        let mut families = HashSet::new();
        let mut postscript = HashSet::new();
        for face in db.faces() {
            for (name, _) in &face.families {
                families.insert(name.trim().to_lowercase());
            }
            if !face.post_script_name.is_empty() {
                postscript.insert(face.post_script_name.trim().to_lowercase());
            }
        }
        Known {
            families,
            postscript,
        }
    }

    /// A family the system lists by this name is loaded.
    pub(crate) fn has_family(&self, name: &str) -> bool {
        self.families.contains(&name.trim().to_lowercase())
    }

    /// The face whose `name` table this is is new: neither its
    /// PostScript name nor any of its family names is a loaded face's.
    /// A table that does not read names nothing new.
    pub(crate) fn is_new(&self, name_table: &[u8]) -> bool {
        let Some(table) = ttf_parser::name::Table::parse(name_table) else {
            return false;
        };
        let mut named = false;
        for name in table.names {
            let id = name.name_id;
            let family =
                id == ttf_parser::name_id::FAMILY || id == ttf_parser::name_id::TYPOGRAPHIC_FAMILY;
            let postscript = id == ttf_parser::name_id::POST_SCRIPT_NAME;
            if !family && !postscript {
                continue;
            }
            let Some(text) = name.to_string() else {
                continue;
            };
            let key = text.trim().to_lowercase();
            if key.is_empty() {
                continue;
            }
            named = true;
            if (postscript && self.postscript.contains(&key))
                || (family && self.families.contains(&key))
            {
                return false;
            }
        }
        named
    }
}

/// Every face lent is at most this big, and all of them together.
const MAX_FACE: u32 = 64 << 20;
const MAX_TOTAL: usize = 512 << 20;

/// Read into `db` the faces Windows lists that no face of `db` answers
/// to, from the fonts the system draws for them. Returns the faces added.
#[cfg(windows)]
pub(crate) fn load_missing(db: &mut fontdb::Database) -> Vec<fontdb::ID> {
    let missing = read_missing(&Known::of(db));
    add(db, missing)
}

/// Take the faces `read_missing` read into `db`, each marked lent.
#[cfg(windows)]
pub(crate) fn add(
    db: &mut fontdb::Database,
    faces: Vec<std::sync::Arc<Vec<u8>>>,
) -> Vec<fontdb::ID> {
    let mut added = Vec::new();
    for data in faces {
        mark_lent(&data);
        let source: std::sync::Arc<dyn AsRef<[u8]> + Sync + Send> = data;
        added.extend(super::load_source(db, fontdb::Source::Binary(source)));
    }
    if !added.is_empty() {
        log::info!("{} font faces read from the system", added.len());
    }
    added
}

/// The fonts the system draws for the faces it lists that nothing
/// `known` holds answers to.
#[cfg(windows)]
pub(crate) fn read_missing(known: &Known) -> Vec<std::sync::Arc<Vec<u8>>> {
    use std::sync::Arc;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateFontIndirectW, DeleteDC, DeleteObject, GetFontData, SelectObject,
        GDI_ERROR,
    };
    // SAFETY: a memory device context compatible with the screen; it is
    // deleted below.
    let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
    if dc.is_null() {
        return Vec::new();
    }
    let families: Vec<[u16; 32]> = enumerate(dc, None)
        .into_iter()
        .map(|lf| lf.lfFaceName)
        .filter(|name| {
            let text = wide(name);
            !text.is_empty() && !text.starts_with('@') && !known.has_family(&text)
        })
        .collect();
    let tag = |t: &[u8; 4]| u32::from_le_bytes(*t);
    let mut added = Vec::new();
    let mut total = 0usize;
    let mut seen: HashSet<(usize, u64)> = HashSet::new();
    'families: for family in families {
        let mut styles: Vec<(i32, u8)> = Vec::new();
        for mut lf in enumerate(dc, Some(family)) {
            if styles.contains(&(lf.lfWeight, lf.lfItalic)) {
                continue;
            }
            styles.push((lf.lfWeight, lf.lfItalic));
            lf.lfHeight = -64;
            lf.lfWidth = 0;
            // SAFETY: `lf` is a whole LOGFONTW as the system listed it.
            let font = unsafe { CreateFontIndirectW(&lf) };
            if font.is_null() {
                continue;
            }
            // SAFETY: `dc` and `font` are live; the old font goes back
            // before `font` is deleted.
            let old = unsafe { SelectObject(dc, font) };
            let read = |table: u32| -> Option<Vec<u8>> {
                // SAFETY: a null buffer of length 0 asks for the size.
                let len = unsafe { GetFontData(dc, table, 0, std::ptr::null_mut(), 0) };
                if len == GDI_ERROR as u32 || len == 0 || len > MAX_FACE {
                    return None;
                }
                let mut data = vec![0u8; len as usize];
                // SAFETY: `data` is `len` bytes long.
                let got = unsafe { GetFontData(dc, table, 0, data.as_mut_ptr().cast(), len) };
                (got == len).then_some(data)
            };
            // Collections are files the database reads; a face of one
            // read alone would not be whole.
            let face = if read(tag(b"ttcf")).is_none()
                && read(tag(b"name")).is_some_and(|n| known.is_new(&n))
            {
                read(0)
            } else {
                None
            };
            // SAFETY: as above.
            unsafe {
                SelectObject(dc, old);
                DeleteObject(font);
            }
            let Some(data) = face else {
                continue;
            };
            if ttf_parser::Face::parse(&data, 0).is_err() {
                continue;
            }
            // A bold or italic the family lacks gives its regular face
            // again.
            let key = (data.len(), checksum(&data));
            if !seen.insert(key) {
                continue;
            }
            total += data.len();
            if total > MAX_TOTAL {
                break 'families;
            }
            added.push(Arc::new(data));
        }
    }
    // SAFETY: created above.
    unsafe { DeleteDC(dc) };
    added
}

/// The fonts the system lists (one entry for each family, or for each
/// style of `family`), outline fonts only.
#[cfg(windows)]
fn enumerate(
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    family: Option<[u16; 32]>,
) -> Vec<windows_sys::Win32::Graphics::Gdi::LOGFONTW> {
    use windows_sys::Win32::Foundation::LPARAM;
    use windows_sys::Win32::Graphics::Gdi::{
        EnumFontFamiliesExW, DEFAULT_CHARSET, LOGFONTW, NEWTEXTMETRICW, NTM_PS_OPENTYPE,
        NTM_TT_OPENTYPE, TEXTMETRICW, TRUETYPE_FONTTYPE,
    };
    unsafe extern "system" fn each(
        lf: *const LOGFONTW,
        tm: *const TEXTMETRICW,
        kind: u32,
        out: LPARAM,
    ) -> i32 {
        // SAFETY: the system passes a LOGFONTW and, for outline fonts, a
        // NEWTEXTMETRICW; `out` is the vector passed below.
        unsafe {
            let outline = kind & TRUETYPE_FONTTYPE != 0
                || (!tm.is_null()
                    && (*tm.cast::<NEWTEXTMETRICW>()).ntmFlags
                        & (NTM_PS_OPENTYPE | NTM_TT_OPENTYPE)
                        != 0);
            if outline && !lf.is_null() {
                let out = &mut *(out as *mut Vec<LOGFONTW>);
                let lf = *lf;
                if !out.iter().any(|o| {
                    o.lfFaceName == lf.lfFaceName
                        && o.lfWeight == lf.lfWeight
                        && o.lfItalic == lf.lfItalic
                }) {
                    out.push(lf);
                }
            }
        }
        1
    }
    let mut query = LOGFONTW {
        lfCharSet: DEFAULT_CHARSET,
        ..Default::default()
    };
    if let Some(name) = family {
        query.lfFaceName = name;
    }
    let mut out: Vec<LOGFONTW> = Vec::new();
    // SAFETY: `query` is a whole LOGFONTW, `each` matches the callback's
    // signature and `out` outlives the call.
    unsafe {
        EnumFontFamiliesExW(
            dc,
            &query,
            Some(each),
            &mut out as *mut Vec<LOGFONTW> as LPARAM,
            0,
        );
    }
    if family.is_none() {
        // One entry for each family.
        let mut names: Vec<[u16; 32]> = Vec::new();
        out.retain(|lf| {
            let new = !names.contains(&lf.lfFaceName);
            if new {
                names.push(lf.lfFaceName);
            }
            new
        });
    }
    out
}

/// A face name as the system writes it, up to its NUL.
#[cfg(windows)]
fn wide(name: &[u16]) -> String {
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    String::from_utf16_lossy(&name[..end])
}

/// A quick fingerprint of a font's bytes, to know a face read twice.
#[cfg(any(windows, test))]
fn checksum(data: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SELAWIK: &[u8] =
        include_bytes!("../../../apps/tracedraw/assets/fonts/Selawik-Regular.ttf");

    /// The `name` table of `font`.
    fn name_table(font: &[u8]) -> &[u8] {
        let face = ttf_parser::Face::parse(font, 0).expect("font");
        face.raw_face()
            .table(ttf_parser::Tag::from_bytes(b"name"))
            .expect("name")
    }

    /// A face the system lists under a name the database has (its
    /// family or its PostScript name) is not read again; one it has no
    /// face for is.
    #[test]
    fn only_a_face_no_loaded_face_answers_to_is_new() {
        let mut db = fontdb::Database::new();
        let known = Known::of(&db);
        assert!(known.is_new(name_table(SELAWIK)));
        db.load_font_data(SELAWIK.to_vec());
        let known = Known::of(&db);
        assert!(!known.is_new(name_table(SELAWIK)));
        assert!(known.has_family("selawik"));
        assert!(!known.has_family("SHREE-GUJ-0768"));
        // A table that reads no names is nothing new.
        assert!(!known.is_new(&[0, 0, 0, 0, 0, 6]));
        assert!(!known.is_new(&[]));
    }

    /// A face read from the system is known as lent; the same bytes from
    /// elsewhere are not.
    #[test]
    fn a_lent_face_is_known_by_its_data() {
        let lent = Arc::new(SELAWIK.to_vec());
        let other = SELAWIK.to_vec();
        mark_lent(&lent);
        assert!(is_lent(&lent));
        assert!(!is_lent(&other));
        assert_eq!(checksum(&lent), checksum(&other));

        // Take back the very same allocation after its owner is gone.
        let bytes = Arc::try_unwrap(lent).expect("no permanent font reference");
        assert!(!is_lent(&bytes));
    }

    /// While the database keeps the buffer, the face stays lent and its
    /// embedding stays forbidden.
    #[test]
    fn a_held_lent_face_stays_lent() {
        let lent = Arc::new(SELAWIK.to_vec());
        mark_lent(&lent);
        // Every clone keeps the buffer alive, so the face remains lent.
        let held = Arc::clone(&lent);
        assert!(is_lent(&lent));
        assert!(is_lent(&held));
    }

    /// A document font read from a file never passes for a face the
    /// system lent, even with identical bytes in an independent
    /// allocation.
    #[test]
    fn an_independent_allocation_with_the_same_bytes_is_never_lent() {
        let lent = Arc::new(SELAWIK.to_vec());
        mark_lent(&lent);
        let document = SELAWIK.to_vec();
        assert_eq!(checksum(&lent), checksum(&document));
        assert!(is_lent(&lent));
        assert!(!is_lent(&document));
    }

    /// Once the lent buffer is released, its address no longer counts, so
    /// a document font in that allocation is not misjudged as lent.
    #[test]
    fn a_released_lent_buffer_does_not_lend_its_address() {
        let owner = Arc::new(SELAWIK.to_vec());
        mark_lent(&owner);
        assert!(is_lent(&owner));
        drop(owner);
        // The buffer is gone; a document font that reuses the allocation
        // is its own data and must not be refused.
        let document = SELAWIK.to_vec();
        assert!(!is_lent(&document));
    }

    /// A lent face whose owner is gone no longer counts, and the next
    /// lent face prunes it, so the registry does not grow without bound.
    #[test]
    fn dead_lent_faces_are_pruned() {
        // Weak handles with no owner stand for faces whose buffer is gone.
        // Their addresses are not real allocations, so they cannot collide
        // with a face another test lends.
        if let Ok(mut lent) = LENT.lock() {
            lent.extend((0..4).map(|i| LentFace {
                start: usize::MAX - i,
                owner: Weak::new(),
            }));
        }
        // Marking a live face prunes every owner that is gone.
        let live = Arc::new(SELAWIK.to_vec());
        mark_lent(&live);
        // Only the placeholder entries can sit at the very top of the
        // address space, and all of them must be gone.
        let remaining = LENT
            .lock()
            .expect("registry")
            .iter()
            .filter(|face| face.start >= usize::MAX - 4)
            .count();
        assert_eq!(remaining, 0);
        assert!(is_lent(&live));
    }
}
