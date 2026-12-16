#![allow(deprecated)]

pub(super) use objc2_javascript_core::{
    JSCheckScriptSyntax, JSGlobalContextCreate, JSGlobalContextRelease,
    JSStringCreateWithCharacters, JSStringRelease,
};

#[allow(clippy::unnecessary_wraps)]
pub(super) fn load() -> Result<(), String> {
    Ok(())
}
