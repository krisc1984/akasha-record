//! `menu` — 主菜单（世界管理入口）。
//!
//! `GameState::Menu` 下的 UI 实际由 `ui::world_management` 提供（Phase 1
//! 既有实现）。本插件只做"何时进入"和"何时退出"两件事：
//!
//! - `OnEnter(Menu)`：把世界管理 UI 切到活跃（由 `UiPlugin` 注册的
//!   `spawn_world_management_ui` 负责；这里不重复注册）。
//! - `OnEnter(Menu)`：注册一个"按 P 键直接进入 ActivePlay"的快捷键，
//!   方便无鼠标环境调试（Phase 2 会换成真正的"开始游玩"按钮）。

use bevy::prelude::*;

use crate::GameState;

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, menu_shortcut_to_play.run_if(in_state(GameState::Menu)));
    }
}

fn menu_shortcut_to_play(
    keys: Res<ButtonInput<KeyCode>>,
    mut next_state: ResMut<NextState<GameState>>,
) {
    // P 键：从菜单直接开始游玩（Phase 1 调试用）
    if keys.just_pressed(KeyCode::KeyP) {
        next_state.set(GameState::ActivePlay);
    }
}
