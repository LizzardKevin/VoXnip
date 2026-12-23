use super::*;
use Action::*;

fn settings(keys: &[&str]) -> Bindings {
    Bindings {
        print: true,
        win_s: true,
        keys: keys.iter().map(|s| s.to_string()).collect(),
        mouse: [false; 3],
    }
}
fn filter(keys: &[&str]) -> Filter {
    Filter {
        map: Mapping::new(&settings(keys)).unwrap(),
        ..Default::default()
    }
}
#[test]
fn editor_only_accepts_shortcuts_and_preserves_their_names() {
    assert!(!candidate(VK_A, 0));
    assert!(!candidate(VK_A, SHIFT));
    assert!(!candidate(VK_A, u8::MAX));
    for (key, mask) in [
        (VK_A, ALT),
        (VK_F24, 0),
        (VK_SPACE, CTRL | SHIFT),
        (VK_2, WIN),
    ] {
        assert!(candidate(key, mask));
        assert_eq!(parse(&combination(key, mask)).unwrap(), (key, mask));
    }
}
#[test]
fn parses_chords() {
    fn check<T: Send + Sync>() {}
    check::<Shortcuts>();
    assert_eq!(parse("  alt + A ").unwrap(), (VK_A, ALT));
    assert_eq!(parse("Ctrl + Shift + D").unwrap(), (VK_D, CTRL | SHIFT));
    assert_eq!(parse("F8").unwrap(), (VK_F8, 0));
    assert_eq!(parse("Win + Space").unwrap(), (VK_SPACE, WIN));
    assert!(validate(&settings(&["Alt+A", "Ctrl+D", "F24"])).is_ok());
}
#[test]
fn rejects_duplicates_and_invalid_keys() {
    for bad in [
        "",
        "A",
        "Shift+D",
        "Ctrl+",
        "Alt+Alt+A",
        "F25",
        "F0",
        "Win+L",
        "Win+Shift+S",
        "Ctrl+Alt+Delete",
        "Print Screen",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    assert!(validate(&settings(&["Ctrl + Shift + D", "shift+control+d"])).is_err());
    assert!(validate(&settings(&["F1", "F2", "F3", "F4"])).is_err());
}
#[test]
fn exact_modifiers_and_altgr() {
    let mut f = filter(&["Alt+A"]);
    for (k, m) in [
        (VK_SNAPSHOT, ALT),
        (VK_SNAPSHOT, WIN),
        (VK_A, ALT | CTRL),
        (VK_S, CTRL),
        (VK_S, SHIFT),
        (VK_S, WIN | SHIFT | ALT),
    ] {
        assert_eq!(f.event(k, false, || m), Pass);
        assert_eq!(f.event(k, true, || m), Pass);
    }
    assert_eq!(f.event(VK_S, false, || WIN | SHIFT), Fire);
    let mut f = filter(&["Ctrl+Alt+A"]);
    assert_eq!(
        f.event(VK_A, false, || modifier_mask(
            true, true, false, false, true
        )),
        Pass
    );
    assert_eq!(
        f.event(VK_A, false, || modifier_mask(
            true, true, false, false, false
        )),
        Fire
    );
}
#[test]
fn release_only_print_and_independent_toggles() {
    let mut f = filter(&[]);
    assert_eq!(f.event(VK_SNAPSHOT, true, || 0), Fire);
    assert_eq!(f.event(VK_SNAPSHOT, false, || 0), Fire);
    assert_eq!(f.event(VK_SNAPSHOT, true, || 0), Consume);
    let mut b = settings(&[]);
    b.print = false;
    f.map = Mapping::new(&b).unwrap();
    assert_eq!(f.event(VK_SNAPSHOT, true, || 0), Pass);
    assert_eq!(f.event(VK_S, false, || WIN | SHIFT), Fire);
    assert_eq!(f.event(VK_S, true, || 0), Consume);
    b.win_s = false;
    b.print = true;
    f.map = Mapping::new(&b).unwrap();
    assert_eq!(f.event(VK_SNAPSHOT, false, || 0), Fire);
    assert_eq!(f.event(VK_S, false, || WIN | SHIFT), Pass);
}
#[test]
fn held_key_survives_update_without_refiring() {
    let mut f = filter(&["Alt+A"]);
    assert_eq!(f.event(VK_A, false, || ALT), Fire);
    assert_eq!(f.event(VK_A, false, || ALT), Consume);
    f.map = filter(&["F8"]).map;
    assert_eq!(f.event(VK_A, true, || 0), Consume);
    assert_eq!(f.event(VK_A, false, || ALT), Pass);
    assert_eq!(f.event(VK_F8, false, || 0), Fire);
}
#[test]
fn recording_never_leaks_a_held_key_or_fires_on_editor_close() {
    let mut f = filter(&["Alt+A"]);
    assert_eq!(f.record(VK_A, false, || ALT), Record(ALT));
    assert_eq!(f.record(VK_A, false, || 0), Consume);
    assert_eq!(f.event(VK_A, true, || 0), Consume);
    assert_eq!(f.record(VK_SNAPSHOT, false, || 0), Consume);
    assert_eq!(f.event(VK_SNAPSHOT, true, || 0), Consume);
    assert_eq!(f.event(VK_SNAPSHOT, false, || 0), Fire);
    assert_eq!(f.record(VK_SNAPSHOT, true, || 0), Consume);
    assert_eq!(f.event(VK_SNAPSHOT, false, || 0), Fire);
    assert_eq!(f.record(VK_A, false, || u8::MAX), Pass);
}
#[test]
fn print_release_preserves_modified_or_initially_disabled_print() {
    let mut f = filter(&[]);
    assert_eq!(f.event(VK_SNAPSHOT, false, || ALT), Pass);
    assert_eq!(f.event(VK_SNAPSHOT, true, || 0), Pass);
    f.map.keys.clear();
    assert_eq!(f.event(VK_SNAPSHOT, false, || 0), Pass);
    f.map = filter(&[]).map;
    assert_eq!(f.event(VK_SNAPSHOT, true, || 0), Pass);
    assert_eq!(f.event(VK_SNAPSHOT, true, || 0), Fire);
}
#[test]
fn reserved_windows_key_is_identical_to_settings_label() {
    assert_eq!(combination(SNIP.0, SNIP.1), "Win + Shift + S");
}
#[test]
fn both_custom_chords_and_default_are_independent() {
    let mut f = filter(&["Alt+A", "Alt+S", "Ctrl+Alt+S"]);
    for (key, flags) in [(VK_A, ALT), (VK_S, ALT), (VK_S, CTRL | ALT), SNIP] {
        assert_eq!(f.event(key, false, || flags), Fire);
        assert_eq!(f.event(key, false, || flags), Consume);
        assert_eq!(f.event(key, true, || 0), Consume);
    }
    assert_eq!(f.event(VK_S, false, || u8::MAX), Pass);
}
#[test]
fn mouse_is_opt_in_and_preserves_modified_clicks() {
    let mut f = filter(&[]);
    for (i, k) in [VK_MBUTTON, VK_XBUTTON2, VK_XBUTTON1]
        .into_iter()
        .enumerate()
    {
        assert_eq!(f.event(k, false, || 0), Pass);
        f.map.mouse[i] = true;
        assert_eq!(f.event(k, false, || CTRL), Pass);
        assert_eq!(f.event(k, false, || 0), Fire);
        f.map.mouse[i] = false;
        assert_eq!(f.event(k, true, || 0), Consume);
    }
}
