use std::sync::Arc;

use crate::{MobilePlayer, Result};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LabScene {
    pub name: String,
    pub language: String,
    pub online: bool,
}

#[uniffi::export]
pub fn lab_scenes() -> Vec<LabScene> {
    #[cfg(any(test, feature = "lab"))]
    return crate::lab::scenes();

    #[cfg(not(any(test, feature = "lab")))]
    Vec::new()
}

#[uniffi::export]
impl MobilePlayer {
    #[uniffi::constructor]
    pub fn staged(scene: String, folder: String) -> Result<Arc<Self>> {
        #[cfg(any(test, feature = "lab"))]
        return crate::lab::staged(&scene, &folder);

        #[cfg(not(any(test, feature = "lab")))]
        {
            let _ = (scene, folder);
            Err(crate::Error::NoLabScenes)
        }
    }
}
