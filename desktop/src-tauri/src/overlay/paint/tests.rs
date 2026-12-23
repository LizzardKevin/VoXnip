use super::*;

#[test]
fn measure_and_coordinates_are_independent_on_a_negative_origin_monitor() {
    let mut pixels = vec![0xff525252; 640 * 400];
    let mut o = crate::config::Config::default().options();
    o.glass = false;
    let screen = Screen {
        full: Area::new(0, 0, 640, 400),
        work: Area::new(0, 0, 640, 400),
        dpi: 120,
    };
    for (size, coords, label) in [
        (false, false, None),
        (true, false, Some("235 × 115")),
        (false, true, Some("(-1780, -240)")),
        (true, true, Some("235 × 115   (-1780, -240)")),
    ] {
        o.measure = size;
        o.editor.coordinate = coords;
        let mut frame = Palette::new(&mut pixels, 640, 400);
        frame.crop(
            Area::new(140, 120, 235, 115),
            &o,
            screen,
            false,
            &[],
            Some(Point(-1920, -360)),
        );
        assert_eq!(frame.labels.first().map(|l| l.text.as_str()), label);
        assert!(frame
            .labels
            .iter()
            .all(|l| l.area.intersection(screen.work) == Some(l.area)));
    }
}

#[test]
fn hsl_display_uses_the_original_color_and_never_the_dim_layer() {
    for (rgb, expect) in [
        (0xff0000, (0, 100, 50)),
        (0x00ff00, (120, 100, 50)),
        (0x0000ff, (240, 100, 50)),
        (0xffffff, (0, 0, 100)),
        (0x808080, (0, 0, 50)),
    ] {
        assert_eq!(hsl(rgb), expect);
    }
}
#[test]
fn tinted_buttons_keep_their_corner_pixels_and_do_not_clip_at_edges() {
    let mut pixels = vec![0xffaa1100; 400 * 220];
    let mut frame = Palette::new(&mut pixels, 400, 220);
    let rect = Area::new(15, 20, 230, 80);
    let mut options = crate::config::Config::default().options();
    frame.panel(rect, 22, Screen::test(), &options);
    assert_eq!(frame.get(rect.pos()), 0xffaa1100);
    let center = frame.get(rect.center());
    assert_ne!(center, 0xffaa1100);
    options.dark = false;
    options.glass = false;
    frame.panel(Area::new(-20, -15, 128, 48), 12, Screen::test(), &options);
    assert!(frame.get(Point(12, 15)) & 0xffffff > 0xdedede);
}
#[test]
fn all_toolbar_icons_have_visible_and_bounded_coverage() {
    let pixels = icon_masks();
    let (glyphs, tail) = pixels.as_chunks::<{ 72 * 72 * 2 }>();
    assert!(tail.is_empty(), "图标图集每一格都需要完整的双色遮罩");
    for (i, glyph) in glyphs.iter().enumerate() {
        assert!(
            glyph.iter().filter(|&&n| n > 128).count() > 80,
            "空白图标 {i}"
        );
        assert!(glyph
            .as_chunks::<2>()
            .0
            .iter()
            .all(|p| p[0] as u16 + p[1] as u16 <= 256));
    }
}

#[test]
fn glass_tracks_the_redacted_preview_and_solid_ignores_it() {
    use crate::config::{editor::ToolId, Config};
    use crate::overlay::{
        board::{Board, Variant},
        toolbar::ToolsUi,
    };
    let mut o = Config::default().options();
    let mut board = Board::new(Default::default(), &o.editor, o.accent);
    let area = Area::new(0, 0, 982, 320);
    let screen = Screen {
        full: area,
        work: area,
        dpi: 96,
    };
    board.doc.set_crop(Some(Area::new(30, 2, 896, 27).into()));
    board.choose(ToolId::Count, Variant::Plain);
    let ui = ToolsUi {
        menu: Some(Cmd::Choose(ToolId::Count)),
        ..Default::default()
    };
    let panels = ui.layout(&board, &o, screen);
    assert_eq!(panels.len(), 3);
    let render = |options: &Options, bg: u32| {
        let mut data = vec![bg; (area.width * area.height) as usize];
        let mut palette = Palette::new(&mut data, area.width, area.height);
        palette.tools(&panels, options, screen, None, 0.);
        panels
            .iter()
            .map(|panel| {
                let p = panel.rect;
                palette.get(Point(p.center().0, p.y + 3))
            })
            .collect::<Vec<_>>()
    };
    for dark in [true, false] {
        o.dark = dark;
        o.glass = true;
        let red = render(&o, 0xffef3811);
        let blue = render(&o, 0xff1155ff);
        for (a, b) in red.iter().zip(blue) {
            assert_ne!(*a, b, "主栏、参数栏和弹出菜单都应随已遮挡的预览变色")
        }
        o.glass = false;
        assert_eq!(
            render(&o, 0xffef3811),
            render(&o, 0xff1155ff),
            "纯色模式不应折射背景"
        );
    }
}
