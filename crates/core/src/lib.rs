pub mod art;
pub mod clips;
pub mod discord;
pub mod gamelog;
pub mod live;
pub mod obs;
pub mod obslink;
pub mod programs;
pub mod riot;
pub mod session;
pub mod update;

use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    local_app_data().join("ValoClip")
}

pub(crate) fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default()
}
