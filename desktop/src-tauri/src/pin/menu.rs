use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Edit,
    Undo,
    Redo,
    Copy,
    Save,
    Reset,
    Top,
    Plus,
    Close,
}

use Action::*;

pub(super) fn key(code: u16, ctrl: bool, shift: bool) -> Option<Action> {
    Some(match (code, ctrl, shift) {
        (VK_E, false, false) => Edit,
        (VK_C, true, false) => Copy,
        (VK_S, true, false) => Save,
        (VK_Z, true, false) => Undo,
        (VK_Y, true, false) | (VK_Z, true, true) => Redo,
        (VK_0, true, false) => Reset,
        (VK_ESCAPE, false, false) => Close,
        _ => return None,
    })
}

pub(super) fn failure(lang: &str) -> &'static str {
    match lang {
        "zh" => "无法显示贴图。",
        "ja" => "画像を表示できません。",
        "ko" => "고정한 이미지를 표시할 수 없습니다.",
        "fr" => "Impossible d’afficher l’image épinglée.",
        "es" => "No se puede mostrar la imagen fijada.",
        _ => "Unable to display the pinned image.",
    }
}

fn labels(lang: &str) -> [&'static str; 9] {
    match lang {
        "zh" => [
            "继续标注",
            "撤销",
            "重做",
            "复制图片",
            "保存图片",
            "原始大小",
            "置顶",
            "贴图增强",
            "关闭贴图",
        ],
        "ja" => [
            "注釈を続ける",
            "元に戻す",
            "やり直す",
            "画像をコピー",
            "画像を保存",
            "元のサイズ",
            "常に手前に表示",
            "ピンの拡張機能",
            "閉じる",
        ],
        "ko" => [
            "주석 계속 편집",
            "실행 취소",
            "다시 실행",
            "이미지 복사",
            "이미지 저장",
            "원래 크기",
            "항상 위에 표시",
            "고정 이미지 추가 기능",
            "닫기",
        ],
        "fr" => [
            "Reprendre les annotations",
            "Annuler",
            "Rétablir",
            "Copier l’image",
            "Enregistrer l’image",
            "Taille réelle",
            "Toujours au premier plan",
            "Options de l’épingle",
            "Fermer",
        ],
        "es" => [
            "Seguir anotando",
            "Deshacer",
            "Rehacer",
            "Copiar imagen",
            "Guardar imagen",
            "Tamaño original",
            "Siempre visible",
            "Opciones de la imagen fijada",
            "Cerrar",
        ],
        _ => [
            "Continue annotating",
            "Undo",
            "Redo",
            "Copy image",
            "Save image",
            "Actual size",
            "Always on top",
            "Pin enhancements",
            "Close",
        ],
    }
}

const ITEMS: [(Action, &str); 9] = [
    (Edit, "E"),
    (Undo, "Ctrl+Z"),
    (Redo, "Ctrl+Y"),
    (Copy, "Ctrl+C"),
    (Save, "Ctrl+S"),
    (Reset, "Ctrl+0"),
    (Top, ""),
    (Plus, ""),
    (Close, "Esc"),
];

pub(super) unsafe fn create(options: &Options, doc: &Doc, plus: Option<bool>) -> Option<HMENU> {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return None;
    }
    for (i, ((action, key), name)) in ITEMS.into_iter().zip(labels(&options.lang)).enumerate() {
        if (action == Reset && !options.editor.pin_zoom) || (action == Plus && plus.is_none()) {
            continue;
        }
        if matches!(action, Copy | Reset | Close) || (action == Top && !options.editor.pin_zoom) {
            AppendMenuW(menu, MF_SEPARATOR, 0, null_mut());
        }
        let flag = match action {
            Undo if !doc.can_undo() => MF_GRAYED,
            Redo if !doc.can_redo() => MF_GRAYED,
            Top if options.editor.pin_top => MF_CHECKED,
            Plus if plus == Some(true) => MF_CHECKED,
            _ => MF_STRING,
        };
        let text: Vec<_> = format!("{name}\t{key}\0").encode_utf16().collect();
        AppendMenuW(menu, flag, i + 1, text.as_ptr());
    }
    Some(menu)
}

pub(super) unsafe fn choose(
    hwnd: HWND,
    options: &Options,
    doc: &Doc,
    at: POINT,
    active: bool,
) -> Option<Action> {
    let plus =
        (active || crate::plugins::available(crate::plugins::Kind::PinPlus)).then_some(active);
    let menu = create(options, doc, plus)?;
    let id = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
        at.x,
        at.y,
        0,
        hwnd,
        null_mut(),
    );
    DestroyMenu(menu);
    ITEMS.get((id - 1) as usize).map(|item| item.0)
}
