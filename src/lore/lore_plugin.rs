//! LorePlugin

use bevy::prelude::*;
use crate::lore::{LoreEntry, LoreType, LoreImportance, LoreLoadMode};

pub struct LorePlugin;

impl Plugin for LorePlugin {
    fn build(&self, app: &mut App) {
        app
            .register_type::<LoreEntry>()
            .register_type::<LoreType>()
            .register_type::<LoreImportance>()
            .register_type::<LoreLoadMode>();
    }
}
