use super::*;
use crate::markup::{Mark, Point, Style, Tool};

fn sample() -> Pin {
    Pin {
        original: Image {
            width: 64,
            height: 32,
            pixels: vec![0xff112233; 64 * 32],
        },
        doc: Doc::default(),
    }
}

#[test]
fn tool_variants_follow_new_settings_when_an_existing_pin_is_reopened() {
    use crate::config::{editor::ToolId, Config};
    use std::sync::{Arc, Mutex};

    let settings = Arc::new(Mutex::new(Config::default()));
    let mut pinned = Config::capture_options(&settings);
    pinned.editor.pin_top = false;
    let mut updated = Config::default();
    updated.editor.tool_variants = serde_json::from_value(serde_json::json!({
        "pen": "voice", "count": "text", "arrow": "polyline"
    }))
    .unwrap();
    updated.editor.order.swap(0, 4);
    updated.editor.toolkeys.insert(ToolId::Pen, 'K');
    updated.editor.invisible.push(ToolId::Erase);
    updated.validate().unwrap();
    *settings.lock().unwrap() = updated.clone();
    refresh_toolbar(&mut pinned);
    assert_eq!(pinned.editor.tool_variants, updated.editor.tool_variants);
    assert_eq!(pinned.editor.order, updated.editor.order);
    assert_eq!(pinned.editor.invisible, updated.editor.invisible);
    assert_eq!(pinned.editor.toolkeys, updated.editor.toolkeys);
    assert!(!pinned.editor.pin_top);
}

#[test]
fn frame_rebuilds_from_original_through_undo_and_redo() {
    let mut pin = sample();
    let mut stroke = Mark::new(Tool::Pen, Point { x: 5, y: 12 }, &Style::default(), 30);
    stroke.drag(Point { x: 44, y: 12 }, false);
    assert!(pin.doc.add(stroke));
    let frame = pin.render().unwrap();
    assert_eq!((frame.width, frame.height), (64, 32));
    assert_ne!(frame.pixels[12 * 64 + 24], 0xff112233);
    assert!(pin.doc.undo());
    assert_eq!(pin.render().unwrap().pixels, pin.original.pixels);
    assert!(pin.doc.redo());
    assert_eq!(pin.render().unwrap().pixels, frame.pixels);
    pin.original.pixels.pop();
    assert!(pin.render().is_none());
}

#[test]
fn fine_wheel_deltas_keep_pointer_over_the_same_pixel_on_negative_monitor() {
    let mut zoom = Zoom::default();
    assert_eq!(zoom.wheel(40), None);
    assert_eq!(zoom.wheel(80), Some(110));
    let anchor = POINT { x: -1300, y: -500 };
    let rect = RECT {
        left: -1502,
        top: -602,
        right: -1098,
        bottom: -398,
    };
    let (x, y) = view::anchored(rect, anchor, 440, 220);
    assert_eq!((x, y), (-1522, -612));
    assert_eq!(zoom.wheel(-120), Some(100));
}

#[test]
fn shortcuts_do_not_confuse_edit_with_the_editor_eraser_or_system_keys() {
    use menu::{key, Action::*};
    assert_eq!(key(VK_E, false, false), Some(Edit));
    assert_eq!(key(VK_E, true, false), None);
    assert_eq!(key(VK_Z, true, false), Some(Undo));
    assert_eq!(key(VK_Z, true, true), Some(Redo));
    assert_eq!(key(VK_Y, true, false), Some(Redo));
    assert_eq!(key(VK_C, true, false), Some(Copy));
    assert_eq!(key(VK_S, true, false), Some(Save));
    assert_eq!(key(VK_C, false, false), None);
}

#[test]
fn close_all_addresses_multiple_hidden_pins_only() {
    let mut options = crate::config::Config::default().options();
    options.editor.pin_alpha = 50;
    options.editor.pin_top = false;
    unsafe {
        let pin = sample();
        let a = Window::new(&pin.original, &options, 100, 90).unwrap();
        options.editor.pin_top = true;
        let b = Window::new(&pin.original, &options, 140, 130).unwrap();
        let mut alpha = 0;
        assert_ne!(
            GetLayeredWindowAttributes(a.0, null_mut(), &mut alpha, null_mut()),
            0
        );
        assert_eq!(alpha, 128);
        assert_eq!(
            GetWindowLongPtrW(a.0, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST,
            0
        );
        assert_ne!(
            GetWindowLongPtrW(b.0, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST,
            0
        );
        // Transparent, non-activating window: exercise the same hide, redraw
        // and reveal path without touching the foreground or the clipboard.
        options.editor.pin_alpha = 0;
        let mut image = pin.render().unwrap().0;
        for color in [0xff112233, 0xff664422] {
            image.pixels.fill(color);
            a.show(&image, &options).unwrap();
            assert_ne!(
                GetLayeredWindowAttributes(a.0, null_mut(), &mut alpha, null_mut()),
                0
            );
            assert_eq!(alpha, 0);
            assert_ne!(GetActiveWindow(), a.0);
            let dc = GetDC(a.0);
            let pixel = GetPixel(dc, BORDER, BORDER);
            ReleaseDC(a.0, dc);
            ShowWindow(a.0, SW_HIDE);
            assert_eq!(pixel, color.swap_bytes() >> 8);
        }
        let mut context = MSG::default();
        SendMessageW(a.0, WM_CONTEXTMENU, a.0 as usize, -1);
        assert_ne!(
            PeekMessageW(&mut context, a.0, view::CONTEXT, view::CONTEXT, PM_REMOVE),
            0
        );
        assert_eq!(context.lParam, -1);
        let other = CreateWindowExW(
            0,
            w!("STATIC"),
            null_mut(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null_mut()),
            null_mut(),
        );
        assert!(!other.is_null());
        close_all();
        let mut message = MSG::default();
        for pin in [a.0, b.0] {
            assert_eq!(IsWindowVisible(pin), 0);
            assert_ne!(
                PeekMessageW(&mut message, pin, WM_CLOSE, WM_CLOSE, PM_REMOVE),
                0
            );
        }
        assert_eq!(
            PeekMessageW(&mut message, other, WM_CLOSE, WM_CLOSE, PM_REMOVE),
            0
        );
        DestroyWindow(other);
    }
}

#[test]
fn frame_pixels_are_upright_and_do_not_cover_image_edges() {
    let image = Image {
        width: 2,
        height: 2,
        pixels: vec![0xff112233, 0xff445566, 0xff778899, 0xffaabbcc],
    };
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let bitmap = CreateBitmap(8, 8, 1, 32, null_mut());
        let previous = SelectObject(dc, bitmap);
        for size in [6, 8] {
            let rect = RECT {
                left: 0,
                top: 0,
                right: size,
                bottom: size,
            };
            assert!(view::draw(dc, rect, &image, 0xc4f678));
            assert_eq!(GetPixel(dc, 0, 0), 0x302520);
            assert_eq!(GetPixel(dc, 1, 1), 0x78f6c4);
            assert_eq!(GetPixel(dc, 2, 2), 0x332211);
            assert_eq!(GetPixel(dc, size - 3, size - 3), 0xccbbaa);
        }
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);
    }
}

#[test]
fn native_menus_show_local_shortcuts_and_document_state() {
    let mut options = crate::config::Config::default().options();
    let doc = Doc::default();
    unsafe {
        for lang in ["zh", "en", "ja", "ko", "es", "fr"] {
            options.lang = lang.into();
            let menu = menu::create(&options, &doc, None).unwrap();
            assert_eq!(GetMenuItemCount(menu), 11);
            assert_ne!(GetMenuState(menu, 2, MF_BYCOMMAND) & MF_GRAYED, 0);
            assert_ne!(GetMenuState(menu, 7, MF_BYCOMMAND) & MF_CHECKED, 0);
            let mut text = [0; 64];
            let len = GetMenuStringW(menu, 1, text.as_mut_ptr(), 64, MF_BYCOMMAND);
            let label = String::from_utf16(&text[..len as usize]).unwrap();
            assert!(label.ends_with("\tE"));
            assert_eq!(label.starts_with("继续标注"), lang == "zh");
            DestroyMenu(menu);
            for active in [false, true] {
                let menu = menu::create(&options, &doc, Some(active)).unwrap();
                assert_eq!(GetMenuItemCount(menu), 12);
                assert_eq!(
                    GetMenuState(menu, 8, MF_BYCOMMAND) & MF_CHECKED != 0,
                    active
                );
                DestroyMenu(menu);
            }
        }
    }
}
