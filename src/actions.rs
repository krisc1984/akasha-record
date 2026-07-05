//! `actions` — 输入与故事行动。
//!
//! 模板里 `Actions` 是 `player_movement: Option<Vec2>` 的 Resource，由
//! `set_movement_actions` 在 `GameState::Playing` 下从键盘/触摸读出。
//!
//! 阿卡夏记录的"行动"是叙事层（点选 choice / 输入自由文本 / Esc 中断
//! 叙事 / 调试切状态），不是 2D 移动。这里给出一个最小可用版：把键盘
//! 事件汇总到一个 `Actions` Resource，`ui::narrative_scene` / `ui::mod`
//! 仍由各自系统直接读 `ButtonInput<KeyCode>`，本模块只做"调试热键"和
//! 未来扩展点。

use bevy::prelude::*;

/// 故事行动汇总（最小版）。
#[derive(Default, Resource, Debug, Reflect)]
pub struct Actions {
    /// Esc：中断当前叙事动作（未来用）
    pub cancel: bool,
    /// Enter：确认选择（未来用）
    pub confirm: bool,
    /// Tab：打开 / 关闭 debug 面板（未来用）
    pub toggle_debug: bool,
}

pub struct ActionsPlugin;

impl Plugin for ActionsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Actions>()
            .add_systems(Update, read_story_actions);
    }
}

fn read_story_actions(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: ResMut<Actions>,
) {
    actions.cancel = keys.just_pressed(KeyCode::Escape);
    actions.confirm = keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter);
    actions.toggle_debug = keys.just_pressed(KeyCode::Backquote);
}
