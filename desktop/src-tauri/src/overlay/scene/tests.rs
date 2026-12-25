mod packages;
use super::*;
use crate::{
    config::{editor::Snap, Config},
    overlay::paint::Palette,
};
use std::ptr::null_mut;

impl Scene<'_> {
    pub(in crate::overlay) fn preview_tools(&mut self, screen: Screen) {
        self.preview_layout(screen, ToolId::Count);
    }

    pub(in crate::overlay) fn preview_layout(&mut self, screen: Screen, id: ToolId) {
        self.screen = screen;
        self.monitor = screen;
        self.board.choose(id, Variant::Plain);
        self.reflow();
    }

    pub(in crate::overlay) fn preview_gap(&self) -> Point {
        let b = self.panels[0].items[0].rect;
        let gap = Point(b.right(), b.center().1);
        assert!(self.over_panel(gap) && self.at_button(gap).is_none());
        gap
    }

    pub(in crate::overlay) fn preview_tip(&mut self) {
        self.hover_at = Instant::now() - TIP;
        self.tick();
        assert!(self.tip);
    }

    pub(in crate::overlay) fn expire_hint(&mut self) {
        self.hint_until = Some(Instant::now());
        self.tick();
        assert!(self.hint_until.is_none());
    }

    pub(in crate::overlay) fn preview_button_centers(&self) -> Vec<Point> {
        self.panels
            .iter()
            .flat_map(|p| &p.items)
            .filter(|b| b.enabled && self.bounds().contains(b.rect.center()))
            .map(|b| b.rect.center())
            .collect()
    }
}

fn with_scene(test: impl FnOnce(&mut Scene)) {
    with_snap(Snap::Off, test)
}
fn with_snap(mode: Snap, test: impl FnOnce(&mut Scene)) {
    let mut o = Config::default().options();
    o.editor.snap = mode;
    let bounds = Area::new(0, 0, 1920, 1080);
    let mut s = Scene::new(
        null_mut(),
        bounds,
        Point(200, 150),
        &o,
        Doc::default(),
        false,
    );
    s.board
        .doc
        .set_crop(Some(Area::new(140, 160, 920, 380).into()));
    s.reflow();
    test(&mut s);
}

#[test]
fn idle_canvas_has_no_timer_and_actions_have_specific_deadlines() {
    with_scene(|s| {
        let now = Instant::now();
        s.hint_until = None;
        s.hover = None;
        s.dirty = false;
        assert!(s.next_wake(now).is_none());
        s.notify("已复制");
        let at = s.notice.as_ref().unwrap().1;
        assert_eq!(s.next_wake(now), Some(at + NOTICE));
        s.notice = None;
        s.board.choose(ToolId::Pen, Variant::Plain);
        s.drag = Drag::Stroke {
            start: s.pointer,
            last: s.pointer,
            since: now,
            held: false,
        };
        assert_eq!(s.next_wake(now), Some(now + Duration::from_secs(1)));
        s.drag = Drag::Idle;
        s.compact_fade = Some((s.board.revision, now));
        assert_eq!(s.next_wake(now), Some(now + Duration::from_millis(33)));
        s.compact_fade = None;
        assert!(s.next_wake(now).is_none());
    });
}

#[test]
fn compact_feedback_is_transient_and_only_follows_the_replaced_revision() {
    with_scene(|s| {
        let start = Instant::now();
        assert_eq!(s.compact_alpha(start), 0);
        s.compact_fade = Some((s.board.revision, start));
        let initial = s.compact_alpha(start);
        let middle = s.compact_alpha(start + Duration::from_millis(80));
        assert!(initial > middle && middle > 0);
        assert_eq!(s.compact_alpha(start + Duration::from_millis(160)), 0);
        s.board.touch();
        assert_eq!(s.compact_alpha(start), 0);
        s.dirty = false;
        s.tick();
        assert!(s.dirty && s.compact_fade.is_none());
    })
}

#[test]
fn compact_highlight_stays_on_text_lines_and_out_of_the_rendered_image() {
    with_scene(|s| {
        s.board.choose(ToolId::Text, Variant::Plain);
        s.board.begin(Point(210, 220), 1);
        s.board.start_text(1);
        s.board.update_text("第一行\r\n第二行".into());
        let layout = s.board.text().unwrap().text_layout().unwrap();
        assert_eq!(layout.lines.len(), 2);
        let crop = s.board.crop().unwrap();
        let render = |s: &Scene| {
            let mut pixels = vec![0xffeeeeee; (crop.width * crop.height) as usize];
            assert!(s.board.render(&mut pixels, crop));
            pixels
        };
        let before = render(s);
        let start = Instant::now();
        s.compact_fade = Some((s.board.revision, start));
        let mut stage = vec![0xffeeeeee; 1920 * 1080];
        s.draw_compact(&mut Palette::new(&mut stage, 1920, 1080), &layout, start);
        for line in &layout.lines {
            let first = (line.y * 1920 + line.x) as usize;
            assert_ne!(stage[first], 0xffeeeeee);
            assert_eq!(stage[first - 1], 0xffeeeeee);
            assert_eq!(stage[first + line.width as usize], 0xffeeeeee);
        }
        assert_eq!(render(s), before);
    })
}

#[test]
fn tool_variants_drive_the_first_icon_menu_click_and_key_in_each_capture_and_pin() {
    use crate::overlay::toolbar::{Face, Icon};
    let mut data = serde_json::to_value(Config::default()).unwrap();
    data["editor"]["toolVariants"] =
        serde_json::json!({"pen": "text", "count": "voice", "arrow": "polyline"});
    data["editor"]["toolkeys"]["pen"] = serde_json::json!("K");
    let cfg: Config = serde_json::from_value(data.clone()).unwrap();
    cfg.validate().unwrap();
    let options = cfg.options();
    let bounds = Area::new(0, 0, 1920, 1080);
    for pin in [false, true, false] {
        let mut doc = Doc::default();
        doc.fix_crop(Area::new(140, 160, 920, 380).into());
        let mut s = Scene::new(null_mut(), bounds, Point(200, 150), &options, doc, pin);
        assert_eq!(s.board.tools.id, ToolId::Move);
        for (id, variant, icon, key, kind) in [
            (
                ToolId::Pen,
                Variant::Text,
                Icon::CircleText,
                VK_K,
                Tool::Pen,
            ),
            (
                ToolId::Count,
                Variant::Voice,
                Icon::CountVoice,
                VK_N,
                Tool::Count,
            ),
            (
                ToolId::Arrow,
                Variant::Polyline,
                Icon::Polyline,
                VK_A,
                Tool::Polyline,
            ),
        ] {
            let button = s.panels[0]
                .items
                .iter()
                .find(|i| i.cmd == Cmd::Choose(id))
                .unwrap();
            assert_eq!(button.face, Face::Icon(icon));
            let p = button.rect.center();
            s.right(p).unwrap();
            let menu = s.panels.last().unwrap();
            let mut selected = menu.items.iter().filter(|item| item.selected);
            assert_eq!(selected.next().unwrap().cmd, Cmd::Variant(id, variant));
            assert!(selected.next().is_none());
            s.escape();
            s.press(p, false, 0).unwrap();
            s.release(p).unwrap();
            assert_eq!(s.board.tools.id, id);
            assert_eq!(s.board.tools.variant(id), variant);
            s.command(Cmd::Choose(ToolId::Move)).unwrap();
            s.key(key, false).unwrap();
            assert_eq!(s.board.tools.id, id);
            assert_eq!(s.board.tools.kind(), kind);
            assert_eq!(s.board.tools.variant(id), variant);
            s.command(Cmd::Variant(id, Variant::Plain)).unwrap();
            s.command(Cmd::Choose(ToolId::Move)).unwrap();
            s.key(key, false).unwrap();
            assert_eq!(s.board.tools.variant(id), Variant::Plain);
        }
    }
    assert_eq!(
        serde_json::to_value(&options.editor).unwrap()["toolVariants"],
        data["editor"]["toolVariants"]
    );
}

#[test]
fn tool_group_open_only_by_hold_right_click_or_corner() {
    with_scene(|s| {
        let pen = |s: &Scene| {
            s.panels[0]
                .items
                .iter()
                .find(|i| i.cmd == Cmd::Choose(ToolId::Pen))
                .unwrap()
                .rect
        };
        let p = pen(s).center();
        assert_eq!(s.press(p, false, 0).unwrap(), Next::Stay);
        s.release(p).unwrap();
        assert!(s.ui.menu.is_none());
        assert_eq!(s.board.tools.id, ToolId::Pen);
        let p = pen(s).center();
        s.right(p).unwrap();
        assert_eq!(s.ui.menu, Some(Cmd::Choose(ToolId::Pen)));
        assert_eq!(s.escape(), Next::Stay);
        let p = pen(s).center();
        s.press(p, false, 0).unwrap();
        if let Drag::Button { since, .. } = &mut s.drag {
            *since -= Duration::from_secs(1);
        }
        s.hold();
        assert_eq!(s.ui.menu, Some(Cmd::Choose(ToolId::Pen)));
        assert_eq!(s.escape(), Next::Stay);
        let r = pen(s);
        s.press(Point(r.right() - 3, r.bottom() - 3), false, 0)
            .unwrap();
        assert_eq!(s.ui.menu, Some(Cmd::Choose(ToolId::Pen)));
    })
}

#[test]
fn undo_resize_and_paint_to_initial_capture_then_redo() {
    with_scene(|s| {
        let crop = s.board.crop().unwrap();
        s.command(Cmd::Choose(ToolId::Pen)).unwrap();
        s.press(Point(200, 201), false, 0).unwrap();
        s.move_to(Point(245, 205));
        s.release(Point(248, 224)).unwrap();
        s.command(Cmd::Choose(ToolId::Move)).unwrap();
        let corner = Point(crop.right(), crop.bottom());
        s.press(corner, false, 0).unwrap();
        s.release(corner.offset(80, 40)).unwrap();
        assert_eq!(s.board.crop().unwrap().width, crop.width + 80);
        s.command(Cmd::Undo).unwrap();
        assert_eq!(s.board.crop(), Some(crop));
        s.command(Cmd::Undo).unwrap();
        assert!(s.board.doc.marks().is_empty());
        s.command(Cmd::Undo).unwrap();
        assert!(s.board.crop().is_none());
        for _ in 0..3 {
            s.command(Cmd::Redo).unwrap();
        }
        assert_eq!(s.board.doc.marks().len(), 1);
        assert_eq!(s.board.crop().unwrap().height, crop.height + 40);
    })
}

#[test]
fn eyedropper_touches_only_explicit_target_and_hud_never_paints_on_output() {
    with_scene(|s| {
        s.command(Cmd::Choose(ToolId::Pen)).unwrap();
        s.press(Point(250, 220), false, 0).unwrap();
        s.release(Point(280, 225)).unwrap();
        let old = s.board.doc.marks()[0].style.color;
        s.command(Cmd::PickInk).unwrap();
        assert_eq!(s.escape(), Next::Stay);
        assert_eq!(s.board.style().color, old);
        s.command(Cmd::PickInk).unwrap();
        s.press(Point(450, 302), false, 0xff911233).unwrap();
        assert_eq!(s.board.style().color, 0x911233);
        assert_eq!(s.board.doc.marks()[0].style.color, old);
        let mut pixels = vec![0xffabcdef; 1920 * 1080];
        let reference = s.board.doc.marks()[0].clone();
        s.ui.pick = Some(Cmd::PickInk);
        s.pointer = Point(400, 156);
        s.draw(&mut Palette::new(&mut pixels, 1920, 1080), |_| 0xff911233);
        assert!(pixels.iter().any(|&p| p != 0xffabcdef));
        assert_eq!(s.board.doc.marks()[0], reference);
    })
}

#[test]
fn polyline_keywords_never_complete_or_discard_capture() {
    with_scene(|s| {
        for end in [VK_RETURN, VK_ESCAPE] {
            s.command(Cmd::Variant(ToolId::Arrow, Variant::Polyline))
                .unwrap();
            s.board.begin(Point(200, 210), 1);
            s.board.vertex(Point(320, 285), false);
            s.board.vertex(Point(366, 321), false);
            s.key(VK_BACK, false).unwrap();
            assert_eq!(s.key(end, false).unwrap(), Next::Stay);
            assert!(!s.board.polyline());
            assert!(s.board.crop().is_some());
        }
        assert_eq!(s.board.doc.marks().len(), 1);
        assert_eq!(s.board.doc.marks()[0].points.len(), 2);
    })
}

#[test]
fn holding_enter_cannot_confirm_early_or_leak_repeats_to_the_chat() {
    with_scene(|s| {
        assert_eq!(s.key(VK_RETURN, false).unwrap(), Next::Stay);
        for _ in 0..8 {
            assert_eq!(s.key(VK_RETURN, true).unwrap(), Next::Stay);
        }
        assert_eq!(s.key_up(VK_RETURN), Next::Done);
        assert_eq!(s.key_up(VK_RETURN), Next::Stay);
    });
}

#[test]
fn ending_a_polyline_cannot_also_finish_the_screenshot_on_key_up() {
    with_scene(|s| {
        s.command(Cmd::Variant(ToolId::Arrow, Variant::Polyline))
            .unwrap();
        s.board.begin(Point(200, 222), 100);
        s.board.vertex(Point(262, 300), false);
        assert_eq!(s.key(VK_RETURN, false).unwrap(), Next::Stay);
        assert_eq!(s.key_up(VK_RETURN), Next::Stay);
        assert_eq!(s.board.doc.marks().len(), 1);
    });
}

#[test]
fn undo_during_resize_drops_the_preview_without_removing_the_previous_edit() {
    with_scene(|s| {
        let crop = s.board.crop().unwrap();
        let corner = Point(crop.right(), crop.bottom());
        s.press(corner, false, 0).unwrap();
        s.move_to(corner.offset(-180, -77));
        assert_ne!(s.current_crop(), Some(crop));
        s.command(Cmd::Undo).unwrap();
        assert_eq!(s.release(corner.offset(-191, -80)).unwrap(), Next::Stay);
        assert_eq!(s.board.crop(), Some(crop));
        assert!(s.board.doc.can_undo());
    });
}

#[test]
fn redoing_text_requires_the_original_document_not_just_the_same_stack_size() {
    with_scene(|s| {
        let position = s.board.doc.history_point();
        let original = s.board.crop().unwrap();
        s.command(Cmd::Undo).unwrap();
        assert!(s.board.doc.history_point() != position);
        s.command(Cmd::Redo).unwrap();
        assert!(s.board.doc.history_point() == position);
        s.command(Cmd::Undo).unwrap();
        s.board.doc.set_crop(Some(original.shift(1, 1).into()));
        assert!(s.board.doc.history_point() != position);
    });
}

#[test]
fn hold_slide_release_chooses_the_target_variant_without_an_extra_click() {
    with_scene(|s| {
        for (id, variant) in [
            (ToolId::Pen, Variant::Text),
            (ToolId::Count, Variant::Voice),
            (ToolId::Arrow, Variant::Polyline),
        ] {
            let p = s.panels[0]
                .items
                .iter()
                .find(|i| i.cmd == Cmd::Choose(id))
                .unwrap()
                .rect
                .center();
            s.press(p, false, 0).unwrap();
            if let Drag::Button { since, .. } = &mut s.drag {
                *since -= Duration::from_secs(1);
            }
            s.hold();
            let target = s
                .panels
                .last()
                .unwrap()
                .items
                .iter()
                .find(|i| i.cmd == Cmd::Variant(id, variant))
                .unwrap()
                .rect
                .center();
            s.move_to(target);
            assert_eq!(s.release(target).unwrap(), Next::Stay);
            assert_eq!(s.board.tools.variant(id), variant);
            assert!(s.ui.menu.is_none());
            assert!(!s.captured());
        }
    });
}
#[test]
fn enter_in_tool_chooser_cannot_copy_or_close_the_screenshot() {
    with_scene(|s| {
        let id = ToolId::Count;
        let p = s.panels[0]
            .items
            .iter()
            .find(|i| i.cmd == Cmd::Choose(id))
            .unwrap()
            .rect
            .center();
        s.right(p).unwrap();
        let rect = s.board.crop();
        s.key(VK_DOWN, false).unwrap();
        assert_eq!(s.board.crop(), rect);
        s.key(VK_RETURN, false).unwrap();
        assert_eq!(s.key_up(VK_RETURN), Next::Stay);
        assert!(s.ui.menu.is_none());
        assert_eq!(s.board.tools.variant(id), Variant::Text);
    });
}

#[test]
fn keyboard_only_capture_keeps_undo_and_finish_inside_the_frozen_frame() {
    with_scene(|s| {
        s.preselect(VK_Z, true).unwrap();
        assert!(s.board.crop().is_none());
        s.preselect(VK_A, true).unwrap();
        assert_eq!(s.board.crop(), Some(s.bounds()));
        s.preselect(VK_Z, true).unwrap();
        assert!(s.board.crop().is_none());
        assert_eq!(s.preselect(VK_RETURN, false).unwrap(), Next::Stay);
        assert_eq!(s.key_up(VK_RETURN), Next::Stay);
        s.preselect(VK_Y, true).unwrap();
        assert_eq!(s.board.crop(), Some(s.bounds()));
        for (key, ctrl, result) in [
            (VK_RETURN, false, Next::Done),
            (VK_C, true, Next::CopyOnly),
            (VK_S, true, Next::Save),
        ] {
            assert_eq!(s.preselect(key, ctrl).unwrap(), Next::Stay);
            assert_eq!(s.key_up(key), result);
            assert_eq!(s.key_up(key), Next::Stay);
        }
    })
}

#[test]
fn a_quick_alt_release_commits_the_visible_target_but_a_drag_stays_free() {
    for delta in [Point(0, 0), Point(80, 24)] {
        with_snap(Snap::Window, |s| {
            s.board.doc.set_crop(None);
            s.reflow();
            let rect = Area::new(210, 149, 341, 96);
            let at = rect.center();
            s.pointer = at;
            s.buttons.alt = true;
            s.candidates = vec![rect];
            assert_eq!(s.current_crop(), Some(rect));
            s.press(at, false, 0).unwrap();
            // The user has let go of Alt before Windows delivers button up.
            s.buttons.alt = false;
            s.candidates.clear();
            let end = at.offset(delta.0, delta.1);
            s.release(end).unwrap();
            let expected = if delta == Point(0, 0) {
                rect
            } else {
                Area::new(at.0, at.1, delta.0, delta.1)
            };
            assert_eq!(s.board.crop(), Some(expected));
            s.command(Cmd::Undo).unwrap();
            assert!(s.board.crop().is_none());
        });
    }
}

#[test]
fn queued_mouse_modifiers_lock_the_shape_and_select_an_existing_mark() {
    use windows_sys::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT};
    with_scene(|s| {
        s.command(Cmd::Choose(ToolId::Rect)).unwrap();
        let start = Point(240, 210);
        s.pointer_keys(MK_SHIFT as usize);
        s.press(start, false, 0).unwrap();
        s.release(start.offset(90, 65)).unwrap();
        let mark = &s.board.doc.marks()[0];
        assert_eq!((mark.b.x - mark.a.x, mark.b.y - mark.a.y), (90, 90));
        s.pointer_keys(MK_CONTROL as usize);
        s.press(start.offset(41, 0), false, 0).unwrap();
        s.release(start.offset(51, 5)).unwrap();
        assert_eq!(s.board.doc.marks().len(), 1);
        assert_eq!(s.board.doc.marks()[0].a, start.offset(10, 5).into());
    })
}

#[test]
fn restarting_at_a_strokes_origin_does_not_finish_the_capture() {
    with_scene(|s| {
        s.command(Cmd::Choose(ToolId::Pen)).unwrap();
        let p = Point(220, 240);
        s.press(p, false, 0).unwrap();
        s.move_to(p.offset(92, 45));
        s.release(p.offset(142, 100)).unwrap();
        // Windows compares down positions, so it can call this a double-click
        // even though the first press was a long drag.
        s.move_to(p);
        assert_eq!(s.press(p, true, 0).unwrap(), Next::Stay);
        assert_eq!(s.release(p.offset(165, 34)).unwrap(), Next::Stay);
        assert_eq!(s.board.doc.marks().len(), 2);
    });
}
#[test]
fn two_genuine_blank_clicks_still_complete_the_selection() {
    with_scene(|s| {
        let p = Point(330, 260);
        s.press(p, false, 0).unwrap();
        s.release(p).unwrap();
        s.press(p, true, 0).unwrap();
        assert_eq!(s.release(p).unwrap(), Next::Done);
    })
}

#[test]
fn notes_are_editable_but_never_baked_into_the_export() {
    with_scene(|s| {
        let note = "整张图的说明";
        s.board.doc.set_caption(note.to_owned(), None);
        s.set_destination(Some(crate::paste::Destination::Assistant));
        let done = |s: &Scene| {
            s.panels[0]
                .items
                .iter()
                .find(|b| b.cmd == Cmd::Done)
                .unwrap()
                .name
        };
        assert_eq!(done(s), "图文");
        s.command(Cmd::Review).unwrap();
        let preview = s.review.as_ref().unwrap();
        assert_eq!(preview.text, note);
        assert!(s
            .panels
            .iter()
            .all(|p| p.rect.intersection(preview.body_bounds().into()).is_none()));
        assert_eq!(s.escape(), Next::Stay);
        assert!(s.review.is_none());
        assert_eq!(s.command(Cmd::CopyNotes).unwrap(), Next::CopyNotes);
        let crop = s.board.crop().unwrap();
        let mut pixels = vec![0xffeeeeee; (crop.width * crop.height) as usize];
        assert!(s.board.render(&mut pixels, crop));
        assert!(pixels.iter().all(|p| *p == 0xffeeeeee));
        s.command(Cmd::Undo).unwrap();
        assert_eq!(done(s), "复制");
        s.command(Cmd::Redo).unwrap();
        s.set_destination(Some(crate::paste::Destination::Chat));
        assert_eq!(done(s), "粘贴");
        s.set_destination(None);
        assert_eq!(s.board.doc.notes(), note);
        assert_eq!(done(s), "复制");
    })
}

#[test]
fn hints_follow_enabled_actions_and_expire_independently_from_tooltips() {
    let mut o = Config::default().options();
    let bounds = Area::new(0, 0, 1920, 1080);
    let hint = |options: &Options| {
        Scene::new(
            null_mut(),
            bounds,
            Point(280, 220),
            options,
            Doc::default(),
            false,
        )
        .operation_hint()
    };
    assert!(hint(&o).unwrap().contains("Alt"));
    o.editor.snap = Snap::Off;
    o.full_double = false;
    assert_eq!(hint(&o), Some("拖动框选"));
    o.editor.hints = false;
    assert_eq!(hint(&o), None);
    assert!(o.editor.tips);
    with_scene(|s| {
        s.hint_until = Some(Instant::now());
        s.tick();
        assert_eq!(s.operation_hint(), None);
    });
}

#[test]
fn a_dot_then_a_fast_stroke_is_not_a_double_click_copy() {
    with_scene(|s| {
        s.command(Cmd::Choose(ToolId::Pen)).unwrap();
        let a = Point(222, 240);
        s.press(a, false, 0).unwrap();
        s.release(a).unwrap();
        s.press(a, true, 0).unwrap();
        assert_eq!(s.release(a.offset(1, 74)).unwrap(), Next::Stay);
        assert_eq!(s.board.doc.marks().len(), 2);
        assert_eq!(s.board.doc.marks()[1].b, a.offset(1, 74).into());
    })
}

#[test]
fn dragging_a_second_blank_click_does_not_copy_and_hidden_buttons_do_not_block_ink() {
    with_scene(|s| {
        let p = Point(300, 241);
        s.press(p, false, 0).unwrap();
        s.release(p).unwrap();
        s.press(p, true, 0).unwrap();
        assert_eq!(s.release(p.offset(20, 0)).unwrap(), Next::Stay);
        s.command(Cmd::Choose(ToolId::Pen)).unwrap();
        s.ui.moved = Some(Point(205, 256));
        s.reflow();
        let point = s.panels[0].items[3].rect.center();
        s.key(VK_TAB, false).unwrap();
        assert!(!s.over_panel(point));
        s.press(point, false, 0).unwrap();
        s.release(point.offset(20, 22)).unwrap();
        assert_eq!(s.board.doc.marks().len(), 1);
    })
}

fn reading() -> crate::plugins::image::Recognition {
    serde_json::from_value(serde_json::json!({
        "text":"中英 VoXnip\nAlpha",
        "words":[
            {"x":40,"y":20,"w":40,"h":24,"line":0,"text":"中英"},
            {"x":90,"y":20,"w":60,"h":24,"line":0,"text":"VoXnip"},
            {"x":40,"y":60,"w":50,"h":24,"line":1,"text":"Alpha"}
        ]
    }))
    .unwrap()
}

#[test]
fn select_recognized_text_over_the_capture_without_editing_pixels_or_pasting_images() {
    with_scene(|s| {
        s.set_destination(Some(crate::paste::Destination::Assistant));
        s.show_reading(reading());
        assert!(s.review.is_none());
        let done = |s: &Scene| {
            s.panels[0]
                .items
                .iter()
                .find(|b| b.cmd == Cmd::Done)
                .unwrap()
                .clone()
        };
        assert_eq!(done(s).name, "复制");
        let crop = s.board.crop().unwrap();
        let mut preview = vec![0xffeeeeee; 1920 * 1080];
        s.draw(&mut Palette::new(&mut preview, 1920, 1080), |_| 0);
        let faint = preview[1920 * 190 + 205];
        assert_ne!(faint, 0xffeeeeee);
        assert_eq!(preview[1920 * 190 + 170], 0xffeeeeee);
        let start = Point(205, 190);
        let end = Point(205, 230);
        s.press(start, false, 0).unwrap();
        s.release(end).unwrap();
        assert_eq!(s.text_for_copy(), "英 VoXnip\nAlp");
        assert_eq!(done(s).name, "复制文本");
        let mut active = vec![0xffeeeeee; 1920 * 1080];
        s.draw(&mut Palette::new(&mut active, 1920, 1080), |_| 0);
        assert_ne!(active[1920 * 190 + 205], faint);
        assert_eq!(active[1920 * 190 + 187], faint);
        s.press(end, false, 0).unwrap();
        s.release(start).unwrap();
        assert_eq!(s.text_for_copy(), "英 VoXnip\nAlp");
        let button = done(s).rect.center();
        s.press(button, false, 0).unwrap();
        assert_eq!(s.release(button).unwrap(), Next::CopyText);
        assert_eq!(s.preselect(VK_C, true).unwrap(), Next::Stay);
        assert_eq!(s.key_up(VK_C), Next::CopyText);
        assert_eq!(s.preselect(VK_A, true).unwrap(), Next::Stay);
        assert_eq!(s.text_for_copy(), "中英 VoXnip\nAlpha");
        assert_eq!(s.board.crop(), Some(crop));
        let mut image = vec![0xffeeeeee; (crop.width * crop.height) as usize];
        assert!(s.board.render(&mut image, crop));
        assert!(image.iter().all(|&p| p == 0xffeeeeee));
        assert_eq!(s.escape(), Next::Stay);
        assert!(s.reading.is_none());
        assert_eq!(s.preselect(VK_C, true).unwrap(), Next::Stay);
        assert_eq!(s.key_up(VK_C), Next::CopyOnly);
    })
}

#[test]
fn changing_tools_dismisses_recognition_and_qr_keeps_its_text() {
    with_scene(|s| {
        s.show_reading(reading());
        let p = Point(244, 190);
        s.press(p, false, 0).unwrap();
        s.release(p).unwrap();
        assert_eq!(s.text_for_copy(), "VoXnip");
        s.press(p, true, 0).unwrap();
        s.release(p).unwrap();
        assert_eq!(s.text_for_copy(), "中英 VoXnip");
        s.command(Cmd::Choose(ToolId::Pen)).unwrap();
        assert!(!s.ui.copy_text && s.reading.is_none());
        s.show_reading(crate::plugins::image::Recognition {
            text: "https://example.org/qr".into(),
            words: vec![],
        });
        assert!(s.ui.recognized);
        assert_eq!(s.command(Cmd::Done).unwrap(), Next::CopyText);
        assert_eq!(s.text_for_copy(), "https://example.org/qr");
    })
}

#[test]
fn plugin_masks_are_confirmed_as_one_edit_and_never_copied_early() {
    use crate::plugins::image::Outcome;
    with_scene(|s| {
        let crop = s.board.crop().unwrap();
        let render = |s: &Scene| {
            let mut pixels = vec![0xffeeeeee; (crop.width * crop.height) as usize];
            assert!(s.board.render(&mut pixels, crop));
            pixels
        };
        let before = render(s);
        let result = || Outcome::Redactions(vec![[0, 0, 30, 20], [300, 20, 50, 20]]);
        s.show_processed(result(), None);
        assert!(s.processing.is_some());
        assert_eq!(s.preselect(VK_C, true).unwrap(), Next::Stay);
        assert_eq!(s.key_up(VK_C), Next::Stay);
        assert_eq!(s.command(Cmd::Save).unwrap(), Next::Stay);
        assert_eq!(s.escape(), Next::Stay);
        assert_eq!(render(s), before);
        s.show_processed(result(), None);
        let first = Point(crop.x + 10, crop.y + 10);
        s.press(first, false, 0).unwrap();
        s.release(first).unwrap();
        s.command(Cmd::ApplyResult).unwrap();
        let image = render(s);
        assert_eq!(image[0], 0xffeeeeee);
        assert_eq!(image[30 * crop.width as usize + 325], 0xff101010);
        s.command(Cmd::Undo).unwrap();
        s.show_processed(result(), None);
        s.key(VK_RETURN, false).unwrap();
        assert_eq!(s.key_up(VK_RETURN), Next::Stay);
        assert_eq!(s.board.doc.marks().len(), 2);
        assert_eq!(render(s)[0], 0xff101010);
        s.command(Cmd::Undo).unwrap();
        assert_eq!(render(s), before);
        s.command(Cmd::Redo).unwrap();
        assert_eq!(s.board.doc.marks().len(), 2);
    });
}

#[test]
fn plugin_translation_copies_only_the_translation_and_overlay_undo_restores_the_source() {
    use crate::plugins::image::Outcome;
    with_scene(|s| {
        let crop = s.board.crop().unwrap();
        let mut image = crate::output::Image {
            width: crop.width,
            height: crop.height,
            pixels: vec![0xff303244; (crop.width * crop.height) as usize],
        };
        let mut source = Mark::new(
            Tool::Text,
            crop.pos().offset(30, 26).into(),
            &crate::markup::Style {
                color: 0x73eef1,
                font: 32,
                bold: false,
                ..Default::default()
            },
            0,
        );
        source.text = "Hello".into();
        let mut original = Doc::default();
        original.fix_crop(crop.into());
        assert!(original.add(source));
        assert!(original.render(&mut image.pixels, crop.into(), None, None));
        s.show_processed(
            Outcome::Translation {
                source: "Hello".into(),
                text: "你好".into(),
                area: [20, 20, 220, 60],
            },
            Some(&image),
        );
        assert!(s.review.as_ref().unwrap().text.contains("Hello"));
        assert_eq!(s.text_for_copy(), "你好");
        assert_eq!(s.command(Cmd::Done).unwrap(), Next::CopyText);
        assert!(s.board.doc.marks().is_empty());
        s.command(Cmd::ApplyResult).unwrap();
        assert_eq!(s.board.doc.marks().len(), 2);
        assert_eq!(s.board.doc.marks()[0].tool, Tool::Cover);
        assert_eq!(s.board.doc.marks()[1].text, "你好");
        assert_eq!(s.board.doc.marks()[0].style.color, 0x303244);
        assert_eq!(s.board.doc.marks()[1].style.color, 0x73eef1);
        assert!((24..=36).contains(&s.board.doc.marks()[1].style.font));
        s.command(Cmd::Undo).unwrap();
        assert!(s.board.doc.marks().is_empty());
        assert!(!s.ui.copy_text);
    });
}

#[test]
fn selected_grapheme_and_translation_direction_stay_in_the_capture() {
    use crate::plugins::{Kind, LanguagePair};
    with_scene(|s| {
        s.ui.text_actions = vec![Kind::Translate];
        s.show_reading(reading());
        let pt = Point(205, 190);
        s.press(pt, false, 0).unwrap();
        s.release(pt).unwrap();
        let selected = s.selected_payload().unwrap();
        assert_eq!(selected.text, "英");
        assert_eq!(selected.area, [60, 20, 20, 24]);
        assert_eq!(s.command(Cmd::Done).unwrap(), Next::CopyText);
        let click = |s: &mut Scene, cmd| {
            let p = s
                .panels
                .iter()
                .rev()
                .flat_map(|row| &row.items)
                .find(|item| item.cmd == cmd)
                .unwrap()
                .rect
                .center();
            s.press(p, false, 0).unwrap();
            s.release(p).unwrap()
        };
        assert_eq!(
            click(s, Cmd::ProcessText(Kind::Translate)),
            Next::Read(Kind::Translate)
        );
        let initial = s.translation_pair().unwrap();
        click(s, Cmd::Language(true));
        click(s, Cmd::SetLanguage(true, "zh"));
        click(s, Cmd::Language(false));
        click(s, Cmd::SetLanguage(false, "en"));
        assert_eq!(
            s.translation_pair(),
            Some(LanguagePair {
                source: "zh",
                target: "en"
            })
        );
        assert_eq!(click(s, Cmd::TranslateNow), Next::Read(Kind::Translate));
        assert_eq!(s.selected_payload().unwrap().text, "英");
        s.show_processed(
            crate::plugins::image::Outcome::Translation {
                source: "英".into(),
                text: "English".into(),
                area: selected.area,
            },
            None,
        );
        assert_eq!(s.text_for_copy(), "English");
        click(s, Cmd::SwapLanguages);
        assert_eq!(
            s.translation_pair(),
            Some(LanguagePair {
                source: "en",
                target: "zh"
            })
        );
        assert!(s.processing.is_none());
        click(s, Cmd::Language(true));
        assert_eq!(s.escape(), Next::Stay);
        assert!(s.translation_pair().is_some());
        assert_eq!(s.escape(), Next::Stay);
        assert_eq!(s.text_for_copy(), "英");
        assert_eq!(s.translation_pair(), None);
        assert_eq!(crate::plugins::LanguagePair::default_for_capture(), initial);
    });
}

#[test]
fn translate_menu_can_change_target_without_overwriting_defaults() {
    with_scene(|s| {
        assert_eq!(
            s.command(Cmd::Recognize(crate::plugins::Kind::Translate))
                .unwrap(),
            Next::Read(crate::plugins::Kind::Translate)
        );
        s.command(Cmd::SetLanguage(true, "auto")).unwrap();
        s.command(Cmd::SetLanguage(false, "zh")).unwrap();
        assert_eq!(s.translation_pair().unwrap().source, "auto");
        assert_eq!(
            s.command(Cmd::TranslateNow).unwrap(),
            Next::Read(crate::plugins::Kind::Translate)
        );
        s.command(Cmd::SwapLanguages).unwrap();
        assert_eq!(s.translation_pair().unwrap().target, "en");
        assert_eq!(s.escape(), Next::Stay);
        assert!(s.board.crop().is_some());
    })
}

#[test]
fn custom_palette_is_transient_until_the_user_applies_a_color() {
    with_scene(|s| {
        s.command(Cmd::Choose(ToolId::Pen)).unwrap();
        let original = s.board.style().color;
        let crop = s.board.crop().unwrap();
        let render = |s: &Scene| {
            let mut pixels = vec![0xffeeeeee; (crop.width * crop.height) as usize];
            assert!(s.board.render(&mut pixels, crop));
            pixels
        };
        let before = render(s);
        let (mut frame, _) = crate::overlay::graphics::tests::fixture(s.bounds());
        for (event, accept) in [
            (WM_RBUTTONDOWN, false),
            (WM_KEYDOWN, false),
            (WM_LBUTTONDOWN, false),
            (WM_LBUTTONDOWN, true),
        ] {
            s.command(Cmd::Palette).unwrap();
            let picker = s.picker.as_mut().unwrap();
            let area = picker.panel;
            let at = area
                .pos()
                .offset(picker.screen.px(76), picker.screen.px(25));
            picker.press(at);
            picker.release();
            let preview = picker.rgb;
            assert_ne!(preview, original);
            let target = if accept {
                area.pos()
                    .offset(picker.screen.px(76), picker.screen.px(80))
            } else {
                Point(0, 0)
            };
            let msg = MSG {
                message: event,
                wParam: VK_ESCAPE as usize,
                lParam: ((target.1 as isize) << 16) | target.0 as isize,
                ..Default::default()
            };
            assert_eq!(s.board.style().color, original);
            assert_eq!(render(s), before);
            assert_eq!(
                unsafe { crate::overlay::dispatch(s, &mut frame, null_mut(), &msg) }.unwrap(),
                Next::Stay
            );
            assert!(s.picker.is_none());
            assert_eq!(
                s.board.style().color,
                if accept { preview } else { original }
            );
        }
    });
}

#[test]
fn next_color_uses_the_same_style_as_the_next_stroke() {
    with_scene(|s| {
        s.pointer = Point(400, 300);
        s.board.choose(ToolId::High, Variant::Plain);
        s.set(Param::Width(30));
        s.set(Param::Color(0x50c8b0));
        let tip = s.brush_tip().unwrap();
        assert_eq!((tip.diameter, tip.color), (Some(30), Some(0x50c8b0)));
        s.board.choose(ToolId::Blur, Variant::Plain);
        s.set(Param::Width(14));
        let tip = s.brush_tip().unwrap();
        assert_eq!((tip.diameter, tip.color), (Some(42), None));
        s.board.choose(ToolId::Count, Variant::Text);
        let tip = s.brush_tip().unwrap();
        assert_eq!(tip.diameter, None);
        s.board.begin(s.pointer, 0);
        assert_eq!(tip.color, Some(s.board.showing().unwrap().style.color));
    })
}

#[test]
fn swatch_only_appears_between_strokes_and_brush_outline_stays_put() {
    for (tool, variant) in [
        (ToolId::Pen, Variant::Plain),
        (ToolId::Rect, Variant::Plain),
        (ToolId::Arrow, Variant::Polyline),
        (ToolId::High, Variant::Plain),
        (ToolId::Blur, Variant::Plain),
    ] {
        with_scene(|s| {
            s.board.choose(tool, variant);
            let start = Point(410, 310);
            let end = Point(507, 333);
            s.move_to(start);
            let hover = s.brush_tip().unwrap();
            assert_eq!(hover.color.is_some(), tool != ToolId::Blur);
            for _ in 0..2 {
                s.press(start, false, 0).unwrap();
                for p in [start, end] {
                    s.move_to(p);
                    let tip = s.brush_tip().unwrap();
                    assert_eq!(tip.color, None, "{tool:?} must not obscure the stroke");
                    assert_eq!(tip.diameter, hover.diameter);
                }
                s.release(end).unwrap();
                assert_eq!(s.brush_tip(), Some(hover));
                s.move_to(start);
            }
            s.move_to(Point(0, 0));
            assert!(s.brush_tip().is_none());
        })
    }
}
