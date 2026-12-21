//! The F10 menu drawn by the software renderer, as a player sees it: with `LARP_MENU_SHOTS=<folder>` the pictures
//! are written there. Without it the test still draws them and checks the join code strip is there.
use std::path::PathBuf;

use larp_ingame_ui::host::JoinCode;
use larp_ingame_ui::input::{InputEvent, InputKind, Key};
use larp_ingame_ui::settings::{SettingId, Settings, value};
use larp_ingame_ui::showcase::{RecordingHost, display_4k};
use larp_ingame_ui::OverlayShell;
use larp_ui::backdrop;
use larp_ui::primitives::{FramePacket, OutputSpec};
use larp_ui::raster::{Image, render};
use larp_ui::shade::UiParams;
use larp_ui::text::{ATLAS_SIZE, TextSystem};

const W: u32 = 1920;
const H: u32 = 1080;

fn menu(code: Option<&str>) -> Image {
    let quiet = Settings::defaults().with(SettingId::BootHint, value::OFF).with(SettingId::PerfHud, value::HUD_OFF);
    let spec = OutputSpec::new(W, H, 1);
    let mut shell = OverlayShell::new(quiet, display_4k(), 0.0);
    let mut host = RecordingHost::default();
    let mut text = TextSystem::new();
    let mut packet = FramePacket::with_capacity();
    if let Some(code) = code {
        shell.set_join_code(JoinCode::format(format_args!("{code}")));
    }
    let mut t = 0.1;
    for down in [true, false] {
        shell.handle(InputEvent { t, kind: InputKind::Key { key: Key::F10, down } }, &mut host);
    }
    for _ in 0..90 {
        t += 1.0 / 60.0;
        shell.tick(t, &mut host);
    }
    let mask = shell.build(&mut packet, &mut text, spec, 1).unwrap();
    assert_ne!(mask, 0);
    let scene = backdrop::dusk(W, H);
    render(&packet, &scene, text.atlas().pixels(), ATLAS_SIZE, UiParams::default())
}

fn save(name: &str, img: &Image) {
    let Some(dir) = std::env::var_os("LARP_MENU_SHOTS").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    larp_ui::soft::write_png(img, &dir.join(name)).unwrap();
}

#[test]
fn the_first_page_shows_the_join_code_strip() {
    let code = format!("MP-{}-SECRETWORD", "k3v9x2mq7a".repeat(5) + "zz");
    let with = menu(Some(&code));
    let without = menu(None);
    save("menu_quick_join_code_1080p.png", &with);
    save("menu_quick_no_code_1080p.png", &without);
    let short = menu(Some("K7QX-M2PA-9TRF-W4HN"));
    save("menu_quick_short_code_1080p.png", &short);
    assert!(short.rgba != with.rgba && short.rgba != without.rgba);
    let differ = with.rgba.chunks_exact(4).zip(without.rgba.chunks_exact(4)).filter(|(a, b)| a != b).count();
    assert!(differ > 5_000, "the strip and the moved rows change the picture: {differ} pixels");
}
