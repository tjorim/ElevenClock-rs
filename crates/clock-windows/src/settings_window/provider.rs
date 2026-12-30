//! UI Automation provider of the drawn part of the Settings window: one flat list
//! of elements under the window, and the entries of an open list. The two text
//! fields are real edit controls and bring their own.
//!
//! As in the calendar's provider, a provider holds only an element's code and a
//! shared copy of the window's [`Snapshot`]: reads look in the copy and actions
//! are posted to the window as two numbers. No method panics.
use crate::{
    accessibility::{bool_variant, int_variant, return_object, text_variant},
    bindings::*,
    ui::{
        ClientRect,
        uia::{done, failure, int_array, none},
    },
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use windows_core::{HRESULT, IUnknown, IUnknownImpl, Interface, Result, implement};

/// Posted to the window to carry one [`Request`].
pub(super) const WM_SETTINGS_AUTOMATION: u32 = WM_APP as u32 + 2;

const UIA_CHECK_BOX: i32 = 50002;
const UIA_COMBO_BOX: i32 = 50003;
const UIA_IMAGE: i32 = 50006;
const UIA_LIST_ITEM: i32 = 50007;
const UIA_LIST: i32 = 50008;
const UIA_RADIO_BUTTON: i32 = 50013;
const UIA_TAB_ITEM: i32 = 50019;
const UIA_EXPAND_COLLAPSE: PATTERNID = 10005;
const UIA_HEADING_LEVEL_PROPERTY: PROPERTYID = 30173;
const UIA_HEADING_LEVEL_1: i32 = 80051;
const UIA_IS_OFFSCREEN_PROPERTY: PROPERTYID = 30022;
const UIA_ACCESS_KEY_PROPERTY: PROPERTYID = 30007;
const UIA_TOGGLE_STATE_PROPERTY: PROPERTYID = 30086;
const UIA_SELECTED_PROPERTY: PROPERTYID = 30079;
const UIA_EXPAND_STATE_PROPERTY: PROPERTYID = 30070;
const UIA_VALUE_PROPERTY: PROPERTYID = 30045;

/// The window's own element.
pub(super) const ROOT: u32 = 0;
/// The open list.
pub(super) const LIST: u32 = 1;
/// Its entries follow from here; widget codes are below.
pub(super) const ENTRY: u32 = 0x0100_0000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Role {
    Tab,
    Button,
    CheckBox,
    Radio,
    ComboBox,
    Text,
    Heading,
    /// A message or status line, announced when it changes.
    Live,
    Image,
    List,
    ListItem,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Element {
    pub code: u32,
    pub role: Role,
    pub name: String,
    /// What a combo box shows.
    pub value: String,
    /// In the client area of the window.
    pub rect: ClientRect,
    pub offscreen: bool,
    pub enabled: bool,
    pub focusable: bool,
    /// Checked, selected or expanded.
    pub on: bool,
    pub access: Option<char>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Snapshot {
    /// Screen position of the client area.
    pub origin: (i32, i32),
    /// In reading order; list entries after their list.
    pub elements: Vec<Element>,
    /// The element with the keyboard, while the window has it.
    pub focus: Option<u32>,
}
impl Snapshot {
    fn get(&self, code: u32) -> Option<&Element> {
        self.elements.iter().find(|element| element.code == code)
    }
    /// The element beside, above or below `code`, in reading order.
    #[allow(non_upper_case_globals)]
    fn neighbour(&self, code: u32, direction: NavigateDirection) -> Option<u32> {
        let children = |of| {
            let codes = self.elements.iter().map(|element| element.code);
            codes.filter(move |&code| parent(code) == of)
        };
        match direction {
            NavigateDirection_FirstChild => children(code).next(),
            NavigateDirection_LastChild => children(code).next_back(),
            _ if code == ROOT => None,
            NavigateDirection_Parent => Some(parent(code)),
            NavigateDirection_NextSibling => {
                children(parent(code)).skip_while(|&c| c != code).nth(1)
            }
            NavigateDirection_PreviousSibling => {
                children(parent(code)).take_while(|&c| c != code).last()
            }
            _ => None,
        }
    }
}

fn parent(code: u32) -> u32 {
    if code >= ENTRY { LIST } else { ROOT }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Request {
    /// Invoke, toggle, select, expand: what a click does.
    Press(u32),
    Collapse,
    Focus(u32),
}
impl Request {
    fn encode(self) -> (WPARAM, LPARAM) {
        match self {
            Self::Press(code) => (0, code as LPARAM),
            Self::Collapse => (1, 0),
            Self::Focus(code) => (2, code as LPARAM),
        }
    }
    pub(super) fn decode(wp: WPARAM, lp: LPARAM) -> Option<Self> {
        let code = u32::try_from(lp).ok()?;
        match wp {
            0 => Some(Self::Press(code)),
            1 => Some(Self::Collapse),
            2 => Some(Self::Focus(code)),
            _ => None,
        }
    }
}

struct Shared {
    window: u64,
    alive: AtomicBool,
    snapshot: Mutex<Snapshot>,
}
impl Shared {
    fn window(&self) -> HWND {
        self.window as usize as *mut _
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Snapshot> {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    /// Look something up in the snapshot, if the window is open and still shows
    /// `code`. The snapshot is locked while `look` runs, and the UI thread waits
    /// for that lock: only copy out what is needed, and call nothing outside.
    fn read<R>(&self, code: u32, look: impl FnOnce(&Snapshot) -> R) -> Result<R> {
        let found = {
            let snapshot = self.lock();
            let shown = self.alive.load(Ordering::Acquire)
                && (code == ROOT || snapshot.get(code).is_some());
            shown.then(|| look(&snapshot))
        };
        found.ok_or_else(|| failure(UIA_E_ELEMENTNOTAVAILABLE))
    }
    fn check(&self, code: u32) -> Result<()> {
        self.read(code, |_| ())
    }
    fn element(&self, code: u32) -> Result<Element> {
        self.read(code, |snapshot| snapshot.get(code).cloned())?
            .ok_or_else(|| failure(UIA_E_ELEMENTNOTAVAILABLE))
    }
    /// Queue `request` for the UI thread. It is carried out after this returns.
    fn post(&self, request: Request) -> Result<()> {
        let (first, second) = request.encode();
        // SAFETY: posts two numbers to the window; a destroyed window fails.
        unsafe { PostMessageW(Some(self.window()), WM_SETTINGS_AUTOMATION, first, second) }.ok()
    }
    fn press(&self, code: u32) -> Result<()> {
        if !self.element(code)?.enabled {
            return Err(failure(UIA_E_ELEMENTNOTENABLED));
        }
        self.post(Request::Press(code))
    }
}

fn simple(shared: &Arc<Shared>, code: u32) -> IRawElementProviderSimple {
    let shared = shared.clone();
    if code == ROOT {
        RootProvider { shared }.into()
    } else {
        ElementProvider { shared, code }.into()
    }
}

fn fragment(shared: &Arc<Shared>, code: u32) -> Result<IRawElementProviderFragment> {
    simple(shared, code).cast()
}

fn navigate(
    shared: &Arc<Shared>,
    code: u32,
    direction: NavigateDirection,
) -> Result<IRawElementProviderFragment> {
    let found = shared.read(code, |snapshot| snapshot.neighbour(code, direction))?;
    match found {
        Some(found) => fragment(shared, found),
        None => none(),
    }
}

fn bounds(shared: &Arc<Shared>, code: u32) -> Result<UiaRect> {
    shared.read(code, |snapshot| {
        snapshot
            .get(code)
            .filter(|element| !element.offscreen)
            .map_or_else(UiaRect::default, |element| UiaRect {
                left: f64::from(snapshot.origin.0 + element.rect.left),
                top: f64::from(snapshot.origin.1 + element.rect.top),
                width: f64::from(element.rect.width()),
                height: f64::from(element.rect.height()),
            })
    })
}

/// A child window that only shows a picture. Its element is in the window's own
/// list, so the window itself stays out of what a screen reader walks.
#[implement(IRawElementProviderSimple)]
struct PictureProvider {
    /// An `HWND`, kept as a number.
    window: usize,
}

impl IRawElementProviderSimple_Impl for PictureProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }
    fn GetPatternProvider(&self, _pattern: PATTERNID) -> Result<IUnknown> {
        none()
    }
    fn GetPropertyValue(&self, id: PROPERTYID) -> Result<VARIANT> {
        Ok(match id {
            _ if id == UIA_IsControlElementPropertyId || id == UIA_IsContentElementPropertyId => {
                bool_variant(false)
            }
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        // SAFETY: plain query; a destroyed window returns an error.
        unsafe { UiaHostProviderFromHwnd(self.window as HWND) }
    }
}

/// The answer to `WM_GETOBJECT` of a window that only shows a picture.
pub(super) fn picture_object(hwnd: HWND, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let provider: IRawElementProviderSimple = PictureProvider {
        window: hwnd as usize,
    }
    .into();
    return_object(&provider, hwnd, wp, lp)
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot
)]
struct RootProvider {
    shared: Arc<Shared>,
}

impl IRawElementProviderSimple_Impl for RootProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }
    fn GetPatternProvider(&self, _pattern: PATTERNID) -> Result<IUnknown> {
        self.shared.check(ROOT)?;
        none()
    }
    fn GetPropertyValue(&self, _id: PROPERTYID) -> Result<VARIANT> {
        self.shared.check(ROOT)?;
        // The window's title, type and state come from the host provider.
        Ok(VARIANT::default())
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        self.shared.check(ROOT)?;
        // SAFETY: plain query; a destroyed window returns an error.
        unsafe { UiaHostProviderFromHwnd(self.shared.window()) }
    }
}

impl IRawElementProviderFragment_Impl for RootProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        navigate(&self.shared, ROOT, direction)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.shared.check(ROOT)?;
        Ok(std::ptr::null_mut())
    }
    fn get_BoundingRectangle(&self) -> Result<UiaRect> {
        self.shared.check(ROOT)?;
        Ok(UiaRect::default())
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        self.shared.check(ROOT)?;
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> HRESULT {
        done(self.shared.check(ROOT))
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.shared.check(ROOT)?;
        simple(&self.shared, ROOT).cast()
    }
}

impl IRawElementProviderFragmentRoot_Impl for RootProvider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let code = self.shared.read(ROOT, |snapshot| {
            let x = (x as i32).saturating_sub(snapshot.origin.0);
            let y = (y as i32).saturating_sub(snapshot.origin.1);
            snapshot
                .elements
                .iter()
                .rev()
                .find(|element| !element.offscreen && element.rect.contains(x, y))
                .map_or(ROOT, |element| element.code)
        })?;
        fragment(&self.shared, code)
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        match self.shared.read(ROOT, |snapshot| snapshot.focus)? {
            Some(code) => fragment(&self.shared, code),
            None => none(),
        }
    }
}

/// Every element below the window. Which patterns it offers follows from its
/// role.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    IToggleProvider,
    ISelectionItemProvider,
    IExpandCollapseProvider,
    IValueProvider
)]
struct ElementProvider {
    shared: Arc<Shared>,
    code: u32,
}

impl IRawElementProviderSimple_Impl for ElementProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    #[allow(non_upper_case_globals)]
    fn GetPatternProvider(&self, pattern: PATTERNID) -> Result<IUnknown> {
        let role = self.shared.element(self.code)?.role;
        Ok(match (role, pattern) {
            (Role::Button, UIA_InvokePatternId) => {
                let provider: IInvokeProvider = self.to_interface();
                provider.into()
            }
            (Role::CheckBox, UIA_TogglePatternId) => {
                let provider: IToggleProvider = self.to_interface();
                provider.into()
            }
            (Role::Tab | Role::Radio | Role::ListItem, UIA_SelectionItemPatternId) => {
                let provider: ISelectionItemProvider = self.to_interface();
                provider.into()
            }
            (Role::ComboBox, UIA_EXPAND_COLLAPSE) => {
                let provider: IExpandCollapseProvider = self.to_interface();
                provider.into()
            }
            (Role::ComboBox, UIA_ValuePatternId) => {
                let provider: IValueProvider = self.to_interface();
                provider.into()
            }
            _ => return none(),
        })
    }

    #[allow(non_upper_case_globals)]
    fn GetPropertyValue(&self, id: PROPERTYID) -> Result<VARIANT> {
        let element = self.shared.element(self.code)?;
        Ok(match id {
            UIA_NamePropertyId => text_variant(&element.name),
            UIA_AutomationIdPropertyId => text_variant(&format!("settings.{}", element.code)),
            UIA_ControlTypePropertyId => int_variant(match element.role {
                Role::Tab => UIA_TAB_ITEM,
                Role::Button => UIA_ButtonControlTypeId,
                Role::CheckBox => UIA_CHECK_BOX,
                Role::Radio => UIA_RADIO_BUTTON,
                Role::ComboBox => UIA_COMBO_BOX,
                Role::Text | Role::Heading | Role::Live => UIA_TextControlTypeId,
                Role::Image => UIA_IMAGE,
                Role::List => UIA_LIST,
                Role::ListItem => UIA_LIST_ITEM,
            }),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => bool_variant(true),
            UIA_IsEnabledPropertyId => bool_variant(element.enabled),
            UIA_IsKeyboardFocusablePropertyId => bool_variant(element.focusable),
            UIA_HasKeyboardFocusPropertyId => bool_variant(
                self.shared.read(self.code, |snapshot| snapshot.focus)? == Some(self.code),
            ),
            UIA_IS_OFFSCREEN_PROPERTY => bool_variant(element.offscreen),
            UIA_LiveSettingPropertyId if element.role == Role::Live => {
                int_variant(LIVE_SETTING_POLITE)
            }
            UIA_HEADING_LEVEL_PROPERTY if element.role == Role::Heading => {
                int_variant(UIA_HEADING_LEVEL_1)
            }
            UIA_ACCESS_KEY_PROPERTY => element.access.map_or_else(VARIANT::default, |key| {
                text_variant(&format!("Alt+{}", key.to_ascii_uppercase()))
            }),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        self.shared.check(self.code)?;
        none()
    }
}

impl IRawElementProviderFragment_Impl for ElementProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        navigate(&self.shared, self.code, direction)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.shared.check(self.code)?;
        int_array(&[UiaAppendRuntimeId, self.code as i32])
    }
    fn get_BoundingRectangle(&self) -> Result<UiaRect> {
        bounds(&self.shared, self.code)
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        self.shared.check(self.code)?;
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> HRESULT {
        done(self.shared.element(self.code).and_then(|element| {
            if !element.focusable {
                return Err(failure(UIA_E_INVALIDOPERATION));
            }
            self.shared.post(Request::Focus(self.code))
        }))
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.shared.check(self.code)?;
        simple(&self.shared, ROOT).cast()
    }
}

impl IInvokeProvider_Impl for ElementProvider_Impl {
    fn Invoke(&self) -> HRESULT {
        done(self.shared.press(self.code))
    }
}

impl IToggleProvider_Impl for ElementProvider_Impl {
    fn Toggle(&self) -> HRESULT {
        done(self.shared.press(self.code))
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.shared.element(self.code)?.on {
            ToggleState_On
        } else {
            ToggleState_Off
        })
    }
}

impl ISelectionItemProvider_Impl for ElementProvider_Impl {
    fn Select(&self) -> HRESULT {
        done(self.shared.press(self.code))
    }
    fn AddToSelection(&self) -> HRESULT {
        done(self.shared.element(self.code).and_then(|element| {
            if element.on {
                Ok(())
            } else {
                Err(failure(UIA_E_INVALIDOPERATION))
            }
        }))
    }
    fn RemoveFromSelection(&self) -> HRESULT {
        done(self.shared.element(self.code).and_then(|element| {
            if element.on {
                Err(failure(UIA_E_INVALIDOPERATION))
            } else {
                Ok(())
            }
        }))
    }
    fn IsSelected(&self) -> Result<windows_core::BOOL> {
        Ok(self.shared.element(self.code)?.on.into())
    }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        self.shared.check(self.code)?;
        Ok(simple(&self.shared, parent(self.code)))
    }
}

impl IExpandCollapseProvider_Impl for ElementProvider_Impl {
    fn Expand(&self) -> HRESULT {
        done(self.shared.element(self.code).and_then(|element| {
            if element.on {
                Ok(())
            } else {
                self.shared.press(self.code)
            }
        }))
    }
    fn Collapse(&self) -> HRESULT {
        done(self.shared.element(self.code).and_then(|element| {
            if element.on {
                self.shared.post(Request::Collapse)
            } else {
                Ok(())
            }
        }))
    }
    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> {
        Ok(if self.shared.element(self.code)?.on {
            ExpandCollapseState_Expanded
        } else {
            ExpandCollapseState_Collapsed
        })
    }
}

/// Read only: a choice is made from the list.
impl IValueProvider_Impl for ElementProvider_Impl {
    fn SetValue(&self, _value: &windows_core::PCWSTR) -> HRESULT {
        done(Err(failure(UIA_E_INVALIDOPERATION)))
    }
    fn Value(&self) -> Result<windows_core::BSTR> {
        Ok(self.shared.element(self.code)?.value.as_str().into())
    }
    fn IsReadOnly(&self) -> Result<windows_core::BOOL> {
        self.shared.check(self.code)?;
        Ok(true.into())
    }
}

/// The window's accessibility object. Created and dropped on the UI thread, and
/// only once a UI Automation client asks or listens.
pub(super) struct SettingsAccessible {
    shared: Arc<Shared>,
    root: IRawElementProviderSimple,
}
impl SettingsAccessible {
    pub(super) fn new(window: HWND, snapshot: Snapshot) -> Self {
        let shared = Arc::new(Shared {
            window: window as usize as u64,
            alive: AtomicBool::new(true),
            snapshot: Mutex::new(snapshot),
        });
        let root = simple(&shared, ROOT);
        Self { shared, root }
    }

    /// The provider to answer `WM_GETOBJECT` with.
    pub(super) fn root(&self) -> &IRawElementProviderSimple {
        &self.root
    }

    /// Take the new state and tell clients what changed.
    pub(super) fn set(&self, snapshot: Snapshot) {
        let old = std::mem::replace(&mut *self.shared.lock(), snapshot.clone());
        // SAFETY: a plain query.
        if old == snapshot || !unsafe { UiaClientsAreListening() } {
            return;
        }
        let at = |code| simple(&self.shared, code);
        let codes = |s: &Snapshot| s.elements.iter().map(|e| e.code).collect::<Vec<_>>();
        // A failure to raise leaves nothing to recover.
        // SAFETY: in-process providers; no lock is held while raising.
        unsafe {
            if codes(&old) != codes(&snapshot) {
                let _ = UiaRaiseStructureChangedEvent(
                    &at(ROOT),
                    StructureChangeType_ChildrenInvalidated,
                    &mut [UiaAppendRuntimeId, ROOT as i32],
                );
            }
            for element in &snapshot.elements {
                let before = old.get(element.code);
                // A message that appears or changes is spoken.
                if element.role == Role::Live
                    && !element.name.is_empty()
                    && before.is_none_or(|b| b.name != element.name)
                {
                    let _ =
                        UiaRaiseAutomationEvent(&at(element.code), UIA_LiveRegionChangedEventId);
                }
                let Some(before) = before else {
                    continue;
                };
                let changed = |property, old: VARIANT, new: VARIANT| {
                    let _ = UiaRaiseAutomationPropertyChangedEvent(
                        &at(element.code),
                        property,
                        old,
                        new,
                    );
                };
                if before.on != element.on {
                    let int = |on: bool| int_variant(i32::from(on));
                    match element.role {
                        Role::CheckBox => {
                            changed(UIA_TOGGLE_STATE_PROPERTY, int(before.on), int(element.on))
                        }
                        Role::ComboBox => {
                            changed(UIA_EXPAND_STATE_PROPERTY, int(before.on), int(element.on))
                        }
                        _ => changed(
                            UIA_SELECTED_PROPERTY,
                            bool_variant(before.on),
                            bool_variant(element.on),
                        ),
                    }
                }
                if before.value != element.value {
                    changed(
                        UIA_VALUE_PROPERTY,
                        VARIANT::default(),
                        text_variant(&element.value),
                    );
                }
            }
            if old.focus != snapshot.focus
                && let Some(code) = snapshot.focus
            {
                let _ = UiaRaiseAutomationEvent(&at(code), UIA_AutomationFocusChangedEventId);
            }
        }
    }

    /// Let UI Automation drop its references and make every element
    /// unavailable. Idempotent; UI thread, before the window is destroyed.
    pub(super) fn disconnect(&self) {
        if self.shared.alive.load(Ordering::Acquire) {
            // SAFETY: the documented release for a window's providers, followed
            // by disconnecting the root that was handed out.
            unsafe {
                let _ = UiaReturnRawElementProvider(
                    self.shared.window(),
                    0,
                    0,
                    None::<&IRawElementProviderSimple>,
                );
                let _ = UiaDisconnectProvider(&self.root);
            }
            self.shared.alive.store(false, Ordering::Release);
        }
    }
}
impl Drop for SettingsAccessible {
    fn drop(&mut self) {
        self.disconnect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(code: u32, role: Role) -> Element {
        Element {
            code,
            role,
            name: format!("name {code}"),
            value: String::new(),
            rect: ClientRect::new(10, code as i32 % 100 * 20, 100, 20),
            offscreen: false,
            enabled: true,
            focusable: true,
            on: false,
            access: None,
        }
    }

    /// A button, a combo box and its open list of three entries.
    fn snapshot() -> Snapshot {
        Snapshot {
            origin: (-1000, 40),
            elements: vec![
                element(20, Role::Button),
                element(10, Role::ComboBox),
                element(LIST, Role::List),
                element(ENTRY, Role::ListItem),
                element(ENTRY + 1, Role::ListItem),
                element(ENTRY + 2, Role::ListItem),
            ],
            focus: Some(ENTRY + 1),
        }
    }

    fn accessible() -> SettingsAccessible {
        SettingsAccessible::new(std::ptr::null_mut(), snapshot())
    }

    /// The code of a provider, from its runtime id. The window itself has none.
    fn code_of(of: &IRawElementProviderFragment) -> Result<u32> {
        // SAFETY: an in-process provider; the array is read and freed, once.
        unsafe {
            let array = of.GetRuntimeId()?;
            if array.is_null() {
                return Ok(ROOT);
            }
            let mut code = 0i32;
            SafeArrayGetElement(array, &mut 1, std::ptr::from_mut(&mut code).cast()).ok()?;
            SafeArrayDestroy(array).ok()?;
            Ok(code as u32)
        }
    }

    fn step(from: &IRawElementProviderFragment, direction: NavigateDirection) -> Option<u32> {
        // SAFETY: an in-process provider.
        unsafe { from.Navigate(direction) }
            .ok()
            .map(|found| code_of(&found).unwrap())
    }

    #[test]
    fn siblings_and_children_are_in_reading_order() {
        let accessible = accessible();
        let codes: Vec<u32> = snapshot().elements.iter().map(|e| e.code).collect();
        for code in [ROOT].into_iter().chain(codes.iter().copied()) {
            let below = |of| {
                let below = codes.iter().copied().filter(move |&c| parent(c) == of);
                below.collect::<Vec<_>>()
            };
            let beside = if code == ROOT {
                Vec::new()
            } else {
                below(parent(code))
            };
            let at = beside.iter().position(|&c| c == code);
            let from = fragment(&accessible.shared, code).unwrap();
            for (direction, wanted) in [
                (
                    NavigateDirection_Parent,
                    (code != ROOT).then(|| parent(code)),
                ),
                (
                    NavigateDirection_NextSibling,
                    at.and_then(|at| beside.get(at + 1).copied()),
                ),
                (
                    NavigateDirection_PreviousSibling,
                    at.and_then(|at| beside.get(at.checked_sub(1)?).copied()),
                ),
                (NavigateDirection_FirstChild, below(code).first().copied()),
                (NavigateDirection_LastChild, below(code).last().copied()),
            ] {
                assert_eq!(step(&from, direction), wanted, "{direction} of {code}");
            }
        }
    }

    #[test]
    fn points_and_focus_find_the_element_on_top() {
        let accessible = accessible();
        let root: IRawElementProviderFragmentRoot = accessible.root().cast().unwrap();
        // SAFETY: an in-process provider.
        let (focus, hit, outside) = unsafe {
            let entry = fragment(&accessible.shared, ENTRY + 2).unwrap();
            let at = entry.get_BoundingRectangle().unwrap();
            (
                root.GetFocus().unwrap(),
                root.ElementProviderFromPoint(at.left + 1.0, at.top + 1.0)
                    .unwrap(),
                root.ElementProviderFromPoint(0.0, 0.0).unwrap(),
            )
        };
        assert_eq!(code_of(&focus).unwrap(), ENTRY + 1);
        assert_eq!(code_of(&hit).unwrap(), ENTRY + 2);
        assert_eq!(code_of(&outside).unwrap(), ROOT);
    }

    #[test]
    fn an_entry_of_a_closed_list_and_a_closed_window_are_unavailable() {
        let accessible = accessible();
        let held = |code| fragment(&accessible.shared, code).unwrap();
        let (root, button, entry) = (held(ROOT), held(20), held(ENTRY));
        let gone = |of: &IRawElementProviderFragment| {
            let simple: IRawElementProviderSimple = of.cast().unwrap();
            // SAFETY: an in-process provider.
            let errors = unsafe {
                [
                    simple.GetPropertyValue(UIA_NamePropertyId).err(),
                    simple
                        .GetPropertyValue(UIA_HasKeyboardFocusPropertyId)
                        .err(),
                    simple.GetPatternProvider(UIA_InvokePatternId).err(),
                    of.Navigate(NavigateDirection_NextSibling).err(),
                    of.Navigate(NavigateDirection_Parent).err(),
                    of.get_BoundingRectangle().err(),
                    of.GetRuntimeId().err(),
                    of.FragmentRoot().err(),
                    of.SetFocus().ok().err(),
                ]
            };
            let gone = HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32);
            errors
                .iter()
                .all(|error| error.as_ref().is_some_and(|error| error.code() == gone))
        };
        assert!(!gone(&entry) && !gone(&button));
        let mut closed = snapshot();
        closed.elements.truncate(2);
        closed.focus = None;
        accessible.set(closed);
        assert!(gone(&entry) && !gone(&button));
        assert_eq!(step(&button, NavigateDirection_NextSibling), Some(10));
        assert_eq!(step(&root, NavigateDirection_LastChild), Some(10));
        accessible.disconnect();
        assert!(gone(&root) && gone(&button) && gone(&entry));
    }
}
