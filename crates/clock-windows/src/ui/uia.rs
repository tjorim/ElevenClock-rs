//! What the app's UI Automation providers share.
use crate::bindings::*;
use windows_core::{Error, HRESULT, Interface, Result};

const E_OUTOFMEMORY: u32 = 0x8007_000E;

pub(crate) fn failure(code: u32) -> Error {
    Error::from_hresult(HRESULT(code as i32))
}

/// "S_OK with a null pointer": there is no such element or pattern.
pub(crate) fn none<T>() -> Result<T> {
    Err(Error::empty())
}

pub(crate) fn done(result: Result<()>) -> HRESULT {
    match result {
        Ok(()) => HRESULT(0),
        Err(error) => error.code(),
    }
}

pub(crate) fn int_array(values: &[i32]) -> Result<*mut SAFEARRAY> {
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

/// A vector of the providers; the array takes its own reference to each.
pub(crate) fn interface_array(
    providers: impl ExactSizeIterator<Item = IRawElementProviderSimple>,
) -> Result<*mut SAFEARRAY> {
    // SAFETY: a new vector of interface pointers, filled within its bounds; the
    // array takes its own reference to each.
    unsafe {
        let array = SafeArrayCreateVector(VT_UNKNOWN as u16, 0, providers.len() as u32);
        if array.is_null() {
            return Err(failure(E_OUTOFMEMORY));
        }
        for (mut index, provider) in (0i32..).zip(providers) {
            let put = SafeArrayPutElement(array, &mut index, provider.as_raw());
            if let Err(error) = put.ok() {
                let _ = SafeArrayDestroy(array);
                return Err(error);
            }
        }
        Ok(array)
    }
}
