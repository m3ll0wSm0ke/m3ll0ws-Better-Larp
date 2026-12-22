//! Records the camera's path while someone plays (`LARP_ROUTE_RECORD=<path>`), as a `LARP_BENCH_ROUTE`
//! file: drive or walk once, and the same path can be flown again before and after each change.
//!
//! Every half second of play, one `point <t> <x> <y> <z> <pitch> <yaw>` line is added to a single
//! zone. The file is complete after every line, so a crash or a quit keeps what was recorded. Nothing
//! runs when the variable is unset (one relaxed load in the `PLAYER_PED_ID` detour), and recording
//! is refused while a bench route flies the camera.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::spawn_spot::{Native, call_native, from_vector};

const GET_FINAL_RENDERED_CAM_COORD: Native = Native { rva: 0x3CD2F10, cells: 0 };
const GET_FINAL_RENDERED_CAM_ROT: Native = Native { rva: 0x3CD3090, cells: 1 };
const ROT_ORDER_YAW_PITCH_ROLL: u64 = 2;
/// A point every half second: enough to follow a car at 200 km/h through turns.
const EVERY_SEC: f32 = 0.5;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Option<Recorder>> = Mutex::new(None);

struct Recorder {
    file: File,
    started: Option<Instant>,
    last: f32,
    points: u32,
}

#[inline]
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// The route file's head: one zone that the recorded points fill.
fn header(name: &str) -> String {
    format!("# Recorded by LARP_ROUTE_RECORD: the camera's path while playing.\nroute {name}\nsettle 2\nzone recorded\n")
}

/// One point line, in the bench route's format (`[pitch, roll, yaw]` in degrees in, pitch and yaw out).
fn point_line(t: f32, pos: [f32; 3], rot: [f32; 3]) -> Option<String> {
    let all = [t, pos[0], pos[1], pos[2], rot[0], rot[2]];
    all.iter().all(|v| v.is_finite()).then(|| {
        format!("point {t:.2} {:.2} {:.2} {:.2} {:.2} {:.2}\n", pos[0], pos[1], pos[2], rot[0], rot[2])
    })
}

/// Opens the file named by `LARP_ROUTE_RECORD` (no-op when unset, or when a bench route will fly).
pub fn init(bench_route_active: bool) {
    let Some(path) = std::env::var_os("LARP_ROUTE_RECORD").filter(|v| !v.is_empty()).map(PathBuf::from) else {
        return;
    };
    if bench_route_active {
        eprintln!("route_record: not recording while LARP_BENCH_ROUTE flies the camera");
        return;
    }
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("recorded").replace(char::is_whitespace, "_");
    match File::create(&path).and_then(|mut f| f.write_all(header(&name).as_bytes()).map(|()| f)) {
        Ok(file) => {
            eprintln!("route_record: recording the camera's path to {}", path.display());
            *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Recorder { file, started: None, last: -EVERY_SEC, points: 0 });
            ACTIVE.store(true, Ordering::Release);
        }
        Err(e) => eprintln!("route_record: cannot write {}: {e}", path.display()),
    }
}

/// Called on the script thread from the `PLAYER_PED_ID` detour.
pub fn on_script_tick(base: usize) {
    let Ok(mut guard) = STATE.try_lock() else { return };
    let Some(rec) = guard.as_mut() else { return };
    let now = Instant::now();
    let t = rec.started.get_or_insert(now).elapsed().as_secs_f32();
    if t - rec.last < EVERY_SEC {
        return;
    }
    // SAFETY: natives called on the title's script thread, as `bench_route` does.
    let pos = unsafe { call_native(base, GET_FINAL_RENDERED_CAM_COORD, &[]) }.map(from_vector);
    let rot = unsafe { call_native(base, GET_FINAL_RENDERED_CAM_ROT, &[ROT_ORDER_YAW_PITCH_ROLL]) }
        .map(|c| from_vector(c).map(f32::to_degrees));
    let (Some(pos), Some(rot)) = (pos, rot) else { return };
    // The camera sits at the map's origin until the world is in: skip those.
    if pos == [0.0; 3] {
        return;
    }
    let Some(line) = point_line(t, pos, rot) else { return };
    rec.last = t;
    if rec.file.write_all(line.as_bytes()).and_then(|()| rec.file.flush()).is_err() {
        ACTIVE.store(false, Ordering::Relaxed);
        return;
    }
    rec.points += 1;
    if rec.points % 120 == 0 {
        eprintln!("route_record: {} points ({:.0} s)", rec.points, t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_file_is_a_route_the_bench_can_fly() {
        let mut text = header("fast_drive");
        text += &point_line(0.0, [10.0, 20.0, 30.0], [-5.0, 0.0, 170.0]).unwrap();
        text += &point_line(0.5, [12.5, 21.0, 30.5], [-4.0, 0.0, -175.0]).unwrap();
        let route = crate::bench_route::parse_route(&text).expect("the bench reads it");
        assert_eq!(route.zones.len(), 1);
        assert_eq!(route.zones[0].points.len(), 2);
        assert_eq!(route.zones[0].points[1], [0.5, 12.5, 21.0, 30.5, -4.0, -175.0]);
    }

    #[test]
    fn a_point_that_is_not_a_number_is_left_out() {
        assert!(point_line(1.0, [f32::NAN, 0.0, 0.0], [0.0; 3]).is_none());
        assert!(point_line(1.0, [0.0; 3], [0.0, 0.0, f32::INFINITY]).is_none());
    }
}
