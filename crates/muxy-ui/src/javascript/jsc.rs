#![cfg_attr(target_os = "macos", allow(deprecated))]

use std::ptr;

use super::api::{
    self, JSCheckScriptSyntax, JSGlobalContextCreate, JSGlobalContextRelease,
    JSStringCreateWithCharacters, JSStringRelease,
};

pub fn is_async_function_body(body: &str) -> bool {
    if api::load().is_err() {
        return false;
    }
    let source: Vec<u16> = format!("(async () => {{\n{body}\n}});")
        .encode_utf16()
        .collect();
    unsafe {
        let program = JSStringCreateWithCharacters(source.as_ptr(), source.len());
        let context = JSGlobalContextCreate(ptr::null_mut());
        let parses = JSCheckScriptSyntax(context, program, ptr::null_mut(), 1, ptr::null_mut());
        JSGlobalContextRelease(context);
        JSStringRelease(program);
        parses
    }
}
