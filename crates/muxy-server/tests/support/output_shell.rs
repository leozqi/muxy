use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub(crate) fn write(path: &Path, after_output: &str) -> std::io::Result<()> {
    let (shell, tools) = match std::env::var("MUXY_TEST_BUSYBOX_BIN") {
        Ok(bin) => (
            format!("{bin}/sh"),
            format!("export PATH='{}':\"$PATH\"\n", bin.replace('\'', "'\\''")),
        ),
        Err(_) => ("/bin/sh".into(), String::new()),
    };
    fs::write(
        path,
        format!("#!{shell}\nset -e\n{tools}cat output\n{after_output}exec sleep 60\n"),
    )?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}
