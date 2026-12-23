use super::rows::{self, ROWS};
use larp_settings::lmb_config::LmbConfig;
use larp_settings_core::{presets::Preset, toml::LmbDoc};

pub(crate) const PILL: &str = "Beer RR (Crisp Reflections)";
pub(crate) const NEEDS_RTX: &str =
    "Beer RR needs an NVIDIA RTX GPU (it runs on DLSS Ray Reconstruction)";
pub(crate) const INACTIVE: &str = "Inactive: needs RTX + DLSS + Ray Reconstruction";

fn value(doc: &LmbDoc, key: &str) -> String {
    ROWS[rows::index(key)].value(doc)
}

pub(crate) fn is_on(doc: &LmbDoc) -> bool {
    value(doc, "rr_raw") == "on"
}

pub(crate) fn note() -> String {
    "Better ray tracing on · also DLSS and Ray Reconstruction · with the next launch".into()
}

pub(crate) const KEYS: [&str; 5] = ["upscaler", "ray_reconstruction", "rt_ultra", "rr_rt_blend", "rr_raw"];

/// Whether the preset brings it by itself.
pub(crate) fn in_preset(preset: &Preset) -> bool {
    value(&preset.settings, "rr_raw") == "on"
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
    for (key, wanted) in [
        ("upscaler", "dlss"),
        ("ray_reconstruction", "on"),
        ("rr_rt_blend", "off"),
        ("rr_raw", "on"),
    ] {
        ROWS[rows::index(key)].set(cfg, wanted);
    }
    note()
}
