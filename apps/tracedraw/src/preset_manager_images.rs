//! Image prompts are text, not assistant commands. Their versioned files and
//! settings require image_prompts and prompt, so the two readers cannot be
//! mistaken for each other even when a prompt looks like a valid command.
use super::{
    presets, ImportPreview, MergeOutcome, PresetError, PresetManager, PresetManagerError,
    SaveResult, MAX_PRESETS,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;

type Error = PresetManagerError;
use super::PresetManagerError::Preset as Invalid;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Prompt<'a> {
    name: Cow<'a, str>,
    prompt: Cow<'a, str>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File<'a> {
    version: u32,
    image_prompts: Vec<Prompt<'a>>,
}

fn file(manager: &PresetManager) -> File<'_> {
    File {
        version: presets::FORMAT_VERSION,
        image_prompts: manager
            .presets()
            .iter()
            .map(|p| Prompt {
                name: Cow::Borrowed(&p.name),
                prompt: Cow::Borrowed(&p.instruction),
            })
            .collect(),
    }
}

pub(crate) fn serialize<S: Serializer>(
    manager: &PresetManager,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    file(manager).serialize(serializer)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<PresetManager, D::Error> {
    // Damage to this optional list must not reset unrelated preferences.
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(File::deserialize(value)
        .ok()
        .and_then(|f| checked(f).ok())
        .unwrap_or_default())
}

fn checked(file: File<'_>) -> Result<PresetManager, Error> {
    if file.version != presets::FORMAT_VERSION {
        return Err(Invalid(PresetError::UnsupportedVersion));
    }
    if file.image_prompts.is_empty() {
        return Err(Invalid(PresetError::NoPresets));
    }
    if file.image_prompts.len() > MAX_PRESETS {
        return Err(Invalid(PresetError::TooMany));
    }
    let mut incoming = PresetManager::new();
    for row in file.image_prompts {
        if incoming.contains(&row.name) {
            return Err(Invalid(PresetError::DuplicateName));
        }
        incoming.save_prompt(&row.name, &row.prompt)?;
    }
    Ok(incoming)
}

#[derive(Clone, Debug)]
pub(crate) struct Incoming {
    items: PresetManager,
    pub(crate) preview: ImportPreview,
}

impl PresetManager {
    pub(crate) fn save_prompt(&mut self, name: &str, prompt: &str) -> Result<SaveResult, Error> {
        // Built-in image chips separate paragraphs with two newlines. A newline
        // takes one byte just like a space for the single-line preset checks.
        let prompt = prompt.trim();
        if prompt.len() > presets::MAX_INSTRUCTION_BYTES {
            return Err(Invalid(PresetError::InstructionTooLong));
        }
        if !prompt.contains('\n') {
            return self.save(name, prompt, "");
        }
        let result = self.save(name, &prompt.replace('\n', " "), "")?;
        if let Some(saved) = self.presets.iter_mut().find(|p| p.name == name.trim()) {
            saved.instruction = prompt.to_owned();
        }
        Ok(result)
    }

    pub(crate) fn export_prompts(&self) -> Result<Vec<u8>, Error> {
        if self.is_empty() {
            return Err(Invalid(PresetError::NoPresets));
        }
        let bytes = serde_json::to_vec(&file(self)).map_err(|_| Invalid(PresetError::BadJson))?;
        if bytes.len() > presets::MAX_IMPORT_BYTES {
            return Err(Invalid(PresetError::TooLarge));
        }
        Ok(bytes)
    }

    pub(crate) fn preview_prompts(&self, bytes: &[u8]) -> Result<Incoming, Error> {
        if bytes.len() > presets::MAX_IMPORT_BYTES {
            return Err(Invalid(PresetError::TooLarge));
        }
        let items =
            checked(serde_json::from_slice(bytes).map_err(|_| Invalid(PresetError::BadJson))?)?;
        let preview = self.preview(items.presets());
        Ok(Incoming { items, preview })
    }

    pub(crate) fn merge_prompts(
        &mut self,
        incoming: &Incoming,
        overwrite: bool,
    ) -> Result<MergeOutcome, Error> {
        let mut next = self.clone();
        let mut outcome = MergeOutcome {
            added: 0,
            replaced: 0,
            skipped: 0,
        };
        for row in incoming.items.presets() {
            if !overwrite && next.contains(&row.name) {
                outcome.skipped += 1;
                continue;
            }
            match next.save_prompt(&row.name, &row.instruction)? {
                SaveResult::Added => outcome.added += 1,
                SaveResult::Replaced => outcome.replaced += 1,
            }
        }
        *self = next;
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_files_round_trip_and_require_a_choice_before_replacing() {
        let mut local = PresetManager::new();
        local.save_prompt("Sky", "Clouds").unwrap();
        let mut other = PresetManager::new();
        other.save_prompt("Sky", "Stars\n\nTwilight").unwrap();
        other.save_prompt("Sea", "Blue waves").unwrap();
        let data = other.export_prompts().unwrap();
        let incoming = local.preview_prompts(&data).unwrap();
        assert_eq!(incoming.preview.names, ["Sky", "Sea"]);
        assert_eq!(incoming.preview.conflicts, ["Sky"]);
        assert_eq!(local.count(), 1);
        assert_eq!(local.presets()[0].instruction, "Clouds");
        let kept = local.merge_prompts(&incoming, false).unwrap();
        assert_eq!((kept.added, kept.replaced, kept.skipped), (1, 0, 1));
        assert_eq!(local.presets()[0].instruction, "Clouds");
        let fresh = local.preview_prompts(&data).unwrap();
        let replaced = local.merge_prompts(&fresh, true).unwrap();
        assert_eq!(
            (replaced.added, replaced.replaced, replaced.skipped),
            (0, 2, 0)
        );
        assert_eq!(local.export_prompts().unwrap(), data);
        assert_eq!(local.presets()[0].instruction, "Stars\n\nTwilight");

        // An assistant instruction file cannot be loaded as image prompts,
        // and the assistant must never accept an image prompt file.
        assert!(presets::parse_import(&data).is_err());
        let commands = other.presets().last().unwrap();
        let command_file = presets::export_json(std::slice::from_ref(commands)).unwrap();
        assert!(local.preview_prompts(command_file.as_bytes()).is_err());
    }

    #[test]
    fn bad_or_incomplete_files_and_full_merges_are_atomic() {
        let mut manager = PresetManager::new();
        for n in 0..MAX_PRESETS {
            manager.save_prompt(&format!("Item {n}"), "old").unwrap();
        }
        let before = manager.export_prompts().unwrap();
        for invalid in [
            "{",
            "{}",
            r#"{"image_prompts":[{"name":"A","prompt":"Z"}]}"#,
            r#"{"version":2,"image_prompts":[{"name":"A","prompt":"Z"}]}"#,
            r#"{"version":1,"image_prompts":[]}"#,
            r#"{"version":1,"image_prompts":[{"name":"A"}]}"#,
            r#"{"version":1,"image_prompts":[{"prompt":"Z"}]}"#,
            r#"{"version":1,"image_prompts":[{"name":"A","prompt":"Z","instruction":"X"}]}"#,
            r#"{"version":1,"image_prompts":[{"name":"A","prompt":"Z"},{"name":" A ","prompt":"Y"}]}"#,
            r#"{"version":1,"image_prompts":[{"name":"A","prompt":"Z"},{"name":"B","prompt":""}]}"#,
        ] {
            assert!(manager.preview_prompts(invalid.as_bytes()).is_err());
        }
        let too_big = vec![b' '; presets::MAX_IMPORT_BYTES + 1];
        assert_eq!(
            manager.preview_prompts(&too_big).unwrap_err(),
            Invalid(PresetError::TooLarge)
        );
        let mut source = PresetManager::new();
        source.save_prompt("Item 0", "new").unwrap();
        source.save_prompt("Extra", "must not fit").unwrap();
        let import = manager
            .preview_prompts(&source.export_prompts().unwrap())
            .unwrap();
        for overwrite in [true, false] {
            assert_eq!(
                manager.merge_prompts(&import, overwrite),
                Err(Invalid(PresetError::TooMany))
            );
            assert_eq!(manager.export_prompts().unwrap(), before);
        }
    }

    #[test]
    fn settings_keep_image_prompts_separate_and_survive_reset() {
        use crate::settings::Settings;
        let mut old: Settings = serde_json::from_str("{}").unwrap();
        assert!(old.image_prompt_presets.is_empty());
        assert!(!serde_json::to_string(&old)
            .unwrap()
            .contains("image_prompt_presets"));
        old.image_prompt_presets
            .save_prompt("Ridge", "Blue\n\nHills")
            .unwrap();
        let bytes = serde_json::to_vec(&old).unwrap();
        let restored: Settings = serde_json::from_slice(&bytes).unwrap();
        let reset = restored.reset_keeping_history();
        assert!(reset.assistant_presets.is_empty());
        assert_eq!(
            reset.image_prompt_presets.presets(),
            old.image_prompt_presets.presets()
        );
        let bad: Settings =
            serde_json::from_str(r#"{"image_prompt_presets":{"wrong":true},"language":"de"}"#)
                .unwrap();
        assert!(bad.image_prompt_presets.is_empty());
        assert_eq!(bad.language, "de");
    }
}
