pub mod icon_motion;
pub mod theme;
pub mod palette {
    include!(concat!(env!("OUT_DIR"), "/palette.rs"));
}
