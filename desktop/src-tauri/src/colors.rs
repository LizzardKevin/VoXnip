//! Recently committed annotation colors, shared by the editor and settings.
use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

static FILE: OnceLock<PathBuf> = OnceLock::new();
static COLORS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub fn init(file: PathBuf) {
    let saved: Vec<u32> = fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut list = COLORS.lock().unwrap();
    for rgb in saved.into_iter().take(10).rev().filter(|&v| v <= 0xffffff) {
        push(&mut list, rgb);
    }
    let _ = FILE.set(file);
}

fn push(list: &mut Vec<u32>, color: u32) {
    list.retain(|&item| item != color);
    list.insert(0, color);
    list.truncate(10);
}

#[tauri::command]
pub fn recent_colors() -> Vec<u32> {
    COLORS.lock().unwrap().clone()
}

#[tauri::command]
pub fn remember_color(color: u32) {
    let Some(path) = FILE.get() else { return };
    let mut list = COLORS.lock().unwrap();
    if color > 0xffffff || list.first() == Some(&color) {
        return;
    }
    push(&mut list, color);
    let tmp = path.with_extension("tmp");
    if fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| fs::write(&tmp, serde_json::to_vec(&*list)?))
        .and_then(|_| fs::rename(&tmp, path))
        .is_err()
    {
        eprintln!("无法保存最近颜色");
    }
}

#[test]
fn recent_colors_move_to_front_and_evict_only_the_oldest() {
    let mut list = vec![];
    for color in 0..11 {
        push(&mut list, color);
    }
    push(&mut list, 5);
    assert_eq!(list, [5, 10, 9, 8, 7, 6, 4, 3, 2, 1]);
}
