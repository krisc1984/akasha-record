//! 阿卡夏记录 — Multi-agent 模拟驱动的无限故事引擎
//!
//! "让故事发生，而不是让 AI 写故事。"
//!
//! # 顶层模块结构（bevy_game_template 风格）
//!
//! 模板的 5 个 sub-plugin 在本项目中各自承担：
//! - [`actions`]   — 键盘 / 鼠标 → 故事行动 / 调试切换
//! - [`audio`]     — 音频（目前是占位，bevy_audio 接入点）
//! - [`loading`]   — 启动 → Menu 转换的薄状态机
//! - [`menu`]      — 世界管理入口（委托给 `ui::world_management`）
//! - [`player`]    — 叙事引擎（委托给 `ui::narrative_scene` + 领域模块）
//!
//! 此外保留 Phase 1–2 已挂载的领域模块（`agent / agent_backend / agents_md /
//! expansion / import / ingest / lore / memory / mvu / narrative / persistence
//! / session / ui / utils`）。9 个未挂载的废弃目录（`ai / asset / audio /
//! character / event / location / player / simulation / world`）已删除。

#![allow(clippy::type_complexity)]
#![allow(clippy::module_inception)]

// ── 模板 5 plugin ──
pub mod actions;
pub mod audio;
pub mod loading;
pub mod menu;
pub mod player;

// ── 已挂载领域模块（保留 Phase 1–2 逻辑）──
pub mod agent;
pub mod agent_backend;
pub mod agents_md;
#[cfg(not(target_arch = "wasm32"))]
pub mod expansion;
pub mod import;
pub mod ingest;
pub mod lore;
pub mod memory;
pub mod mvu;
pub mod narrative;
pub mod persistence;
pub mod session;
pub mod ui;
pub mod utils;

use bevy::prelude::*;

use crate::actions::ActionsPlugin;
use crate::audio::InternalAudioPlugin;
use crate::loading::LoadingPlugin;
use crate::menu::MenuPlugin;
use crate::player::PlayerPlugin;

use crate::session::SessionPlugin;
use crate::ingest::IngestPlugin;
use crate::ui::UiPlugin;

/// 顶层应用状态 — 对应模板的 `GameState`。
///
/// - `Loading`：启动占位，目前立即推进到 `Menu`
/// - `Menu`：世界管理界面（创建/导入/选择/阅览）
/// - `ActivePlay`：叙事引擎运行中
#[derive(States, Default, Clone, Eq, PartialEq, Debug, Hash)]
pub enum GameState {
    #[default]
    Loading,
    Menu,
    ActivePlay,
}

/// 世界管理子状态（保留 Phase 2 设计；当前不强制使用）。
#[derive(States, Default, Clone, Eq, PartialEq, Debug, Hash)]
pub enum WorldManagementState {
    #[default]
    Lobby,
    Drafting,
    Expanding,
    ImportPreview,
    LoreLibrary,
    ReadyToPlay,
}

/// 主游戏插件 — 对应模板的 `GamePlugin`。
///
/// 注册顺序：
/// 1. 状态初始化（`GameState` + `WorldManagementState`）
/// 2. 模板 5 plugin（actions / audio / loading / menu / player）
/// 3. 领域插件（session / ingest / ui）
/// 4. 诊断插件（仅 debug 构建）
pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<GameState>()
            .init_state::<WorldManagementState>()
            .add_plugins((
                LoadingPlugin,
                MenuPlugin,
                ActionsPlugin,
                InternalAudioPlugin,
                PlayerPlugin,
                SessionPlugin,
                IngestPlugin,
                UiPlugin,
            ));

        #[cfg(debug_assertions)]
        {
            app.add_plugins((
                bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
                bevy::diagnostic::EntityCountDiagnosticsPlugin::default(),
            ));
        }
    }
}

/// 构造并运行阿卡夏记录主 App — 给 `main.rs` 调用。
pub fn run() {
    // 绝大多数初始化放在 GamePlugin 里；这里只保留 tracing 默认初始化。
    use tracing_subscriber::EnvFilter;
    let _ = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .try_init();

    let mut app = App::new();
    app.add_plugins(GamePlugin);
    app.run();
}
