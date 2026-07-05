//! `audio` — 音频插件（占位）。
//!
//! 模板用 `bevy_kira_audio`，但 0.20 兼容版尚未发布，本项目改用 bevy 自带的
//! `bevy_audio`（已在 `Cargo.toml` 里通过 `bevy` 的 `bevy_audio + vorbis`
//! feature 启用）。当前没有 `.ogg` 资源，所以 `InternalAudioPlugin` 只是
//! 注册 `bevy_audio::AudioPlugin`，等真正音频资源到位后再补 system。
//!
//! 之后若需要 BGM / 切换状态音效，可仿照模板的 `start_audio` +
//! `control_flying_sound` 写 OnEnter / Update 系统。

use bevy::prelude::*;
use bevy::audio::AudioPlugin;

/// 内部音频插件。
pub struct InternalAudioPlugin;

impl Plugin for InternalAudioPlugin {
    fn build(&self, app: &mut App) {
        // AudioPlugin 已由 DefaultPlugins 注册（bevy_audio feature 启用时），
        // 这里不再重复添加。等真正音频资源接入后，再补 OnEnter / Update 系统。
    }
}
