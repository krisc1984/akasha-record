//! `player` — 叙事引擎入口。
//!
//! 对应模板的 `PlayerPlugin`：在 `OnEnter(GameState::ActivePlay)` 里 spawn
//! 玩家（这里是 narrative scene），在 `Update` 里跑游戏逻辑（这里是
//! agent tick），在 `OnExit(ActivePlay)` 里清场。
//!
//! 实际的 narrative scene spawn / despawn 由 `ui::UiPlugin` 负责；tick
//! 调度由 `agent::*` 模块在 ECS 主循环里跑（见 `app::plugins` 旧
//! `AkashaRecordPlugin`）。本插件主要承担模板要求的"PlayerPlugin"
//! 命名角色，并加一个示例 tick：当前什么都不做，等 `agent_backend`
//! wasm 端调通后再接入。

use bevy::prelude::*;

use crate::GameState;

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        // 玩家进入场景的 spawn / despawn 由 UiPlugin 处理；
        // 这里只挂常驻 tick（目前是占位 system）。
        app.add_systems(
            Update,
            player_tick.run_if(in_state(GameState::ActivePlay)),
        );
    }
}

fn player_tick(_time: Res<Time>) {
    // TODO: 接入 agent_backend 调 Coding Agent 或 raw-llm 后
    //       触发 NarrativeAgent / CharacterAgent 的 tick。
}
