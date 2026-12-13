pub mod app {
    pub mod media_ext;
    pub mod play_queue;
}
pub mod mpv;
pub mod win {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
        text.as_ref().encode_wide().chain([0]).collect()
    }
}
pub mod color;
pub mod engine;
pub mod quality;
pub mod timecode;
