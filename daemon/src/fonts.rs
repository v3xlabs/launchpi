use std::{
    ffi::{c_int, c_void, CString},
    fs,
};

pub const DEFAULT_FAMILY: &str = "DejaVu Sans";

#[link(name = "fontconfig")]
unsafe extern "C" {
    fn FcConfigAppFontAddFile(config: *mut c_void, file: *const u8) -> c_int;
}

pub fn register_bundled() -> anyhow::Result<()> {
    let directory = crate::config::cache_directory()?.join("fonts");
    fs::create_dir_all(&directory)?;
    let path = directory.join("DejaVuSans.ttf");
    fs::write(&path, include_bytes!("../assets/fonts/DejaVuSans.ttf"))?;
    let file = CString::new(path.as_os_str().as_encoded_bytes())?;
    // A null config selects Fontconfig's current config; register before Pango creates a font map.
    if unsafe { FcConfigAppFontAddFile(std::ptr::null_mut(), file.as_ptr().cast()) } == 0 {
        anyhow::bail!("unable to register bundled font at {}", path.display());
    }
    Ok(())
}
