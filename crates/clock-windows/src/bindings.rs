//! Win32 bindings. `generated.rs` comes from `clock-bindgen` (run `cargo run -p clock-bindgen`
//! after editing `bindings.txt`); this file only adds what the default metadata lacks.

#[allow(
    non_snake_case,
    non_upper_case_globals,
    non_camel_case_types,
    dead_code,
    clippy::all
)]
#[rustfmt::skip]
mod generated;

pub use generated::*;

// The default metadata has no `UIAutomationCore.dll` exports or UIA id constants
// (UIAutomationClient.h/UIAutomationCoreApi.h), and no KnownFolders.h GUIDs.

pub const UIA_E_ELEMENTNOTENABLED: u32 = 0x8004_0200;
pub const UIA_E_ELEMENTNOTAVAILABLE: u32 = 0x8004_0201;
pub const UIA_E_INVALIDOPERATION: u32 = 0x8013_1509;
pub const UiaRootObjectId: i32 = -25;
pub const UiaAppendRuntimeId: i32 = 3;

pub const UIA_InvokePatternId: PATTERNID = 10000;
pub const UIA_SelectionPatternId: PATTERNID = 10001;
pub const UIA_ValuePatternId: PATTERNID = 10002;
pub const UIA_GridPatternId: PATTERNID = 10006;
pub const UIA_GridItemPatternId: PATTERNID = 10007;
pub const UIA_SelectionItemPatternId: PATTERNID = 10010;
pub const UIA_TablePatternId: PATTERNID = 10012;
pub const UIA_TableItemPatternId: PATTERNID = 10013;
pub const UIA_TogglePatternId: PATTERNID = 10015;

pub const UIA_BoundingRectanglePropertyId: PROPERTYID = 30001;
pub const UIA_ProcessIdPropertyId: PROPERTYID = 30002;
pub const UIA_ControlTypePropertyId: PROPERTYID = 30003;
pub const UIA_NamePropertyId: PROPERTYID = 30005;
pub const UIA_HasKeyboardFocusPropertyId: PROPERTYID = 30008;
pub const UIA_IsKeyboardFocusablePropertyId: PROPERTYID = 30009;
pub const UIA_IsEnabledPropertyId: PROPERTYID = 30010;
pub const UIA_AutomationIdPropertyId: PROPERTYID = 30011;
pub const UIA_ClassNamePropertyId: PROPERTYID = 30012;
pub const UIA_HelpTextPropertyId: PROPERTYID = 30013;
pub const UIA_IsControlElementPropertyId: PROPERTYID = 30016;
pub const UIA_IsContentElementPropertyId: PROPERTYID = 30017;
pub const UIA_IsOffscreenPropertyId: PROPERTYID = 30022;
pub const UIA_FrameworkIdPropertyId: PROPERTYID = 30024;
pub const UIA_LiveSettingPropertyId: PROPERTYID = 30135;

pub const UIA_ButtonControlTypeId: CONTROLTYPEID = 50000;
pub const UIA_CalendarControlTypeId: CONTROLTYPEID = 50001;
pub const UIA_TextControlTypeId: CONTROLTYPEID = 50020;
pub const UIA_DataItemControlTypeId: CONTROLTYPEID = 50029;
pub const UIA_PaneControlTypeId: CONTROLTYPEID = 50033;
pub const UIA_HeaderItemControlTypeId: CONTROLTYPEID = 50035;

/// `LiveSetting` value for a polite live region.
pub const LIVE_SETTING_POLITE: i32 = 1;

pub const UIA_AutomationFocusChangedEventId: i32 = 20005;
pub const UIA_Invoke_InvokedEventId: i32 = 20009;
pub const UIA_SelectionItem_ElementSelectedEventId: i32 = 20012;
pub const UIA_LiveRegionChangedEventId: i32 = 20024;

pub const FOLDERID_LocalAppData: windows_core::GUID =
    windows_core::GUID::from_u128(0xf1b32785_6fba_4fcf_9d55_7b8e7f157091);

#[inline]
pub unsafe fn UiaHostProviderFromHwnd(
    hwnd: HWND,
) -> windows_core::Result<IRawElementProviderSimple> {
    windows_core::link!("uiautomationcore.dll" "system" fn UiaHostProviderFromHwnd(hwnd: HWND, ppprovider: *mut *mut core::ffi::c_void) -> windows_core::HRESULT);
    unsafe {
        let mut result = core::ptr::null_mut();
        UiaHostProviderFromHwnd(hwnd, &mut result)
            .map(|| <IRawElementProviderSimple as windows_core::Interface>::from_raw(result))
    }
}

#[inline]
pub unsafe fn UiaReturnRawElementProvider<P3>(
    hwnd: HWND,
    wparam: WPARAM,
    lparam: LPARAM,
    el: P3,
) -> LRESULT
where
    P3: windows_core::Param<IRawElementProviderSimple>,
{
    windows_core::link!("uiautomationcore.dll" "system" fn UiaReturnRawElementProvider(hwnd: HWND, wparam: WPARAM, lparam: LPARAM, el: *mut core::ffi::c_void) -> LRESULT);
    unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, el.param().abi()) }
}

#[inline]
pub unsafe fn UiaDisconnectProvider<P0>(pprovider: P0) -> windows_core::Result<()>
where
    P0: windows_core::Param<IRawElementProviderSimple>,
{
    windows_core::link!("uiautomationcore.dll" "system" fn UiaDisconnectProvider(pprovider: *mut core::ffi::c_void) -> windows_core::HRESULT);
    unsafe { UiaDisconnectProvider(pprovider.param().abi()).ok() }
}

#[inline]
pub unsafe fn UiaClientsAreListening() -> bool {
    windows_core::link!("uiautomationcore.dll" "system" fn UiaClientsAreListening() -> windows_core::BOOL);
    unsafe { UiaClientsAreListening().as_bool() }
}

#[inline]
pub unsafe fn UiaRaiseAutomationEvent<P0>(provider: P0, event: i32) -> windows_core::Result<()>
where
    P0: windows_core::Param<IRawElementProviderSimple>,
{
    windows_core::link!("uiautomationcore.dll" "system" fn UiaRaiseAutomationEvent(provider: *mut core::ffi::c_void, id: i32) -> windows_core::HRESULT);
    unsafe { UiaRaiseAutomationEvent(provider.param().abi(), event).ok() }
}

/// Takes over `old` and `new`: a string in either is freed once UI Automation
/// has its own copy.
#[inline]
pub unsafe fn UiaRaiseAutomationPropertyChangedEvent<P0>(
    provider: P0,
    property: PROPERTYID,
    mut old: VARIANT,
    mut new: VARIANT,
) -> windows_core::Result<()>
where
    P0: windows_core::Param<IRawElementProviderSimple>,
{
    windows_core::link!("uiautomationcore.dll" "system" fn UiaRaiseAutomationPropertyChangedEvent(provider: *mut core::ffi::c_void, id: PROPERTYID, old: VARIANT, new: VARIANT) -> windows_core::HRESULT);
    // SAFETY: the VARIANTs are passed bit for bit; each string is dropped once,
    // here, after the call.
    unsafe {
        let result = UiaRaiseAutomationPropertyChangedEvent(
            provider.param().abi(),
            property,
            std::ptr::read(&old),
            std::ptr::read(&new),
        )
        .ok();
        for value in [&mut old, &mut new] {
            let inner = &mut value.Anonymous.Anonymous;
            if i32::from(inner.vt) == VT_BSTR {
                core::mem::ManuallyDrop::drop(&mut inner.Anonymous.bstrVal);
            }
        }
        result
    }
}

#[inline]
pub unsafe fn UiaRaiseStructureChangedEvent<P0>(
    provider: P0,
    change: StructureChangeType,
    runtime_id: &mut [i32],
) -> windows_core::Result<()>
where
    P0: windows_core::Param<IRawElementProviderSimple>,
{
    windows_core::link!("uiautomationcore.dll" "system" fn UiaRaiseStructureChangedEvent(provider: *mut core::ffi::c_void, change: StructureChangeType, runtimeid: *mut i32, length: i32) -> windows_core::HRESULT);
    unsafe {
        UiaRaiseStructureChangedEvent(
            provider.param().abi(),
            change,
            runtime_id.as_mut_ptr(),
            runtime_id.len() as i32,
        )
        .ok()
    }
}

/// Handle-returning APIs that report failure as null (or `INVALID_HANDLE_VALUE`) and set the
/// thread's last error. The bindings return the raw handle; `.ok()` restores the
/// `Result` the call sites used to get from the `windows` crate.
pub trait CheckHandle: Copy {
    fn is_invalid(&self) -> bool;

    fn ok(self) -> windows_core::Result<Self> {
        if self.is_invalid() {
            Err(windows_core::Error::from_thread())
        } else {
            Ok(self)
        }
    }
    /// For callers that only need to know whether a handle came back.
    fn valid(self) -> Option<Self> {
        (!self.is_invalid()).then_some(self)
    }
}

macro_rules! null_handles {
    ($($handle:ty),*) => {$(
        impl CheckHandle for $handle {
            fn is_invalid(&self) -> bool {
                self.is_null()
            }
        }
    )*};
}

null_handles!(HWND, HINSTANCE, HMENU, HICON, HWINEVENTHOOK, HMONITOR);

impl CheckHandle for HANDLE {
    fn is_invalid(&self) -> bool {
        self.is_null() || *self as isize == -1
    }
}

/// Registry calls return the Win32 error code directly rather than setting it.
pub trait CheckStatus {
    fn ok(self) -> windows_core::Result<()>;
}

impl CheckStatus for LSTATUS {
    fn ok(self) -> windows_core::Result<()> {
        windows_core::WIN32_ERROR(self as u32).ok()
    }
}
