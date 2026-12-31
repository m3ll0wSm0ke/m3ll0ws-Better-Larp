use super::rows::{self, ROWS};
use larp_settings::lmb_config::LmbConfig;
use larp_settings_core::{presets::Preset, toml::LmbDoc};

pub(crate) const PILL: &str = "Beer RR (Crisp Reflections)";
pub(crate) const NEEDS_RTX: &str =
    "Beer RR needs an NVIDIA RTX GPU (it runs on DLSS Ray Reconstruction)";

fn value(doc: &LmbDoc, key: &str) -> String {
    ROWS[rows::index(key)].value(doc)
}

/// Larp More Better 0.9 retired raw reflections: Ray Reconstruction itself now keeps reflections,
/// water and glass clean, so better ray tracing is DLSS with Ray Reconstruction.
pub(crate) fn is_on(doc: &LmbDoc) -> bool {
    value(doc, "upscaler") == "dlss" && value(doc, "ray_reconstruction") == "on"
}

pub(crate) fn note() -> String {
    "Better ray tracing on · DLSS and Ray Reconstruction · with the next launch".into()
}

pub(crate) const KEYS: [&str; 3] = ["upscaler", "ray_reconstruction", "rt_ultra"];

/// Whether the preset brings it by itself.
pub(crate) fn in_preset(preset: &Preset) -> bool {
    is_on(&preset.settings)
}

/// Puts everything `enable` touches back to what the preset has.
pub(crate) fn as_preset(doc: &mut LmbDoc, preset: &Preset) {
    for key in KEYS {
        match preset.settings.get("graphics", key) {
            Some(v) => doc.set("graphics", key, v.clone()),
            None => {
                doc.remove("graphics", key);
            }
        }
    }
}

pub(crate) fn enable(cfg: &mut LmbConfig) -> String {
    // RT Quality stays as it is: "crisp" on top cost more and brought a hitch on the Series S preset (2026-12-23).
    for (key, wanted) in [("upscaler", "dlss"), ("ray_reconstruction", "on")] {
        ROWS[rows::index(key)].set(cfg, wanted);
    }
    note()
}
