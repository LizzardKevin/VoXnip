use super::focus::terminal;
use windows::{
    core::BOOL,
    Win32::{
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
            Variant::{VARIANT, VT_BOOL},
        },
        UI::{Accessibility::*, WindowsAndMessaging::GetForegroundWindow},
    },
};

pub(super) enum Lookup {
    Editor(Editor),
    ActivatingChat,
    OpaqueWeixin,
}

pub(super) struct Editor {
    element: IUIAutomationElement,
    // A Qt chat editor can destroy its Win32 caret without moving the
    // insertion point. Keep the original range, without fetching any text.
    chat_caret: Option<IUIAutomationTextRange>,
}

impl Editor {
    pub fn is_chat(&self) -> bool {
        self.chat_caret.is_some()
    }
    fn same_range(&self, other: &Self) -> bool {
        match (&self.chat_caret, &other.chat_caret) {
            (None, None) => true,
            (Some(a), Some(b)) => unsafe {
                a.CompareEndpoints(
                    TextPatternRangeEndpoint_Start,
                    b,
                    TextPatternRangeEndpoint_Start,
                )
                .ok()
                    == Some(0)
            },
            _ => false,
        }
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub(super) struct Automation {
    client: IUIAutomation2,
    cache: IUIAutomationCacheRequest,
    // COM objects above must be released before leaving the apartment.
    _apartment: Apartment,
}

impl Automation {
    pub fn new() -> Option<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let apartment = Apartment;
            let client: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            client.SetConnectionTimeout(100).ok()?;
            client.SetTransactionTimeout(100).ok()?;
            let cache = client.CreateCacheRequest().ok()?;
            // Never fetch Name, Value, window titles or the contents of a range.
            for id in [
                UIA_ProcessIdPropertyId,
                UIA_ControlTypePropertyId,
                UIA_ClassNamePropertyId,
                UIA_FrameworkIdPropertyId,
                UIA_NativeWindowHandlePropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_IsValuePatternAvailablePropertyId,
                UIA_ValueIsReadOnlyPropertyId,
            ] {
                cache.AddProperty(id).ok()?;
            }
            cache.AddPattern(UIA_TextPatternId).ok()?;
            Some(Self {
                client,
                cache,
                _apartment: apartment,
            })
        }
    }

    pub fn lookup(&self, process: u32) -> Option<Lookup> {
        let mut element = unsafe { self.client.GetFocusedElementBuildCache(&self.cache) }.ok()?;
        unsafe {
            if element.CachedProcessId().ok()? as u32 != process {
                return None;
            }
            let class = element.CachedClassName().ok()?.to_string();
            let kind = element.CachedControlType().ok()?;
            if kind == UIA_WindowControlTypeId
                && super::weixin::host_class(&class)
                && element.CachedFrameworkId().ok()? == "Win32"
                && element.CachedNativeWindowHandle().ok()?.0 == GetForegroundWindow().0
                && element.CachedHasKeyboardFocus().ok()?.as_bool()
                && super::input::weixin_process(process)
            {
                return Some(Lookup::OpaqueWeixin);
            } else if chat_host(kind, &class) {
                let top = element.CachedNativeWindowHandle().ok()?;
                if top.0.is_null()
                    || top != GetForegroundWindow()
                    || element.CachedFrameworkId().ok()? != "Qt"
                {
                    return None;
                }
                // Qt can report the active window before restoring its child.
                // Resolve only a unique focused editor inside that exact HWND.
                let fields = self.focused_edits(&element)?;
                match fields.Length().ok()? {
                    0 => return Some(Lookup::ActivatingChat),
                    1 => element = fields.GetElement(0).ok()?,
                    _ => return None,
                }
                let editor = Self::validate(element, process)?;
                return editor.is_chat().then_some(Lookup::Editor(editor));
            } else if class == "QWidget"
                && kind == UIA_GroupControlTypeId
                && element.CachedFrameworkId().ok()? == "Qt"
            {
                // A QTextEdit viewport can be the focused accessible object.
                // Only walk one edge to its owning editor, never to a sibling.
                let parent = self
                    .client
                    .RawViewWalker()
                    .ok()?
                    .GetParentElementBuildCache(&element, &self.cache)
                    .ok()?;
                let editor = Self::validate(parent, process)?;
                return editor.is_chat().then_some(Lookup::Editor(editor));
            } else if chromium_host(kind, &class) {
                std::thread::sleep(std::time::Duration::from_millis(8));
                element = self.client.GetFocusedElementBuildCache(&self.cache).ok()?;
            }
        }
        Self::validate(element, process).map(Lookup::Editor)
    }

    fn focused_edits(&self, window: &IUIAutomationElement) -> Option<IUIAutomationElementArray> {
        unsafe {
            let focused = self
                .client
                .CreatePropertyCondition(UIA_HasKeyboardFocusPropertyId, &true.into())
                .ok()?;
            let edit = self
                .client
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_EditControlTypeId.0.into())
                .ok()?;
            let search = self.client.CreateAndCondition(&focused, &edit).ok()?;
            window
                .FindAllBuildCache(TreeScope_Descendants, &search, &self.cache)
                .ok()
        }
    }

    fn validate(element: IUIAutomationElement, process: u32) -> Option<Editor> {
        unsafe {
            if element.CachedProcessId().ok()? as u32 != process
                || !element.CachedHasKeyboardFocus().ok()?.as_bool()
                || !element.CachedIsEnabled().ok()?.as_bool()
                || element.CachedIsOffscreen().ok()?.as_bool()
                || cached_bool(&element, UIA_IsPasswordPropertyId)?
            {
                return None;
            }
            let kind = element.CachedControlType().ok()?;
            let class = element.CachedClassName().ok()?.to_string();
            let chat = kind == UIA_EditControlTypeId
                && element.CachedFrameworkId().is_ok_and(|f| f == "Qt")
                && (class == CHAT_INPUT
                    || (matches!(class.as_str(), "mmui::XTextEdit" | "QTextEdit")
                        && element
                            .CurrentAutomationId()
                            .is_ok_and(|id| chat_id(&id.to_string()))));
            if !chat && !editor_class(kind, &class) {
                return None;
            }

            let value = cached_bool(&element, UIA_IsValuePatternAvailablePropertyId);
            if value == Some(true)
                && (kind == UIA_GroupControlTypeId
                    || cached_bool(&element, UIA_ValueIsReadOnlyPropertyId)?)
            {
                return None;
            }
            let text: IUIAutomationTextPattern =
                element.GetCachedPatternAs(UIA_TextPatternId).ok()?;
            let caret = insertion_point(&text)?;
            if value != Some(true) && !editable_caret(&element, kind, &text, caret.clone())? {
                return None;
            }
            Some(Editor {
                element,
                chat_caret: chat.then_some(caret),
            })
        }
    }

    // The caller separately checks the app's package identity.
    pub fn is_composer(&self, field: &Editor) -> bool {
        let element = &field.element;
        unsafe {
            element
                .CachedControlType()
                .is_ok_and(|kind| [UIA_EditControlTypeId, UIA_GroupControlTypeId].contains(&kind))
                && element.CachedFrameworkId().is_ok_and(|id| id == "Chrome")
                && element
                    .CachedClassName()
                    .is_ok_and(|class| composer_class(&class.to_string()))
        }
    }

    pub fn same(&self, first: &Editor, second: &Editor) -> bool {
        unsafe {
            self.client
                .CompareElements(&first.element, &second.element)
                .is_ok_and(|same| same.as_bool())
                && first.same_range(second)
                && self.is_composer(first) == self.is_composer(second)
        }
    }
}

const CHAT_INPUT: &str = "mmui::ChatInputField";

fn chat_host(kind: UIA_CONTROLTYPE_ID, class: &str) -> bool {
    matches!(class, "mmui::MainWindow" | "mmui::ChatSingleWindow")
        && [UIA_WindowControlTypeId, UIA_PaneControlTypeId].contains(&kind)
}

// Qt may qualify the object name with its application and window path.
// Exact leaf comparison excludes search boxes, viewports and similarly named controls.
fn chat_id(id: &str) -> bool {
    id.rsplit('.').next() == Some("chat_input_field")
}

fn editor_class(kind: UIA_CONTROLTYPE_ID, class: &str) -> bool {
    // Qt exposes ValuePattern for nearly all non-static controls, including
    // Weixin search and login fields. Restrict this family to chat input.
    if class.starts_with("mmui::") {
        return class == CHAT_INPUT && kind == UIA_EditControlTypeId;
    }
    [
        UIA_EditControlTypeId,
        UIA_DocumentControlTypeId,
        UIA_GroupControlTypeId,
    ]
    .contains(&kind)
        && !terminal(&class.to_ascii_lowercase())
}

fn chromium_host(kind: UIA_CONTROLTYPE_ID, class: &str) -> bool {
    (kind == UIA_WindowControlTypeId && class == "Chrome_WidgetWin_1")
        || (kind == UIA_PaneControlTypeId
            && matches!(class, "RootView" | "Chrome_RenderWidgetHostHWND"))
}

fn composer_class(class: &str) -> bool {
    class
        .split_ascii_whitespace()
        .any(|token| matches!(token, "ProseMirror" | "tiptap" | "agent-input-editor"))
}

fn cached_bool(element: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> Option<bool> {
    // Ask explicitly for "not supported" instead of accepting a default false.
    boolean(&unsafe { element.GetCachedPropertyValueEx(id, true) }.ok()?)
}

fn boolean(value: &VARIANT) -> Option<bool> {
    if value.vt() != VT_BOOL {
        return None;
    }
    bool::try_from(value).ok()
}

fn unique<T>(count: i32, first: impl FnOnce() -> Option<T>) -> Option<T> {
    (count == 1).then(first)?
}

// An insertion point is one collapsed range. Missing ranges and failed
// provider calls cannot prove an existing selection is safe.
fn insertion_point(text: &IUIAutomationTextPattern) -> Option<IUIAutomationTextRange> {
    unsafe {
        let ranges = text.GetSelection().ok()?;
        let caret = unique(ranges.Length().ok()?, || ranges.GetElement(0).ok())?;
        let length = caret
            .CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                &caret,
                TextPatternRangeEndpoint_End,
            )
            .ok()?;
        (length == 0).then_some(caret)
    }
}

// A plain contenteditable may expose a Group with TextPattern only. Its
// selection can be shared across the page, so also verify both boundaries.
fn editable_caret(
    element: &IUIAutomationElement,
    kind: UIA_CONTROLTYPE_ID,
    text: &IUIAutomationTextPattern,
    selection: IUIAutomationTextRange,
) -> Option<bool> {
    use TextPatternRangeEndpoint_End as END;
    use TextPatternRangeEndpoint_Start as START;
    unsafe {
        let caret = if let Ok(text2) =
            element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
        {
            let mut active = BOOL::default();
            let caret = text2.GetCaretRange(&mut active).ok()?;
            (active.as_bool() && caret.CompareEndpoints(START, &selection, START).ok()? == 0)
                .then_some(caret)?
        } else {
            if kind == UIA_DocumentControlTypeId {
                return None;
            }
            let bounds = text.DocumentRange().ok()?;
            if selection.CompareEndpoints(START, &bounds, START).ok()? < 0
                || selection.CompareEndpoints(END, &bounds, END).ok()? > 0
            {
                return None;
            }
            selection
        };
        boolean(&caret.GetAttributeValue(UIA_IsReadOnlyAttributeId).ok()?)
            .map(|read_only| !read_only)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weixin_chat_must_be_an_edit_and_never_the_search_or_login_field() {
        assert!(editor_class(UIA_EditControlTypeId, "mmui::ChatInputField"));
        assert!(!editor_class(
            UIA_GroupControlTypeId,
            "mmui::ChatInputField"
        ));
        for class in [
            "mmui::XValidatorTextEdit",
            "mmui::XDialog",
            "mmui::LoginWindow",
            "mmui::ChatInputFieldPreview",
            "mmui::MainWindow",
        ] {
            assert!(!editor_class(UIA_EditControlTypeId, class));
        }
        assert!(editor_class(UIA_EditControlTypeId, "ProseMirror"));
        assert!(editor_class(UIA_GroupControlTypeId, ""));
        assert!(!editor_class(
            UIA_EditControlTypeId,
            "xterm-helper-textarea"
        ));
        assert!(!editor_class(UIA_ButtonControlTypeId, "ProseMirror"));
    }

    #[test]
    fn main_and_detached_chat_fields_may_use_qualified_qt_ids() {
        for host in ["mmui::MainWindow", "mmui::ChatSingleWindow"] {
            assert!(chat_host(UIA_WindowControlTypeId, host));
            assert!(chat_id(&format!("QApplication.{host}.chat_input_field")));
        }
        assert!(chat_id("chat_input_field"));
        for unrelated in [
            "mmui::LoginWindow",
            "mmui::SearchMsgUniqueChatWindow",
            "mmui::MainWindowPreview",
        ] {
            assert!(!chat_host(UIA_WindowControlTypeId, unrelated));
        }
        for unrelated in [
            "search_chat_input_field",
            "chat_input_field.qt_scrollarea_viewport",
            "chat_input_field_2",
        ] {
            assert!(!chat_id(unrelated));
        }
    }

    #[test]
    fn only_exact_composer_tokens_qualify_for_combined_paste() {
        for class in [
            "ProseMirror",
            "tiptap ProseMirror is-focused",
            "editor\tProseMirror",
        ] {
            assert!(composer_class(class));
        }
        for class in [
            "",
            "prosemirror",
            "ProseMirror-trailingBreak",
            "otherProseMirror",
        ] {
            assert!(!composer_class(class));
        }
    }

    #[test]
    fn only_a_chromium_host_can_defer_focus_resolution() {
        assert!(chromium_host(UIA_WindowControlTypeId, "Chrome_WidgetWin_1"));
        assert!(chromium_host(UIA_PaneControlTypeId, "RootView"));
        assert!(!chromium_host(UIA_EditControlTypeId, "RootView"));
        assert!(!chromium_host(
            UIA_ButtonControlTypeId,
            "Chrome_WidgetWin_1"
        ));
        assert!(!chromium_host(UIA_WindowControlTypeId, "mmui::XDialog"));
    }

    #[test]
    fn missing_or_ambiguous_fields_and_ranges_never_use_the_first_match() {
        assert_eq!(unique(1, || Some(42)), Some(42));
        assert_eq!(unique(1, || None::<i32>), None);
        for count in [-1, 0, 2, 100] {
            assert_eq!(unique::<i32>(count, || panic!("ambiguous result")), None);
        }
    }

    #[test]
    fn unsupported_or_ambiguous_accessibility_flags_are_not_false() {
        assert_eq!(boolean(&VARIANT::default()), None);
        assert_eq!(boolean(&VARIANT::from(0i32)), None);
        assert_eq!(boolean(&VARIANT::from(false)), Some(false));
        assert_eq!(boolean(&VARIANT::from(true)), Some(true));
    }
}
