//! `loading` — 启动占位状态。
//!
//! 模板里 `bevy_asset_loader` 在 `OnEnter(Loading)` 加载资源，加完切到
//! `Menu`。本项目当前没有需要启动期加载的资源，所以这里只是一个立即
//! 推进的"裸状态机"：进入 `Loading` 后的下一帧就跳到 `Menu`。
//!
//! 未来真要预加载（PNG 卡 / 音频 / 字体）时，可以换成 `bevy_asset_loader`
//! 风格的 `LoadingState::continue_to_state(Menu)`。

use bevy::prelude::*;

use crate::GameState;

/// 启动期插件：仅在 `Loading` 状态里立即推进到 `Menu`。
pub struct LoadingPlugin;

impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(GameState::Loading), advance_to_menu);
    }
}

fn advance_to_menu(mut next_state: ResMut<NextState<GameState>>) {
    next_state.set(GameState::Menu);
}
