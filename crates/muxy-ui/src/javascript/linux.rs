#![allow(non_snake_case)]

use std::ffi::c_int;
use std::sync::OnceLock;

use libloading::Library;

#[repr(C)]
pub(super) struct OpaqueJSContext {
    _private: [u8; 0],
}
#[repr(C)]
pub(super) struct OpaqueJSString {
    _private: [u8; 0],
}
#[repr(C)]
pub(super) struct OpaqueJSClass {
    _private: [u8; 0],
}
#[repr(C)]
pub(super) struct OpaqueJSValue {
    _private: [u8; 0],
}

pub(super) type JSContextRef = *const OpaqueJSContext;
pub(super) type JSGlobalContextRef = *mut OpaqueJSContext;
pub(super) type JSStringRef = *mut OpaqueJSString;
pub(super) type JSClassRef = *mut OpaqueJSClass;
pub(super) type JSValueRef = *const OpaqueJSValue;

macro_rules! functions {
    ($(fn $name:ident($($argument:ident: $kind:ty),*) $(-> $result:ty)?;)*) => {
        struct Api {
            $($name: unsafe extern "C" fn($($kind),*) $(-> $result)?,)*
            _library: Library,
        }

        impl Api {
            fn bind(library: Library) -> Result<Self, libloading::Error> {
                unsafe {
                    $(let $name = *library.get(concat!(stringify!($name), "\0").as_bytes())?;)*
                    Ok(Self { $($name,)* _library: library })
                }
            }
        }

        $(
            pub(super) unsafe fn $name($($argument: $kind),*) $(-> $result)? {
                unsafe { (api().$name)($($argument),*) }
            }
        )*
    };
}

functions! {
    fn JSCheckScriptSyntax(context: JSContextRef, script: JSStringRef, source: JSStringRef, line: c_int, exception: *mut JSValueRef) -> bool;
    fn JSGlobalContextCreate(class: JSClassRef) -> JSGlobalContextRef;
    fn JSGlobalContextRelease(context: JSGlobalContextRef);
    fn JSStringCreateWithCharacters(characters: *const u16, length: usize) -> JSStringRef;
    fn JSStringRelease(string: JSStringRef);
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();

pub(super) fn load() -> Result<(), String> {
    API.get_or_init(|| {
        unsafe { Library::new("libjavascriptcoregtk-4.1.so.0") }
            .and_then(Api::bind)
            .map_err(|error| error.to_string())
    })
    .as_ref()
    .map(|_| ())
    .map_err(Clone::clone)
}

fn api() -> &'static Api {
    match API.get() {
        Some(Ok(api)) => api,
        _ => unreachable!("JavaScriptCore is called only after it loaded"),
    }
}
