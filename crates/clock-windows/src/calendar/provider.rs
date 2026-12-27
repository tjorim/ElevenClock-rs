//! UI Automation provider of the calendar pop-up (Windows only): the elements of
//! [`tree`](super::tree) as a fragment tree under the pop-up window.
//!
//! UI Automation calls on threads of its choosing. A provider therefore holds
//! only an [`Element`] and a shared copy of the window's [`Snapshot`]: reads use
//! the copy, and actions are posted to the window as two numbers, so nothing
//! borrowed and no COM pointer crosses threads. No method panics. After the
//! pop-up closed, or once its element left the grid, every call answers
//! `UIA_E_ELEMENTNOTAVAILABLE`.
use super::tree::{Action, Element, Kind, Notice, Snapshot, row_start, rows, slot};
use crate::{
    accessibility::{bool_variant, int_variant, text_variant},
    bindings::*,
};
use clock_core::calendar::DAYS_PER_WEEK;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use windows_core::{Error, HRESULT, IUnknown, IUnknownImpl, Interface, Result, implement};

/// Posted to the pop-up window to carry one [`Action`].
pub(super) const WM_POPUP_AUTOMATION: u32 = WM_APP as u32 + 2;

const E_INVALIDARG: u32 = 0x8007_0057;
const E_OUTOFMEMORY: u32 = 0x8007_000E;

fn failure(code: u32) -> Error {
    Error::from_hresult(HRESULT(code as i32))
}

/// "S_OK with a null pointer": there is no such element or pattern.
fn none<T>() -> Result<T> {
    Err(Error::empty())
}

fn done(result: Result<()>) -> HRESULT {
    match result {
        Ok(()) => HRESULT(0),
        Err(error) => error.code(),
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

    /// The snapshot, if the window is open and still shows `element`.
    fn read(&self, element: Element) -> Result<Snapshot> {
        let snapshot = self
            .snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if self.alive.load(Ordering::Acquire) && element.exists(&snapshot) {
            Ok(snapshot)
        } else {
            Err(failure(UIA_E_ELEMENTNOTAVAILABLE))
        }
    }

    /// Queue `action` for the UI thread. It is carried out after this returns.
    fn post(&self, action: Action) -> Result<()> {
        let (first, second) = action.encode();
        // SAFETY: posts two numbers to the window; a destroyed window fails.
        unsafe { PostMessageW(Some(self.window()), WM_POPUP_AUTOMATION, first, second) }.ok()
    }
}

fn simple(shared: &Arc<Shared>, element: Element) -> IRawElementProviderSimple {
    let shared = shared.clone();
    match element {
        Element::Root => RootProvider { shared }.into(),
        element => ElementProvider { shared, element }.into(),
    }
}

fn fragment(shared: &Arc<Shared>, element: Element) -> Result<IRawElementProviderFragment> {
    simple(shared, element).cast()
}

fn navigate(
    shared: &Arc<Shared>,
    element: Element,
    direction: NavigateDirection,
) -> Result<IRawElementProviderFragment> {
    let snapshot = shared.read(element)?;
    #[allow(non_upper_case_globals)]
    let found = match direction {
        NavigateDirection_Parent => element.parent(&snapshot),
        NavigateDirection_NextSibling => element.sibling(&snapshot, true),
        NavigateDirection_PreviousSibling => element.sibling(&snapshot, false),
        NavigateDirection_FirstChild => element.children(&snapshot).first().copied(),
        NavigateDirection_LastChild => element.children(&snapshot).last().copied(),
        _ => None,
    };
    match found {
        Some(found) => fragment(shared, found),
        None => none(),
    }
}

fn runtime_id(element: Element) -> [i32; 3] {
    let (kind, value) = element.key();
    [UiaAppendRuntimeId, i32::from(kind), value]
}

fn bounding_rectangle(shared: &Arc<Shared>, element: Element) -> Result<UiaRect> {
    let snapshot = shared.read(element)?;
    Ok(element
        .rect(&snapshot)
        .map_or_else(UiaRect::default, |rect| UiaRect {
            left: f64::from(snapshot.origin.0 + rect.left),
            top: f64::from(snapshot.origin.1 + rect.top),
            width: f64::from(rect.width()),
            height: f64::from(rect.height()),
        }))
}

fn set_focus(shared: &Arc<Shared>, element: Element) -> Result<()> {
    let snapshot = shared.read(element)?;
    if element == Element::Root {
        // UI Automation focuses the window itself.
        return Ok(());
    }
    if !element.is_focusable(&snapshot) {
        return Err(failure(UIA_E_INVALIDOPERATION));
    }
    shared.post(Action::Focus(element))
}

fn property(shared: &Arc<Shared>, element: Element, id: PROPERTYID) -> Result<VARIANT> {
    let snapshot = shared.read(element)?;
    let root = element == Element::Root;
    #[allow(non_upper_case_globals)]
    Ok(match id {
        UIA_NamePropertyId => text_variant(&element.name(&snapshot)),
        UIA_AutomationIdPropertyId => text_variant(&element.automation_id()),
        UIA_ControlTypePropertyId => int_variant(match element.kind() {
            Kind::Pane => UIA_PaneControlTypeId,
            Kind::Text => UIA_TextControlTypeId,
            Kind::Button => UIA_ButtonControlTypeId,
            Kind::Calendar => UIA_CalendarControlTypeId,
            Kind::HeaderItem => UIA_HeaderItemControlTypeId,
            Kind::DataItem => UIA_DataItemControlTypeId,
        }),
        UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => {
            bool_variant(element.is_listed(&snapshot))
        }
        UIA_IsEnabledPropertyId => bool_variant(element.is_enabled(&snapshot)),
        // For the window itself these come from the host provider.
        UIA_IsKeyboardFocusablePropertyId if !root => bool_variant(element.is_focusable(&snapshot)),
        UIA_HasKeyboardFocusPropertyId if !root => bool_variant(element.has_focus(&snapshot)),
        UIA_LiveSettingPropertyId if matches!(element, Element::Title(_) | Element::CopyStatus) => {
            int_variant(LIVE_SETTING_POLITE)
        }
        _ => VARIANT::default(),
    })
}

fn int_array(values: &[i32]) -> Result<*mut SAFEARRAY> {
    // SAFETY: a new vector of `values.len()` integers, filled within its bounds.
    unsafe {
        let array = SafeArrayCreateVector(VT_I4 as u16, 0, values.len() as u32);
        if array.is_null() {
            return Err(failure(E_OUTOFMEMORY));
        }
        for (mut index, value) in (0i32..).zip(values) {
            let put = SafeArrayPutElement(array, &mut index, std::ptr::from_ref(value).cast());
            if let Err(error) = put.ok() {
                let _ = SafeArrayDestroy(array);
                return Err(error);
            }
        }
        Ok(array)
    }
}

fn provider_array(shared: &Arc<Shared>, elements: &[Element]) -> Result<*mut SAFEARRAY> {
    // SAFETY: a new vector of interface pointers, filled within its bounds; the
    // array takes its own reference to each.
    unsafe {
        let array = SafeArrayCreateVector(VT_UNKNOWN as u16, 0, elements.len() as u32);
        if array.is_null() {
            return Err(failure(E_OUTOFMEMORY));
        }
        for (mut index, element) in (0i32..).zip(elements) {
            let provider = simple(shared, *element);
            let put = SafeArrayPutElement(array, &mut index, provider.as_raw());
            if let Err(error) = put.ok() {
                let _ = SafeArrayDestroy(array);
                return Err(error);
            }
        }
        Ok(array)
    }
}

/// The window's own element, root of the fragment tree.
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
        self.shared.read(Element::Root)?;
        none()
    }
    fn GetPropertyValue(&self, id: PROPERTYID) -> Result<VARIANT> {
        property(&self.shared, Element::Root, id)
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        self.shared.read(Element::Root)?;
        // SAFETY: plain query; a destroyed window returns an error.
        unsafe { UiaHostProviderFromHwnd(self.shared.window()) }
    }
}

impl IRawElementProviderFragment_Impl for RootProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        navigate(&self.shared, Element::Root, direction)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.shared.read(Element::Root)?;
        // The host provider identifies the window.
        Ok(std::ptr::null_mut())
    }
    fn get_BoundingRectangle(&self) -> Result<UiaRect> {
        bounding_rectangle(&self.shared, Element::Root)
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        self.shared.read(Element::Root)?;
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> HRESULT {
        done(set_focus(&self.shared, Element::Root))
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.shared.read(Element::Root)?;
        simple(&self.shared, Element::Root).cast()
    }
}

impl IRawElementProviderFragmentRoot_Impl for RootProvider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let snapshot = self.shared.read(Element::Root)?;
        let x = (x as i32).saturating_sub(snapshot.origin.0);
        let y = (y as i32).saturating_sub(snapshot.origin.1);
        fragment(&self.shared, Element::at(&snapshot, x, y))
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let snapshot = self.shared.read(Element::Root)?;
        if !snapshot.active {
            return none();
        }
        fragment(&self.shared, Element::focus_target(&snapshot))
    }
}

/// Every element below the root. Which patterns it offers follows from what it
/// is.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    IGridProvider,
    ITableProvider,
    ISelectionProvider,
    IGridItemProvider,
    ITableItemProvider,
    ISelectionItemProvider
)]
struct ElementProvider {
    shared: Arc<Shared>,
    element: Element,
}
impl ElementProvider {
    fn read(&self) -> Result<Snapshot> {
        self.shared.read(self.element)
    }

    /// The snapshot and this day's date, row and column in its grid.
    fn day(&self) -> Result<(Snapshot, time::Date, usize, usize)> {
        let snapshot = self.read()?;
        let Element::Day(date) = self.element else {
            return Err(failure(UIA_E_INVALIDOPERATION));
        };
        let (_, row, col, _) = super::tree::cell(&snapshot.state, date)
            .ok_or_else(|| failure(UIA_E_ELEMENTNOTAVAILABLE))?;
        Ok((snapshot, date, row, col))
    }

    /// The snapshot and this grid's place.
    fn grid(&self) -> Result<(Snapshot, usize)> {
        let snapshot = self.read()?;
        let Element::Grid(key) = self.element else {
            return Err(failure(UIA_E_INVALIDOPERATION));
        };
        let place = slot(&snapshot.state, key).ok_or_else(|| failure(UIA_E_ELEMENTNOTAVAILABLE))?;
        Ok((snapshot, place))
    }

    /// The selected day, if this grid holds it.
    fn selection(&self) -> Result<Option<time::Date>> {
        let (snapshot, _) = self.grid()?;
        let selected = snapshot.state.selected();
        let here = Element::grid_of(&snapshot, selected) == self.element;
        Ok(here.then_some(selected))
    }
}

impl IRawElementProviderSimple_Impl for ElementProvider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    #[allow(non_upper_case_globals)]
    fn GetPatternProvider(&self, pattern: PATTERNID) -> Result<IUnknown> {
        self.read()?;
        Ok(match (self.element.kind(), pattern) {
            (Kind::Button, UIA_InvokePatternId) => {
                let provider: IInvokeProvider = self.to_interface();
                provider.into()
            }
            (Kind::Calendar, UIA_GridPatternId) => {
                let provider: IGridProvider = self.to_interface();
                provider.into()
            }
            (Kind::Calendar, UIA_TablePatternId) => {
                let provider: ITableProvider = self.to_interface();
                provider.into()
            }
            (Kind::Calendar, UIA_SelectionPatternId) => {
                let provider: ISelectionProvider = self.to_interface();
                provider.into()
            }
            (Kind::DataItem, UIA_GridItemPatternId) => {
                let provider: IGridItemProvider = self.to_interface();
                provider.into()
            }
            (Kind::DataItem, UIA_TableItemPatternId) => {
                let provider: ITableItemProvider = self.to_interface();
                provider.into()
            }
            (Kind::DataItem, UIA_SelectionItemPatternId) => {
                let provider: ISelectionItemProvider = self.to_interface();
                provider.into()
            }
            _ => return none(),
        })
    }

    fn GetPropertyValue(&self, id: PROPERTYID) -> Result<VARIANT> {
        property(&self.shared, self.element, id)
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        self.read()?;
        none()
    }
}

impl IRawElementProviderFragment_Impl for ElementProvider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        navigate(&self.shared, self.element, direction)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.read()?;
        int_array(&runtime_id(self.element))
    }
    fn get_BoundingRectangle(&self) -> Result<UiaRect> {
        bounding_rectangle(&self.shared, self.element)
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        self.read()?;
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> HRESULT {
        done(set_focus(&self.shared, self.element))
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.read()?;
        simple(&self.shared, Element::Root).cast()
    }
}

impl IInvokeProvider_Impl for ElementProvider_Impl {
    fn Invoke(&self) -> HRESULT {
        done(self.read().and_then(|_| {
            if self.element.kind() != Kind::Button {
                return Err(failure(UIA_E_INVALIDOPERATION));
            }
            self.shared.post(Action::Invoke(self.element))
        }))
    }
}

impl IGridProvider_Impl for ElementProvider_Impl {
    fn GetItem(&self, row: i32, column: i32) -> Result<IRawElementProviderSimple> {
        let (snapshot, place) = self.grid()?;
        let day = usize::try_from(row)
            .ok()
            .zip(usize::try_from(column).ok())
            .filter(|(row, _)| *row < rows(&snapshot.state, place))
            .and_then(|(row, column)| {
                snapshot
                    .state
                    .grid_at(place)?
                    .weeks()
                    .get(row)?
                    .days
                    .get(column)
                    .copied()
            })
            .ok_or_else(|| failure(E_INVALIDARG))?;
        // A blank cell beside its month holds nothing.
        if !snapshot.state.shows(&day) {
            return none();
        }
        Ok(simple(&self.shared, Element::Day(day.date)))
    }
    fn RowCount(&self) -> Result<i32> {
        let (snapshot, place) = self.grid()?;
        Ok(rows(&snapshot.state, place) as i32)
    }
    fn ColumnCount(&self) -> Result<i32> {
        self.grid()?;
        Ok(DAYS_PER_WEEK as i32)
    }
}

impl ITableProvider_Impl for ElementProvider_Impl {
    fn GetRowHeaders(&self) -> Result<*mut SAFEARRAY> {
        let (snapshot, place) = self.grid()?;
        // None while the week numbers are hidden.
        let weeks: Vec<_> = (0..rows(&snapshot.state, place))
            .filter_map(|row| row_start(&snapshot.state, place, row))
            .map(Element::WeekHeader)
            .filter(|header| header.exists(&snapshot))
            .collect();
        provider_array(&self.shared, &weeks)
    }
    fn GetColumnHeaders(&self) -> Result<*mut SAFEARRAY> {
        self.grid()?;
        let Element::Grid(key) = self.element else {
            return Err(failure(UIA_E_INVALIDOPERATION));
        };
        let days: Vec<_> = (0..DAYS_PER_WEEK as u8)
            .map(|col| Element::ColumnHeader(key, col))
            .collect();
        provider_array(&self.shared, &days)
    }
    fn RowOrColumnMajor(&self) -> Result<RowOrColumnMajor> {
        self.grid()?;
        Ok(RowOrColumnMajor_RowMajor)
    }
}

impl ISelectionProvider_Impl for ElementProvider_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let selected = self.selection()?.map(Element::Day);
        provider_array(&self.shared, selected.as_slice())
    }
    fn CanSelectMultiple(&self) -> Result<windows_core::BOOL> {
        self.grid()?;
        Ok(false.into())
    }
    fn IsSelectionRequired(&self) -> Result<windows_core::BOOL> {
        // Of three grids, only the one with the selected day has a selection.
        Ok(self.selection()?.is_some().into())
    }
}

impl IGridItemProvider_Impl for ElementProvider_Impl {
    fn Row(&self) -> Result<i32> {
        Ok(self.day()?.2 as i32)
    }
    fn Column(&self) -> Result<i32> {
        Ok(self.day()?.3 as i32)
    }
    fn RowSpan(&self) -> Result<i32> {
        self.day()?;
        Ok(1)
    }
    fn ColumnSpan(&self) -> Result<i32> {
        self.day()?;
        Ok(1)
    }
    fn ContainingGrid(&self) -> Result<IRawElementProviderSimple> {
        let (snapshot, date, ..) = self.day()?;
        Ok(simple(&self.shared, Element::grid_of(&snapshot, date)))
    }
}

impl ITableItemProvider_Impl for ElementProvider_Impl {
    fn GetRowHeaderItems(&self) -> Result<*mut SAFEARRAY> {
        let (snapshot, date, row, _) = self.day()?;
        let place = super::tree::cell(&snapshot.state, date).map(|cell| cell.0);
        let first = place
            .and_then(|place| row_start(&snapshot.state, place, row))
            .ok_or_else(|| failure(UIA_E_ELEMENTNOTAVAILABLE))?;
        let header = Some(Element::WeekHeader(first)).filter(|header| header.exists(&snapshot));
        provider_array(&self.shared, header.as_slice())
    }
    fn GetColumnHeaderItems(&self) -> Result<*mut SAFEARRAY> {
        let (snapshot, date, _, col) = self.day()?;
        let Element::Grid(key) = Element::grid_of(&snapshot, date) else {
            return Err(failure(UIA_E_ELEMENTNOTAVAILABLE));
        };
        provider_array(&self.shared, &[Element::ColumnHeader(key, col as u8)])
    }
}

impl ISelectionItemProvider_Impl for ElementProvider_Impl {
    fn Select(&self) -> HRESULT {
        done(self.day().and_then(|(snapshot, date, ..)| {
            if !self.element.is_enabled(&snapshot) {
                return Err(failure(UIA_E_ELEMENTNOTENABLED));
            }
            self.shared.post(Action::Select(date))
        }))
    }
    // Exactly one day is selected, so these succeed only when nothing changes.
    fn AddToSelection(&self) -> HRESULT {
        done(self.day().and_then(|(snapshot, date, ..)| {
            if snapshot.state.selected() == date {
                Ok(())
            } else {
                Err(failure(UIA_E_INVALIDOPERATION))
            }
        }))
    }
    fn RemoveFromSelection(&self) -> HRESULT {
        done(self.day().and_then(|(snapshot, date, ..)| {
            if snapshot.state.selected() == date {
                Err(failure(UIA_E_INVALIDOPERATION))
            } else {
                Ok(())
            }
        }))
    }
    fn IsSelected(&self) -> Result<windows_core::BOOL> {
        let (snapshot, date, ..) = self.day()?;
        Ok((snapshot.state.selected() == date).into())
    }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        let (snapshot, date, ..) = self.day()?;
        Ok(simple(&self.shared, Element::grid_of(&snapshot, date)))
    }
}

/// The pop-up's accessibility object. Created and dropped on the UI thread, and
/// only once a UI Automation client asks or listens.
pub(super) struct CalendarAccessible {
    shared: Arc<Shared>,
    root: IRawElementProviderSimple,
}
impl CalendarAccessible {
    pub(super) fn new(window: HWND, snapshot: Snapshot) -> Self {
        let shared = Arc::new(Shared {
            window: window as usize as u64,
            alive: AtomicBool::new(true),
            snapshot: Mutex::new(snapshot),
        });
        let root = simple(&shared, Element::Root);
        Self { shared, root }
    }

    /// The provider to answer `WM_GETOBJECT` with.
    pub(super) fn root(&self) -> &IRawElementProviderSimple {
        &self.root
    }

    pub(super) fn set(&self, snapshot: Snapshot) {
        *self
            .shared
            .snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = snapshot;
    }

    /// Tell clients what changed. Call after [`Self::set`], from the UI thread.
    pub(super) fn raise(&self, notice: Notice) {
        let at = |element| simple(&self.shared, element);
        // A failure to raise leaves nothing to recover.
        // SAFETY: in-process providers; no lock is held while raising.
        let _ = unsafe {
            match notice {
                Notice::GridRebuilt(grid) => UiaRaiseStructureChangedEvent(
                    &at(grid),
                    StructureChangeType_ChildrenInvalidated,
                    &mut runtime_id(grid),
                ),
                Notice::PartsChanged => UiaRaiseStructureChangedEvent(
                    &at(Element::Root),
                    StructureChangeType_ChildrenInvalidated,
                    &mut runtime_id(Element::Root),
                ),
                Notice::Focused(element) => {
                    UiaRaiseAutomationEvent(&at(element), UIA_AutomationFocusChangedEventId)
                }
                Notice::Selected(element) => {
                    UiaRaiseAutomationEvent(&at(element), UIA_SelectionItem_ElementSelectedEventId)
                }
                Notice::MonthAnnounced(title) => {
                    UiaRaiseAutomationEvent(&at(title), UIA_LiveRegionChangedEventId)
                }
                Notice::CopyAnnounced => {
                    UiaRaiseAutomationEvent(&at(Element::CopyStatus), UIA_LiveRegionChangedEventId)
                }
            }
        };
    }

    /// A client's Invoke was carried out.
    pub(super) fn raise_invoked(&self, element: Element) {
        // SAFETY: as in `raise`.
        let _ = unsafe {
            UiaRaiseAutomationEvent(&simple(&self.shared, element), UIA_Invoke_InvokedEventId)
        };
    }

    /// Let UI Automation drop its references and make every element
    /// unavailable. Idempotent; UI thread, before the window is destroyed.
    pub(super) fn disconnect(&self) {
        if self.shared.alive.load(Ordering::Acquire) {
            // SAFETY: the documented release for a window's providers, followed
            // by disconnecting the root that was handed out. UI Automation may
            // still ask the provider who it is while doing so.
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
impl Drop for CalendarAccessible {
    fn drop(&mut self) {
        self.disconnect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::{CalendarLayout, DayLine, Focus};
    use clock_core::{CompiledFormat, calendar::CalendarState};
    use time::{Date, Month};

    fn d(year: i32, month: u8, day: u8) -> Date {
        Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap()
    }

    fn snapshot(today: Date) -> Snapshot {
        Snapshot {
            state: CalendarState::new(today),
            day: DayLine::new(&CompiledFormat::parse("%g%V.%u").unwrap(), today),
            focus: Focus::Grid,
            active: true,
            origin: (-1000, 40),
            layout: CalendarLayout::for_dpi(96),
        }
    }

    fn accessible(window: HWND) -> CalendarAccessible {
        CalendarAccessible::new(window, snapshot(d(2026, 12, 27)))
    }

    fn name(provider: &impl Interface) -> Result<String> {
        let provider: IRawElementProviderSimple = provider.cast()?;
        // SAFETY: an in-process provider; the BSTR is read and then freed, once.
        unsafe {
            let mut value = provider.GetPropertyValue(UIA_NamePropertyId)?;
            let inner = &mut value.Anonymous.Anonymous;
            assert_eq!(i32::from(inner.vt), VT_BSTR);
            let text = String::from_utf16_lossy(&inner.Anonymous.bstrVal);
            std::mem::ManuallyDrop::drop(&mut inner.Anonymous.bstrVal);
            Ok(text)
        }
    }

    fn step(
        from: &IRawElementProviderFragment,
        direction: NavigateDirection,
    ) -> Option<IRawElementProviderFragment> {
        // SAFETY: an in-process provider.
        unsafe { from.Navigate(direction) }.ok()
    }

    fn children(of: &IRawElementProviderFragment) -> Vec<IRawElementProviderFragment> {
        std::iter::successors(step(of, NavigateDirection_FirstChild), |child| {
            step(child, NavigateDirection_NextSibling)
        })
        .collect()
    }

    fn root(accessible: &CalendarAccessible) -> IRawElementProviderFragment {
        accessible.root().cast().unwrap()
    }

    fn pattern<T: Interface>(of: &IRawElementProviderFragment, id: PATTERNID) -> Result<T> {
        let provider: IRawElementProviderSimple = of.cast()?;
        // SAFETY: an in-process provider.
        unsafe { provider.GetPatternProvider(id) }?.cast()
    }

    /// The providers of a `SAFEARRAY` the caller owns.
    fn members(array: *mut SAFEARRAY) -> Vec<IRawElementProviderSimple> {
        // SAFETY: a one-dimensional array of interface pointers; each read adds
        // the reference that `from_raw` takes over.
        unsafe {
            let mut last = -1;
            SafeArrayGetUBound(array, 1, &mut last).ok().unwrap();
            let items = (0..=last)
                .map(|mut index| {
                    let mut raw = std::ptr::null_mut::<core::ffi::c_void>();
                    SafeArrayGetElement(array, &mut index, std::ptr::from_mut(&mut raw).cast())
                        .ok()
                        .unwrap();
                    IUnknown::from_raw(raw).cast().unwrap()
                })
                .collect();
            SafeArrayDestroy(array).ok().unwrap();
            items
        }
    }

    fn names(array: *mut SAFEARRAY) -> Vec<String> {
        members(array)
            .iter()
            .map(|item| name(item).unwrap())
            .collect()
    }

    #[test]
    fn the_tree_is_a_named_grid_with_headers_42_days_and_one_selection() {
        let accessible = accessible(std::ptr::null_mut());
        let root = root(&accessible);
        assert_eq!(name(&root).unwrap(), "Calendar");
        let top = children(&root);
        assert_eq!(
            top.iter().map(|c| name(c).unwrap()).collect::<Vec<_>>(),
            [
                "December 2026",
                "Previous month",
                "Next month",
                "December 2026",
                "Today",
                "2652.7",
                "Copy",
                ""
            ]
        );
        assert!(pattern::<IInvokeProvider>(&top[6], UIA_InvokePatternId).is_ok());
        assert!(pattern::<IInvokeProvider>(&top[5], UIA_InvokePatternId).is_err());
        let grid = &top[3];
        assert_eq!(children(grid).len(), 7 + 6 * 8);

        let table: ITableProvider = pattern(grid, UIA_TablePatternId).unwrap();
        let cells: IGridProvider = pattern(grid, UIA_GridPatternId).unwrap();
        let selection: ISelectionProvider = pattern(grid, UIA_SelectionPatternId).unwrap();
        // SAFETY: in-process providers.
        unsafe {
            assert_eq!(cells.RowCount().unwrap(), 6);
            assert_eq!(cells.ColumnCount().unwrap(), 7);
            assert!(cells.GetItem(6, 0).is_err() && cells.GetItem(0, -1).is_err());
            assert_eq!(
                names(table.GetColumnHeaders().unwrap()),
                [
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday",
                    "Sunday"
                ]
            );
            assert_eq!(
                names(table.GetRowHeaders().unwrap()),
                [
                    "Week 49", "Week 50", "Week 51", "Week 52", "Week 53", "Week 1"
                ]
            );
            assert_eq!(
                names(selection.GetSelection().unwrap()),
                ["Sunday 27 December 2026, week 52, today"]
            );
            assert!(!selection.CanSelectMultiple().unwrap().as_bool());
            assert!(selection.IsSelectionRequired().unwrap().as_bool());

            let mut selected = 0;
            for row in 0..6 {
                for column in 0..7 {
                    let day = cells.GetItem(row, column).unwrap();
                    let day: IRawElementProviderFragment = day.cast().unwrap();
                    let item: IGridItemProvider = pattern(&day, UIA_GridItemPatternId).unwrap();
                    assert_eq!((item.Row().unwrap(), item.Column().unwrap()), (row, column));
                    assert_eq!(
                        (item.RowSpan().unwrap(), item.ColumnSpan().unwrap()),
                        (1, 1)
                    );
                    assert_eq!(
                        name(&item.ContainingGrid().unwrap()).unwrap(),
                        "December 2026"
                    );
                    let choice: ISelectionItemProvider =
                        pattern(&day, UIA_SelectionItemPatternId).unwrap();
                    selected += i32::from(choice.IsSelected().unwrap().as_bool());
                }
            }
            assert_eq!(selected, 1);

            let first: IRawElementProviderFragment = cells.GetItem(0, 0).unwrap().cast().unwrap();
            assert_eq!(name(&first).unwrap(), "Monday 30 November 2026, week 49");
            let headers: ITableItemProvider = pattern(&first, UIA_TableItemPatternId).unwrap();
            assert_eq!(names(headers.GetRowHeaderItems().unwrap()), ["Week 49"]);
            assert_eq!(names(headers.GetColumnHeaderItems().unwrap()), ["Monday"]);
            assert!(pattern::<IInvokeProvider>(&first, UIA_InvokePatternId).is_err());

            // Screen coordinates, and back again.
            let at = first.get_BoundingRectangle().unwrap();
            let cell = snapshot(d(2026, 12, 27)).layout.day_cells[0][0];
            assert_eq!(
                (at.left, at.top),
                (f64::from(cell.left - 1000), f64::from(cell.top + 40))
            );
            let points: IRawElementProviderFragmentRoot = root.cast().unwrap();
            let hit = points
                .ElementProviderFromPoint(at.left + 1.0, at.top + 1.0)
                .unwrap();
            assert_eq!(name(&hit).unwrap(), "Monday 30 November 2026, week 49");
        }
    }

    #[test]
    fn hidden_week_numbers_leave_no_row_headers_and_a_held_one_is_gone() {
        let accessible = accessible(std::ptr::null_mut());
        let grid = children(&root(&accessible)).swap_remove(3);
        let header = children(&grid).swap_remove(7);
        assert_eq!(name(&header).unwrap(), "Week 49");

        let mut hidden = snapshot(d(2026, 12, 27));
        hidden.layout = CalendarLayout::new(
            96,
            clock_core::CalendarOptions {
                hide_week_numbers: true,
                ..Default::default()
            },
        );
        accessible.set(hidden);
        assert_eq!(
            name(&header).err().map(|error| error.code()),
            Some(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
        );
        assert_eq!(children(&grid).len(), 7 + 6 * 7);

        let table: ITableProvider = pattern(&grid, UIA_TablePatternId).unwrap();
        let cells: IGridProvider = pattern(&grid, UIA_GridPatternId).unwrap();
        // SAFETY: in-process providers.
        unsafe {
            assert!(names(table.GetRowHeaders().unwrap()).is_empty());
            assert_eq!(names(table.GetColumnHeaders().unwrap()).len(), 7);
            assert_eq!(cells.ColumnCount().unwrap(), 7);
            let first: IRawElementProviderFragment = cells.GetItem(0, 0).unwrap().cast().unwrap();
            assert_eq!(name(&first).unwrap(), "Monday 30 November 2026");
            let headers: ITableItemProvider = pattern(&first, UIA_TableItemPatternId).unwrap();
            assert!(names(headers.GetRowHeaderItems().unwrap()).is_empty());
            assert_eq!(names(headers.GetColumnHeaderItems().unwrap()), ["Monday"]);
        }
    }

    #[test]
    fn three_months_are_three_grids_with_blank_cells_and_one_selection() {
        let accessible = accessible(std::ptr::null_mut());
        let mut wide = snapshot(d(2026, 12, 27));
        wide.layout = CalendarLayout::new(
            96,
            clock_core::CalendarOptions {
                view: clock_core::CalendarView::SideBySide,
                ..Default::default()
            },
        );
        wide.state.set_view(clock_core::CalendarView::SideBySide);
        accessible.set(wide.clone());
        let root = root(&accessible);
        let top = children(&root);
        assert_eq!(
            top.iter().map(|c| name(c).unwrap()).collect::<Vec<_>>(),
            [
                "November 2026",
                "December 2026",
                "January 2027",
                "Previous month",
                "Next month",
                "November 2026",
                "December 2026",
                "January 2027",
                "Today",
                "2652.7",
                "Copy",
                ""
            ]
        );
        let (november, december) = (&top[5], &top[6]);
        let cells: IGridProvider = pattern(november, UIA_GridPatternId).unwrap();
        let table: ITableProvider = pattern(november, UIA_TablePatternId).unwrap();
        let empty: ISelectionProvider = pattern(november, UIA_SelectionPatternId).unwrap();
        let chosen: ISelectionProvider = pattern(december, UIA_SelectionPatternId).unwrap();
        // SAFETY: in-process providers.
        unsafe {
            // November 2026 starts on a Sunday and ends on a Monday.
            assert_eq!(cells.RowCount().unwrap(), 6);
            // Before the 1st there is nothing.
            assert!(cells.GetItem(0, 0).is_err());
            let first: IRawElementProviderFragment = cells.GetItem(0, 6).unwrap().cast().unwrap();
            assert_eq!(name(&first).unwrap(), "Sunday 1 November 2026, week 44");
            let item: ITableItemProvider = pattern(&first, UIA_TableItemPatternId).unwrap();
            assert_eq!(names(item.GetRowHeaderItems().unwrap()), ["Week 44"]);
            assert_eq!(names(item.GetColumnHeaderItems().unwrap()), ["Sunday"]);
            let holder: IGridItemProvider = pattern(&first, UIA_GridItemPatternId).unwrap();
            assert_eq!(
                name(&holder.ContainingGrid().unwrap()).unwrap(),
                "November 2026"
            );
            assert_eq!(names(table.GetRowHeaders().unwrap()).len(), 6);
            assert!(names(empty.GetSelection().unwrap()).is_empty());
            assert!(!empty.IsSelectionRequired().unwrap().as_bool());
            assert_eq!(
                names(chosen.GetSelection().unwrap()),
                ["Sunday 27 December 2026, week 52, today"]
            );
        }
        // The months move along: November is gone, December is the same grid.
        let gone = HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32);
        wide.state.select(d(2027, 2, 1));
        accessible.set(wide.clone());
        assert_eq!(name(november).err().map(|error| error.code()), Some(gone));
        assert_eq!(name(december).unwrap(), "December 2026");
        // One month again: none of the three is left.
        wide.state.set_view(clock_core::CalendarView::Month);
        accessible.set(wide);
        assert_eq!(name(december).err().map(|error| error.code()), Some(gone));
    }

    #[test]
    fn focus_is_the_selected_day_or_the_focused_button() {
        let accessible = accessible(std::ptr::null_mut());
        let points: IRawElementProviderFragmentRoot = accessible.root().cast().unwrap();
        // SAFETY: an in-process provider.
        let focus = || unsafe { points.GetFocus() }.ok().map(|f| name(&f).unwrap());
        assert_eq!(
            focus().as_deref(),
            Some("Sunday 27 December 2026, week 52, today")
        );
        let mut next = snapshot(d(2026, 12, 27));
        next.focus = Focus::NextMonth;
        accessible.set(next.clone());
        assert_eq!(focus().as_deref(), Some("Next month"));
        next.focus = Focus::Copy;
        accessible.set(next.clone());
        assert_eq!(focus().as_deref(), Some("Copy"));
        next.active = false;
        accessible.set(next);
        assert_eq!(focus(), None);
    }

    #[test]
    fn invoke_select_and_set_focus_are_posted_to_the_window() {
        // SAFETY: a hidden window of this thread, destroyed at the end.
        let window = unsafe {
            CreateWindowExW(
                0,
                windows_core::w!("STATIC"),
                windows_core::w!("calendar provider test"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
        };
        assert!(!window.is_null());
        let accessible = accessible(window);
        let top = children(&root(&accessible));
        let day = children(&top[3])
            .into_iter()
            .find(|c| name(c).unwrap() == "Wednesday 9 December 2026, week 50")
            .unwrap();
        let invoke: IInvokeProvider = pattern(&top[2], UIA_InvokePatternId).unwrap();
        let choice: ISelectionItemProvider = pattern(&day, UIA_SelectionItemPatternId).unwrap();
        // SAFETY: in-process providers.
        unsafe {
            invoke.Invoke().ok().unwrap();
            choice.Select().ok().unwrap();
            top[4].SetFocus().ok().unwrap();
            assert_eq!(
                choice.AddToSelection(),
                HRESULT(UIA_E_INVALIDOPERATION as i32)
            );
        }
        let mut posted = Vec::new();
        let mut message = MSG::default();
        // SAFETY: drains this thread's messages for the test window.
        unsafe {
            while PeekMessageW(&mut message, Some(window), 0, 0, PM_REMOVE as u32).as_bool() {
                if message.message == WM_POPUP_AUTOMATION {
                    posted.push(Action::decode(message.wParam, message.lParam).unwrap());
                }
            }
            let _ = DestroyWindow(window);
        }
        assert_eq!(
            posted,
            [
                Action::Invoke(Element::NextMonth),
                Action::Select(d(2026, 12, 9)),
                Action::Focus(Element::Today),
            ]
        );
    }

    #[test]
    fn a_closed_pop_up_and_a_vanished_day_report_the_element_unavailable() {
        let accessible = accessible(std::ptr::null_mut());
        let root = root(&accessible);
        let top = children(&root);
        let grid = top[3].clone();
        let cells: IGridProvider = pattern(&grid, UIA_GridPatternId).unwrap();
        // SAFETY: an in-process provider.
        let day: IRawElementProviderFragment =
            unsafe { cells.GetItem(0, 0) }.unwrap().cast().unwrap();
        let choice: ISelectionItemProvider = pattern(&day, UIA_SelectionItemPatternId).unwrap();
        let invoke: IInvokeProvider = pattern(&top[2], UIA_InvokePatternId).unwrap();
        let gone = HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32);
        let code = |result: Result<String>| result.err().map(|error| error.code());

        // Another month: the old days left the grid, the grid did not.
        accessible.set(snapshot(d(2027, 3, 1)));
        assert_eq!(code(name(&day)), Some(gone));
        // SAFETY: in-process providers.
        assert_eq!(unsafe { choice.Select() }, gone);
        assert_eq!(name(&grid).unwrap(), "March 2027");

        accessible.disconnect();
        accessible.disconnect(); // idempotent
        for element in [&root, &grid, &top[2]] {
            assert_eq!(code(name(element)), Some(gone));
        }
        // SAFETY: in-process providers.
        unsafe {
            assert_eq!(invoke.Invoke(), gone);
            assert_eq!(grid.SetFocus(), gone);
            assert_eq!(cells.RowCount().err().map(|e| e.code()), Some(gone));
            assert_eq!(
                grid.Navigate(NavigateDirection_FirstChild)
                    .err()
                    .map(|e| e.code()),
                Some(gone)
            );
        }
    }

    #[test]
    fn the_tall_views_serve_their_grids_and_months() {
        use clock_core::{CalendarOptions, CalendarView};
        let accessible = accessible(std::ptr::null_mut());
        let tall = |view| {
            let mut tall = snapshot(d(2026, 12, 27));
            tall.layout = CalendarLayout::new(
                96,
                CalendarOptions {
                    view,
                    ..Default::default()
                },
            );
            tall.state.set_view(view);
            tall
        };
        accessible.set(tall(CalendarView::Continuous));
        let fragments = children(&root(&accessible));
        let grid = &fragments[3];
        let cells: IGridProvider = pattern(grid, UIA_GridPatternId).unwrap();
        let table: ITableProvider = pattern(grid, UIA_TablePatternId).unwrap();
        let month = children(grid).swap_remove(7);
        assert_eq!(name(&month).unwrap(), "November 2026");
        assert!(pattern::<IGridItemProvider>(&month, UIA_GridItemPatternId).is_err());
        // SAFETY: in-process providers.
        unsafe {
            assert_eq!(cells.RowCount().unwrap(), 10);
            assert_eq!(names(table.GetRowHeaders().unwrap()).len(), 10);
            let day: IRawElementProviderFragment = cells.GetItem(9, 6).unwrap().cast().unwrap();
            assert_eq!(name(&day).unwrap(), "Sunday 24 January 2027, week 3");
        }

        accessible.set(tall(CalendarView::Stacked));
        let gone = HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32);
        assert_eq!(name(&month).err().map(|error| error.code()), Some(gone));
        assert_eq!(name(grid).err().map(|error| error.code()), Some(gone));
        let fragments = children(&root(&accessible));
        let november = &fragments[3];
        let cells: IGridProvider = pattern(november, UIA_GridPatternId).unwrap();
        // SAFETY: in-process providers.
        unsafe {
            assert_eq!(cells.RowCount().unwrap(), 3);
            assert!(cells.GetItem(3, 0).is_err());
            assert!(cells.GetItem(2, 1).is_err(), "1 December is December's");
            let day: IRawElementProviderFragment = cells.GetItem(2, 0).unwrap().cast().unwrap();
            assert_eq!(name(&day).unwrap(), "Monday 30 November 2026, week 49");
            let item: IGridItemProvider = pattern(&day, UIA_GridItemPatternId).unwrap();
            assert_eq!((item.Row().unwrap(), item.Column().unwrap()), (2, 0));
            let headers: ITableItemProvider = pattern(&day, UIA_TableItemPatternId).unwrap();
            assert_eq!(names(headers.GetRowHeaderItems().unwrap()), ["Week 49"]);
            assert_eq!(names(headers.GetColumnHeaderItems().unwrap()), ["Monday"]);
        }
    }
}
