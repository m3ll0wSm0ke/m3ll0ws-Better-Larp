use anyhow::{Context, Result, ensure};
use larp_settings::lmb_config::LmbConfig;
use larp_settings_core::presets::{self, BUILTIN_PRESETS, ImportedPreset, Preset};
use larp_settings_core::{
    registry::{PresetScope, RAW_BLOCK_REGISTRY, REGISTRY, SettingId},
    toml::{LmbDoc, LmbValue, migrate_in_place},
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn display_name(name: &str) -> &str {
    match name {
        "ps5_pro" => "PS5 Pro",
        "series_x" => "Series X",
        "series_s" => "Series S",
        "low_spec_8gb" => "Low-Spec 8GB",
        "high_end_pc" => "High-End PC",
        name => name,
    }
}

fn read_preset(path: &Path) -> Result<ImportedPreset> {
    ensure!(is_toml(path), "Choose a .toml preset");
    let bytes = crate::read(path, 2 << 20).context("Cannot read preset file")?;
    let text = std::str::from_utf8(&bytes).context("Preset file must be UTF-8 text")?;
    let mut imported = presets::import_preset(text)?;
    let name = imported.preset.name.trim();
    let path_like = name.contains(['/', '\\', ':']);
    if path_like {
        imported.stripped_keys.push("meta.name".into());
    }
    let name = if name == "Imported" || path_like {
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("Imported preset")
    } else {
        name
    };
    let name: String = name
        .chars()
        .filter(|ch| !ch.is_control() && !matches!(ch, '/' | '\\' | ':'))
        .take(80)
        .collect();
    imported.preset.name = if name.is_empty() {
        "Imported preset".into()
    } else {
        name
    };
    Ok(imported)
}

pub fn is_toml(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
}

pub fn discover(root: &Path) -> Vec<Preset> {
    let mut presets = BUILTIN_PRESETS.to_vec();
    let Ok(dir) = crate::inside(root, Path::new("presets")) else {
        return presets;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return presets;
    };
    let mut paths: Vec<_> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    paths.sort();
    for path in paths {
        if is_toml(&path)
            && let Ok(mut imported) = read_preset(&path)
        {
            make_unique(&presets, &mut imported.preset);
            presets.push(imported.preset);
        }
    }
    presets
}

fn make_unique(presets: &[Preset], preset: &mut Preset) {
    let original = preset.name.clone();
    let mut suffix = 1;
    while preset.name.eq_ignore_ascii_case("Custom")
        || presets.iter().any(|other| {
            other.name.eq_ignore_ascii_case(&preset.name)
                || display_name(&other.name).eq_ignore_ascii_case(display_name(&preset.name))
        })
    {
        suffix += 1;
        preset.name = format!("{original} ({suffix})");
    }
}

pub fn stage_import(
    root: &Path,
    path: &Path,
    library: &[Preset],
) -> Result<(ImportedPreset, PathBuf)> {
    let mut imported = read_preset(path)?;
    make_unique(library, &mut imported.preset);
    let dir = crate::inside(root, Path::new("presets"))?;
    fs::create_dir_all(&dir)?;
    let target = dir.join(format!("preset-{}.toml", crate::nonce()));
    let cleaned = presets::export_preset(&imported.preset.settings, &imported.preset.name);
    crate::atomic(&target, cleaned.as_bytes())?;
    Ok((imported, target))
}

mod legacy;

fn canonical_default(def: &larp_settings_core::registry::SettingDef) -> &'static str {
    match (def.default, def.kind) {
        ("on", larp_settings_core::registry::Kind::Bool) => "true",
        ("off", larp_settings_core::registry::Kind::Bool) => "false",
        (value, _) => value,
    }
}

fn post_v081_quality_settings_default(doc: &LmbDoc) -> bool {
    REGISTRY.iter().all(|def| {
        if def.id == SettingId::GraphicsPreset
            || def.preset_scope != PresetScope::Quality
            || legacy::V081_SETTINGS
                .iter()
                .any(|&(section, key, _)| section == def.section && key == def.key)
        {
            return true;
        }
        match doc
            .get(def.section, def.key)
            .and_then(LmbValue::scalar_text)
        {
            None => true,
            Some(value) => value.eq_ignore_ascii_case(canonical_default(def)),
        }
    })
}

pub fn settings_fingerprint(doc: &LmbDoc) -> String {
    let console = doc
        .get("meta", "console")
        .and_then(LmbValue::scalar_text)
        .unwrap_or_else(|| "series-x".into());
    let settings = REGISTRY
        .iter()
        .filter(|def| {
            def.id != SettingId::GraphicsPreset && def.preset_scope == PresetScope::Quality
        })
        .map(|def| (def.section, def.key, canonical_default(def)));
    fingerprint(
        doc,
        Some(console),
        settings,
        RAW_BLOCK_REGISTRY.iter().map(|def| def.key),
    )
}

pub fn legacy_v081_settings_fingerprint(doc: &LmbDoc) -> String {
    fingerprint(
        doc,
        None,
        legacy::V081_SETTINGS.iter().copied(),
        legacy::RAW_BLOCK.iter().copied(),
    )
}

pub fn legacy_v080_settings_fingerprint(doc: &LmbDoc) -> String {
    let settings = legacy::V081_SETTINGS
        .iter()
        .filter_map(|&(section, key, default)| {
            let default = match (section, key) {
                ("graphics", "fg_camera") | ("controls", "ds_ps5_feel") => return None,
                ("graphics", "sharpen_mode") => "nis",
                ("controls", "pad_first_person") => "square_dpad_down",
                _ => default,
            };
            Some((section, key, default))
        });
    fingerprint(doc, None, settings, legacy::RAW_BLOCK.iter().copied())
}

fn fingerprint(
    doc: &LmbDoc,
    console: Option<String>,
    settings: impl Iterator<Item = (&'static str, &'static str, &'static str)>,
    raw_block: impl Iterator<Item = &'static str>,
) -> String {
    let values = console
        .into_iter()
        .chain(settings.map(|(section, key, default)| {
            match doc.get(section, key) {
                Some(LmbValue::Array(items)) => items
                    .iter()
                    .filter_map(LmbValue::as_str)
                    .collect::<Vec<_>>()
                    .join(", "),
                value => value
                    .and_then(LmbValue::scalar_text)
                    .unwrap_or_else(|| default.to_owned()),
            }
        }))
        .chain(raw_block.map(|key| {
            doc.get("raw_block", key)
                .and_then(LmbValue::scalar_text)
                .unwrap_or_else(|| "default".into())
        }))
        .collect::<Vec<_>>();
    let data = serde_json::to_vec(&values).expect("setting values are strings");
    format!("{:x}", Sha256::digest(data))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetStamp {
    Missing,
    Current,
    Legacy,
    Modified,
}

fn matches_v080_low_spec_migrated_by_v081(doc: &LmbDoc, stored: &str) -> bool {
    if doc
        .get("meta", "launcher_preset")
        .and_then(LmbValue::as_str)
        != Some("low_spec_8gb")
    {
        return false;
    }
    let ui_half_is_default = match doc.get("graphics", "ui_half") {
        None => true,
        Some(value) => value
            .scalar_text()
            .is_some_and(|text| text.eq_ignore_ascii_case("default")),
    };
    if !ui_half_is_default {
        return false;
    }
    let mut pre_v081 = doc.clone();
    pre_v081.set("graphics", "ui_half", "half");
    stored == legacy_v080_settings_fingerprint(&pre_v081)
}

pub fn preset_stamp(doc: &LmbDoc) -> PresetStamp {
    let Some(stored) = doc
        .get("meta", "launcher_preset_settings")
        .and_then(LmbValue::as_str)
    else {
        return PresetStamp::Missing;
    };
    if stored == settings_fingerprint(doc) {
        PresetStamp::Current
    } else if post_v081_quality_settings_default(doc)
        && (stored == legacy_v081_settings_fingerprint(doc)
            || stored == legacy_v080_settings_fingerprint(doc)
            || matches_v080_low_spec_migrated_by_v081(doc, stored))
    {
        PresetStamp::Legacy
    } else {
        PresetStamp::Modified
    }
}

pub(crate) fn stamp_settings(doc: &mut LmbDoc) {
    let fingerprint = settings_fingerprint(doc);
    doc.set("meta", "launcher_preset_settings", fingerprint.as_str());
}

pub fn apply(cfg: &mut LmbConfig, preset: &Preset) {
    cfg.edit_document(|doc| {
        presets::apply_preset(doc, preset);
        let detected = presets::detect_active_preset(doc, &BUILTIN_PRESETS[..]);
        if detected == "Custom" {
            doc.remove("meta", "profile");
        } else {
            doc.set("meta", "profile", detected);
        }
        migrate_in_place(doc);
        // This launcher metadata only tracks the displayed name. Starting the
        // game always reads the copied settings above from the document.
        doc.set("meta", "launcher_preset", preset.name.as_str());
        stamp_settings(doc);
        // The preset as it is now: nothing left for [`adopt_reflex_off`].
        doc.set(LATENCY_ADOPTED.0, LATENCY_ADOPTED.1, LATENCY_ADOPTED.2);
    });
}

/// Says in a settings file that [`adopt_reflex_off`] has seen it.
const LATENCY_ADOPTED: (&str, &str, &str) = ("meta", "latency_default", "off");

/// 2.0 has Reflex off by default. Once for each settings file: whoever still has a built-in
/// preset with the latency mode that preset had before gets the new one. A latency mode
/// chosen by hand, or beside other settings than a preset's, stays. True if the file changed.
pub fn adopt_reflex_off(cfg: &mut LmbConfig) -> bool {
    const DONE: (&str, &str, &str) = LATENCY_ADOPTED;
    let mut changed = false;
    cfg.edit_document(|doc| {
        if doc.get(DONE.0, DONE.1).and_then(LmbValue::as_str) == Some(DONE.2) {
            return;
        }
        changed = true;
        let on_preset = doc
            .get("meta", "launcher_preset_settings")
            .and_then(LmbValue::as_str)
            .is_some_and(|fingerprint| fingerprint == settings_fingerprint(doc));
        let named = doc
            .get("meta", "launcher_preset")
            .and_then(LmbValue::as_str)
            .map(str::to_owned);
        let mode = doc
            .get("graphics", "latency_mode")
            .and_then(LmbValue::as_str)
            .map(str::to_owned);
        let mut with_off = doc.clone();
        with_off.set("graphics", "latency_mode", "off");
        let before = |preset: &str| match preset {
            "ps5_pro" | "series_x" | "high_end_pc" => "reflex_boost",
            _ => "reflex",
        };
        let still_on = BUILTIN_PRESETS.iter().any(|preset| {
            named.as_deref().is_none_or(|name| name == preset.name)
                && mode.as_deref() == Some(before(&preset.name))
                && presets::detect_active_preset(&with_off, std::slice::from_ref(preset))
                    == preset.name
        });
        if still_on {
            doc.set("graphics", "latency_mode", "off");
            if on_preset {
                let fingerprint = settings_fingerprint(doc);
                doc.set("meta", "launcher_preset_settings", fingerprint.as_str());
            }
        }
        doc.set(DONE.0, DONE.1, DONE.2);
    });
    changed
}

/// Match the exact template name, display name, or an older CLI spelling.
pub fn find<'a>(presets: &'a [Preset], name: &str) -> Option<&'a Preset> {
    let name = name.trim();
    let normalized = name.replace([' ', '-', '_'], "");
    let equivalent = |label: &str| {
        label
            .replace([' ', '-', '_'], "")
            .eq_ignore_ascii_case(&normalized)
    };
    presets
        .iter()
        .find(|preset| {
            preset.name.eq_ignore_ascii_case(name)
                || display_name(&preset.name).eq_ignore_ascii_case(name)
        })
        .or_else(|| {
            presets
                .iter()
                .find(|preset| equivalent(&preset.name) || equivalent(display_name(&preset.name)))
        })
        .or_else(|| {
            let id = match LmbConfig::canonical_profile_name(name)? {
                "low-end" | "low-spec" => "low_spec_8gb",
                "high-end" => "high_end_pc",
                _ => return None,
            };
            presets.iter().find(|preset| preset.name == id)
        })
}

#[cfg(test)]
mod reflex_off_tests {
    use super::*;

    /// A settings file as an older launcher left it: the preset, with its latency mode of then.
    fn older(preset: &str, latency: &str) -> LmbConfig {
        let mut cfg = LmbConfig::default();
        apply(&mut cfg, find(&BUILTIN_PRESETS[..], preset).unwrap());
        cfg.edit_document(|doc| {
            doc.set("graphics", "latency_mode", latency);
            doc.remove("meta", "latency_default");
            let fingerprint = settings_fingerprint(doc);
            doc.set("meta", "launcher_preset_settings", fingerprint.as_str());
        });
        cfg
    }

    fn latency(cfg: &LmbConfig) -> String {
        cfg.document()
            .get("graphics", "latency_mode")
            .and_then(LmbValue::as_str)
            .unwrap_or("-")
            .to_owned()
    }

    #[test]
    fn a_preset_as_it_was_gets_reflex_off_once_and_stays_that_preset() {
        for (preset, was) in [
            ("ps5_pro", "reflex_boost"),
            ("series_x", "reflex_boost"),
            ("series_s", "reflex"),
            ("low_spec_8gb", "reflex"),
            ("high_end_pc", "reflex_boost"),
        ] {
            let mut cfg = older(preset, was);
            assert!(adopt_reflex_off(&mut cfg));
            assert_eq!(latency(&cfg), "off", "{preset}");
            let doc = cfg.document();
            assert_eq!(
                presets::detect_active_preset(&doc, &BUILTIN_PRESETS[..]),
                preset
            );
            assert_eq!(
                doc.get("meta", "launcher_preset_settings")
                    .and_then(LmbValue::as_str),
                Some(settings_fingerprint(&doc).as_str()),
                "{preset}: still shown as the preset"
            );
            // Turned on by hand afterwards: never taken away again.
            cfg.edit_document(|doc| doc.set("graphics", "latency_mode", was));
            assert!(!adopt_reflex_off(&mut cfg));
            assert_eq!(latency(&cfg), was, "{preset}");
        }
    }

    #[test]
    fn a_latency_mode_chosen_by_hand_stays() {
        // Another mode than the preset had.
        let mut cfg = older("series_s", "reflex_boost");
        assert!(adopt_reflex_off(&mut cfg));
        assert_eq!(latency(&cfg), "reflex_boost");
        // Other settings than the preset's.
        let mut cfg = older("series_s", "reflex");
        cfg.edit_document(|doc| doc.set("graphics", "upscaler", "fsr"));
        assert!(adopt_reflex_off(&mut cfg));
        assert_eq!(latency(&cfg), "reflex");
    }
}
