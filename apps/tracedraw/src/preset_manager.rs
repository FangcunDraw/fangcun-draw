//! Preset manager (E03, #173): a small pure-logic state holder over the
//! user's own custom presets kept by [`crate::assistant::presets`].
//!
//! The manager owns a `Vec<Preset>` and offers save, rename, delete,
//! duplicate, JSON import preview, merge and export. Every field check,
//! size limit and merge rule comes from the real
//! [`crate::assistant::presets`] functions; the manager never re-implements
//! them and only maps their typed [`PresetError`] into
//! [`PresetManagerError`] with a stable snake_case code and a fixed English
//! message. Nothing here reads the file system, environment, process,
//! clock, threads or the network, and no field value is echoed in an error.
#![allow(dead_code)]

use crate::assistant::presets::{self, Preset, PresetError, PresetNotice};
use std::fmt;

#[path = "preset_manager_images.rs"]
pub(crate) mod images;

/// The most custom presets the manager keeps, re-used from the presets
/// module so the two layers can never disagree on the limit.
pub const MAX_PRESETS: usize = presets::MAX_CUSTOM_PRESETS;

/// Why a preset manager action was refused.
///
/// Every variant produced by the presets module is carried as
/// [`PresetManagerError::Preset`]; only a missing target is the manager's
/// own case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetManagerError {
    /// A field, count, size or merge rule refused by the presets module.
    Preset(PresetError),
    /// The named preset the action needed is not saved in the manager.
    NotFound,
}

impl PresetManagerError {
    /// A stable short code for logs and tests, in snake_case.
    pub fn code(&self) -> &'static str {
        match self {
            PresetManagerError::Preset(error) => preset_code(*error),
            PresetManagerError::NotFound => "not_found",
        }
    }
}

impl fmt::Display for PresetManagerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            PresetManagerError::Preset(error) => preset_message(*error),
            PresetManagerError::NotFound => "preset not found",
        };
        write!(f, "{text}")
    }
}

impl std::error::Error for PresetManagerError {}

/// The snake_case code of a presets module error, without any field value.
fn preset_code(error: PresetError) -> &'static str {
    match error {
        PresetError::NameEmpty => "name_empty",
        PresetError::NameTooLong => "name_too_long",
        PresetError::NameInvalid => "name_invalid",
        PresetError::CategoryTooLong => "category_too_long",
        PresetError::CategoryInvalid => "category_invalid",
        PresetError::InstructionEmpty => "instruction_empty",
        PresetError::InstructionTooLong => "instruction_too_long",
        PresetError::InstructionInvalid => "instruction_invalid",
        PresetError::TooMany => "too_many",
        PresetError::NoPresets => "no_presets",
        PresetError::TooLarge => "too_large",
        PresetError::BadJson => "bad_json",
        PresetError::UnsupportedVersion => "unsupported_version",
        PresetError::DuplicateName => "duplicate_name",
    }
}

/// The fixed English message of a presets module error, without any field
/// value.
fn preset_message(error: PresetError) -> &'static str {
    match error {
        PresetError::NameEmpty => "preset name is empty",
        PresetError::NameTooLong => "preset name is too long",
        PresetError::NameInvalid => "preset name has control characters",
        PresetError::CategoryTooLong => "preset category is too long",
        PresetError::CategoryInvalid => "preset category has control characters",
        PresetError::InstructionEmpty => "preset instruction is empty",
        PresetError::InstructionTooLong => "preset instruction is too long",
        PresetError::InstructionInvalid => "preset instruction has control characters",
        PresetError::TooMany => "too many presets",
        PresetError::NoPresets => "there are no presets",
        PresetError::TooLarge => "preset file is too large",
        PresetError::BadJson => "preset file is not valid JSON",
        PresetError::UnsupportedVersion => "preset file version is not supported",
        PresetError::DuplicateName => "a preset with that name already exists",
    }
}

/// Whether a save added a new preset or replaced one with the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveResult {
    /// A new preset was added to the list.
    Added,
    /// An existing preset with the same name was replaced in place.
    Replaced,
}

/// What a merge did to the saved list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergeOutcome {
    /// Presets added because their name was not saved.
    pub added: usize,
    /// Presets replaced because their name was saved and overwrite was on.
    pub replaced: usize,
    /// Imported presets left out because their name was saved and
    /// overwrite was off.
    pub skipped: usize,
}

/// What a preset file would do to the saved list, computed without
/// changing anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPreview {
    /// How many valid presets the file holds.
    pub count: usize,
    /// Their names, in file order.
    pub names: Vec<String>,
    /// The subset of names already saved here, which a merge would replace.
    pub conflicts: Vec<String>,
}

/// A state holder over the user's custom presets.
#[derive(Debug, Clone, Default)]
pub struct PresetManager {
    presets: Vec<Preset>,
}

impl PresetManager {
    /// An empty manager.
    pub fn new() -> PresetManager {
        PresetManager::default()
    }

    /// The saved presets, in list order.
    pub fn presets(&self) -> &[Preset] {
        &self.presets
    }

    /// How many presets are saved.
    pub fn count(&self) -> usize {
        self.presets.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.presets.is_empty()
    }

    /// Save `instruction` as a preset named `name` in `category`.
    ///
    /// This delegates to [`presets::save_custom`]. A saved preset with the
    /// same trimmed name is replaced in place and reported as
    /// [`SaveResult::Replaced`]; otherwise the list limit applies and a new
    /// preset is added as [`SaveResult::Added`].
    pub fn save(
        &mut self,
        name: &str,
        instruction: &str,
        category: &str,
    ) -> Result<SaveResult, PresetManagerError> {
        match presets::save_custom(&mut self.presets, name, category, instruction) {
            Ok(PresetNotice::Saved { replaced: true }) => Ok(SaveResult::Replaced),
            Ok(_) => Ok(SaveResult::Added),
            Err(error) => Err(PresetManagerError::Preset(error)),
        }
    }

    /// Give the preset named `old` the name `new`.
    ///
    /// The new name is checked by [`presets::rename_custom`]: an empty,
    /// too long or control-character name, or a name another preset already
    /// has, is refused and the list is left untouched. A missing target is
    /// [`PresetManagerError::NotFound`].
    pub fn rename(&mut self, old: &str, new: &str) -> Result<(), PresetManagerError> {
        if self.find(old).is_none() {
            return Err(PresetManagerError::NotFound);
        }
        presets::rename_custom(&mut self.presets, old, new).map_err(PresetManagerError::Preset)?;
        Ok(())
    }

    /// Remove the preset named `name`, returning the name as stored. A
    /// missing target is [`PresetManagerError::NotFound`].
    pub fn delete(&mut self, name: &str) -> Result<String, PresetManagerError> {
        presets::remove_custom(&mut self.presets, name).ok_or(PresetManagerError::NotFound)
    }

    /// Copy the preset named `name` under the new name `new_name`.
    ///
    /// The copy keeps the source category and instruction. A name already
    /// saved here is refused with [`PresetError::DuplicateName`] so a copy
    /// never quietly replaces another preset, and the usual save limits
    /// apply. A missing source is [`PresetManagerError::NotFound`].
    pub fn duplicate(&mut self, name: &str, new_name: &str) -> Result<(), PresetManagerError> {
        let source = self.find(name).cloned().ok_or(PresetManagerError::NotFound)?;
        if self.contains(new_name) {
            return Err(PresetManagerError::Preset(PresetError::DuplicateName));
        }
        presets::save_custom(
            &mut self.presets,
            new_name,
            &source.category,
            &source.instruction,
        )
        .map_err(PresetManagerError::Preset)?;
        Ok(())
    }

    /// Parse a preset file and report what a merge would do, without
    /// changing the saved list. An invalid or oversized file is refused
    /// with the same errors as [`presets::parse_import`].
    pub fn import_preview(&self, bytes: &[u8]) -> Result<ImportPreview, PresetManagerError> {
        let incoming = presets::parse_import(bytes).map_err(PresetManagerError::Preset)?;
        Ok(self.preview(&incoming))
    }

    fn preview(&self, incoming: &[Preset]) -> ImportPreview {
        let mut names: Vec<String> = Vec::with_capacity(incoming.len());
        let mut conflicts: Vec<String> = Vec::new();
        for preset in incoming {
            names.push(preset.name.clone());
            if self.contains(&preset.name) {
                conflicts.push(preset.name.clone());
            }
        }
        ImportPreview {
            count: incoming.len(),
            names,
            conflicts,
        }
    }

    /// Merge a preset file into the saved list.
    ///
    /// With `overwrite` on, this calls [`presets::merge_import`] directly,
    /// so a preset with the same name replaces the saved one. With
    /// `overwrite` off, the conflicting names are skipped first and the
    /// remaining new presets are merged. Either way the whole file is
    /// checked before anything changes, and a failed merge leaves the list
    /// untouched.
    pub fn merge(
        &mut self,
        bytes: &[u8],
        overwrite: bool,
    ) -> Result<MergeOutcome, PresetManagerError> {
        let incoming = presets::parse_import(bytes).map_err(PresetManagerError::Preset)?;
        if overwrite {
            let (added, replaced) = presets::merge_import(&mut self.presets, &incoming)
                .map_err(PresetManagerError::Preset)?;
            Ok(MergeOutcome {
                added,
                replaced,
                skipped: 0,
            })
        } else {
            let mut fresh: Vec<Preset> = Vec::with_capacity(incoming.len());
            let mut skipped = 0usize;
            for preset in &incoming {
                if self.contains(&preset.name) {
                    skipped += 1;
                } else {
                    fresh.push(preset.clone());
                }
            }
            let (added, replaced) =
                presets::merge_import(&mut self.presets, &fresh).map_err(PresetManagerError::Preset)?;
            Ok(MergeOutcome {
                added,
                replaced,
                skipped,
            })
        }
    }

    /// Serialize the saved presets as a versioned JSON file through
    /// [`presets::export_json`]. An empty or invalid list is refused.
    pub fn export(&self) -> Result<String, PresetManagerError> {
        presets::export_json(&self.presets).map_err(PresetManagerError::Preset)
    }

    /// The saved preset named `name`, compared after trimming.
    fn find(&self, name: &str) -> Option<&Preset> {
        let wanted = name.trim();
        self.presets
            .iter()
            .find(|preset| preset.name.trim() == wanted)
    }

    /// Whether a preset named `name` is saved, compared after trimming.
    pub(crate) fn contains(&self, name: &str) -> bool {
        let wanted = name.trim();
        self.presets
            .iter()
            .any(|preset| preset.name.trim() == wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str, category: &str, instruction: &str) -> Preset {
        Preset {
            name: name.to_string(),
            category: category.to_string(),
            instruction: instruction.to_string(),
            pinned: false,
        }
    }

    fn json_of(items: &[Preset]) -> Vec<u8> {
        presets::export_json(items)
            .expect("export sample presets")
            .into_bytes()
    }

    #[test]
    fn a_new_manager_is_empty() {
        let manager = PresetManager::new();
        assert_eq!(manager.count(), 0);
        assert!(manager.presets().is_empty());
    }

    #[test]
    fn saving_adds_then_lists_the_preset() {
        let mut manager = PresetManager::new();
        let result = manager.save("Up", "上移 3 毫米", "Move").expect("save");
        assert_eq!(result, SaveResult::Added);
        assert_eq!(manager.count(), 1);
        let saved = &manager.presets()[0];
        assert_eq!(saved.name, "Up");
        assert_eq!(saved.category, "Move");
        assert_eq!(saved.instruction, "上移 3 毫米");
    }

    #[test]
    fn saving_the_same_name_replaces_in_place() {
        let mut manager = PresetManager::new();
        manager.save("Up", "上移 3 毫米", "Move").expect("first");
        let result = manager.save("  Up  ", "下移 5 毫米", "Move").expect("replace");
        assert_eq!(result, SaveResult::Replaced);
        assert_eq!(manager.count(), 1, "no second row");
        assert_eq!(manager.presets()[0].instruction, "下移 5 毫米");
    }

    #[test]
    fn renaming_changes_the_name_and_keeps_the_rest() {
        let mut manager = PresetManager::new();
        manager.save("Move", "上移 3 毫米", "Move").expect("seed");
        manager.rename(" Move ", "Shift").expect("rename");
        let saved = &manager.presets()[0];
        assert_eq!(saved.name, "Shift");
        assert_eq!(saved.category, "Move");
        assert_eq!(saved.instruction, "上移 3 毫米");
        assert_eq!(manager.count(), 1, "no preset added");
    }

    #[test]
    fn renaming_onto_a_taken_name_is_refused() {
        let mut manager = PresetManager::new();
        manager.save("One", "上移 3 毫米", "Move").expect("one");
        manager.save("Two", "下移 3 毫米", "Move").expect("two");
        let error = manager.rename("One", "Two").expect_err("duplicate");
        assert_eq!(error.code(), "duplicate_name");
        assert_eq!(manager.presets()[0].name, "One", "untouched");
        assert_eq!(manager.presets()[1].name, "Two", "untouched");
    }

    #[test]
    fn renaming_to_an_invalid_name_is_refused() {
        let mut manager = PresetManager::new();
        manager.save("One", "上移 3 毫米", "Move").expect("seed");
        assert_eq!(
            manager.rename("One", "   ").expect_err("empty").code(),
            "name_empty"
        );
        let long = "x".repeat(presets::MAX_NAME_CHARS + 1);
        assert_eq!(
            manager.rename("One", &long).expect_err("too long").code(),
            "name_too_long"
        );
        assert_eq!(manager.presets()[0].name, "One", "untouched");
    }

    #[test]
    fn renaming_a_missing_preset_is_not_found() {
        let mut manager = PresetManager::new();
        manager.save("One", "上移 3 毫米", "Move").expect("seed");
        let error = manager.rename("Missing", "Other").expect_err("missing");
        assert_eq!(error.code(), "not_found");
        assert_eq!(manager.presets()[0].name, "One", "untouched");
    }

    #[test]
    fn deleting_removes_the_preset_and_a_missing_one_is_not_found() {
        let mut manager = PresetManager::new();
        manager.save("One", "上移 3 毫米", "Move").expect("one");
        manager.save("Two", "下移 3 毫米", "Move").expect("two");
        assert_eq!(manager.delete(" One ").expect("delete"), "One");
        assert_eq!(manager.count(), 1);
        assert_eq!(
            manager.delete("One").expect_err("gone").code(),
            "not_found"
        );
        assert_eq!(manager.presets()[0].name, "Two");
    }

    #[test]
    fn duplicating_copies_the_source_under_a_new_name() {
        let mut manager = PresetManager::new();
        manager
            .save("Up", "上移 3 毫米", "Move")
            .expect("seed");
        manager.duplicate("Up", "Copy").expect("duplicate");
        assert_eq!(manager.count(), 2);
        let copy = &manager.presets()[1];
        assert_eq!(copy.name, "Copy");
        assert_eq!(copy.category, "Move");
        assert_eq!(copy.instruction, "上移 3 毫米");
    }

    #[test]
    fn duplicating_onto_a_taken_name_is_refused() {
        let mut manager = PresetManager::new();
        manager.save("One", "上移 3 毫米", "Move").expect("one");
        manager.save("Two", "下移 3 毫米", "Move").expect("two");
        let error = manager.duplicate("One", "Two").expect_err("duplicate");
        assert_eq!(error.code(), "duplicate_name");
        assert_eq!(manager.count(), 2, "nothing added");
        let same = manager.duplicate("One", "One").expect_err("self");
        assert_eq!(same.code(), "duplicate_name");
        assert_eq!(manager.count(), 2, "nothing added");
    }

    #[test]
    fn duplicating_a_missing_source_is_not_found() {
        let mut manager = PresetManager::new();
        manager.save("One", "上移 3 毫米", "Move").expect("seed");
        let error = manager.duplicate("Missing", "Copy").expect_err("missing");
        assert_eq!(error.code(), "not_found");
    }

    #[test]
    fn import_preview_reports_count_names_and_conflicts() {
        let mut manager = PresetManager::new();
        manager.save("Up", "上移 3 毫米", "Move").expect("seed");
        let incoming = vec![
            sample("Up", "Move", "上移 6 毫米"),
            sample("Grow", "", "字号增加 20%"),
        ];
        let preview = manager.import_preview(&json_of(&incoming)).expect("preview");
        assert_eq!(preview.count, 2);
        assert_eq!(preview.names, vec!["Up".to_string(), "Grow".to_string()]);
        assert_eq!(preview.conflicts, vec!["Up".to_string()]);
    }

    #[test]
    fn import_preview_rejects_invalid_and_oversized_files() {
        let manager = PresetManager::new();
        assert_eq!(
            manager.import_preview(b"not json").expect_err("bad").code(),
            "bad_json"
        );
        let huge = vec![b' '; presets::MAX_IMPORT_BYTES + 1];
        assert_eq!(
            manager.import_preview(&huge).expect_err("large").code(),
            "too_large"
        );
    }

    #[test]
    fn merge_without_overwrite_keeps_existing_and_adds_new() {
        let mut manager = PresetManager::new();
        manager.save("Up", "上移 3 毫米", "Move").expect("seed");
        let incoming = vec![
            sample("Up", "Move", "上移 5 毫米"),
            sample("Grow", "", "字号增加 20%"),
        ];
        let outcome = manager.merge(&json_of(&incoming), false).expect("merge");
        assert_eq!(outcome.added, 1);
        assert_eq!(outcome.replaced, 0);
        assert_eq!(outcome.skipped, 1);
        assert_eq!(manager.count(), 2);
        assert_eq!(
            manager.presets()[0].instruction, "上移 3 毫米",
            "kept without overwrite"
        );
        assert!(manager.presets().iter().any(|preset| preset.name == "Grow"));
    }

    #[test]
    fn merge_with_overwrite_replaces_conflicts() {
        let mut manager = PresetManager::new();
        manager.save("Up", "上移 3 毫米", "Move").expect("seed");
        let incoming = vec![
            sample("Up", "Move", "上移 5 毫米"),
            sample("Grow", "", "字号增加 20%"),
        ];
        let outcome = manager.merge(&json_of(&incoming), true).expect("merge");
        assert_eq!(outcome.added, 1);
        assert_eq!(outcome.replaced, 1);
        assert_eq!(outcome.skipped, 0);
        assert_eq!(manager.count(), 2);
        assert_eq!(
            manager.presets()[0].instruction, "上移 5 毫米",
            "replaced with overwrite"
        );
    }

    #[test]
    fn export_round_trips_through_parse_import() {
        let mut manager = PresetManager::new();
        manager.save("Up", "上移 3 毫米", "Move").expect("up");
        manager
            .save("Grow", "字号增加 20%", "Font size")
            .expect("grow");
        let text = manager.export().expect("export");
        assert!(text.contains("\"version\": 1"), "{text}");
        let back = presets::parse_import(text.as_bytes()).expect("parse");
        assert_eq!(back.as_slice(), manager.presets());
    }

    #[test]
    fn export_of_an_empty_manager_is_refused() {
        let manager = PresetManager::new();
        assert_eq!(manager.export().expect_err("empty").code(), "no_presets");
    }

    #[test]
    fn the_list_limit_is_enforced_and_replacing_at_the_limit_still_works() {
        let mut manager = PresetManager::new();
        for index in 0..MAX_PRESETS {
            manager
                .save(&format!("Preset {index}"), "上移 3 毫米", "")
                .expect("save within limit");
        }
        assert_eq!(manager.count(), MAX_PRESETS);
        let error = manager
            .save("One more", "上移 3 毫米", "")
            .expect_err("limit");
        assert_eq!(error.code(), "too_many");
        assert_eq!(manager.count(), MAX_PRESETS);
        let replaced = manager
            .save("Preset 0", "下移 1 毫米", "New")
            .expect("replace at limit");
        assert_eq!(replaced, SaveResult::Replaced);
        assert_eq!(manager.count(), MAX_PRESETS);
        assert_eq!(manager.presets()[0].category, "New");
    }

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(PresetManagerError::NotFound.code(), "not_found");
        assert_eq!(
            PresetManagerError::Preset(PresetError::NameEmpty).code(),
            "name_empty"
        );
        assert_eq!(
            PresetManagerError::Preset(PresetError::InstructionTooLong).code(),
            "instruction_too_long"
        );
        assert_eq!(
            PresetManagerError::Preset(PresetError::UnsupportedVersion).code(),
            "unsupported_version"
        );
        assert_eq!(
            PresetManagerError::Preset(PresetError::DuplicateName).code(),
            "duplicate_name"
        );
    }

    #[test]
    fn display_is_fixed_english_and_the_error_trait_is_implemented() {
        assert_eq!(PresetManagerError::NotFound.to_string(), "preset not found");
        assert_eq!(
            PresetManagerError::Preset(PresetError::DuplicateName).to_string(),
            "a preset with that name already exists"
        );
        assert_eq!(
            PresetManagerError::Preset(PresetError::BadJson).to_string(),
            "preset file is not valid JSON"
        );
        fn assert_is_error<E: std::error::Error>(_: &E) {}
        assert_is_error(&PresetManagerError::NotFound);
    }

    #[test]
    fn extreme_inputs_are_refused_without_panicking() {
        let mut manager = PresetManager::new();
        let long_name = "a".repeat(presets::MAX_NAME_CHARS + 1);
        assert_eq!(
            manager
                .save(&long_name, "上移 3 毫米", "")
                .expect_err("name")
                .code(),
            "name_too_long"
        );
        let long_instruction = "a".repeat(presets::MAX_INSTRUCTION_BYTES + 1);
        assert_eq!(
            manager
                .save("Ok", &long_instruction, "")
                .expect_err("instruction")
                .code(),
            "instruction_too_long"
        );
        assert_eq!(
            manager.save("Ok", "上移 3 毫米", "").expect("valid"),
            SaveResult::Added
        );
        assert_eq!(
            manager.rename("missing", "other").expect_err("missing").code(),
            "not_found"
        );
        assert_eq!(
            manager.delete("missing").expect_err("missing").code(),
            "not_found"
        );
        assert_eq!(
            manager
                .duplicate("missing", "copy")
                .expect_err("missing")
                .code(),
            "not_found"
        );
        assert_eq!(
            manager
                .merge(br#"{"version":1,"presets":[]}"#, false)
                .expect_err("empty file")
                .code(),
            "no_presets"
        );
        assert_eq!(
            manager.merge(b"{bad", true).expect_err("bad json").code(),
            "bad_json"
        );
        let huge = vec![b' '; presets::MAX_IMPORT_BYTES + 1];
        assert_eq!(
            manager.merge(&huge, true).expect_err("large").code(),
            "too_large"
        );
    }
}
