//! `session` — 当前游玩世界的 ECS 层封装。
//!
//! 一个"会话"由一个已加载的 [`WorldRoot`] + [`AgentPool`] + `WorldPaths` 组成。
//! 顶层 App 通过 [`SessionPlugin`] 注册资源与消息，UI/命令面板向 App 发送
//! [`LoadWorldRequest`] / [`UnloadWorldRequest`] 消息即可切换世界。

use std::path::PathBuf;

use bevy::prelude::*;

use crate::agent_backend::AgentPool;
use crate::persistence::{WorldPaths, WorldRoot, WorldRootError};

/// 已加载的当前世界（Bevy `Resource`）。
///
/// 使用 `Option` 方便"无世界"状态（例如在 Lobby）。UI 与 ECS 系统应通过
/// `Res<CurrentWorld>` 只读访问；写入统一走 [`LoadWorldRequest`] 与
/// [`UnloadWorldRequest`] 消息，保证保存/清理路径可预测。
#[derive(Resource, Default)]
pub struct CurrentWorld {
    pub paths: Option<WorldPaths>,
    pub root: Option<WorldRoot>,
    pub agents: AgentPool,
}

impl CurrentWorld {
    pub fn is_loaded(&self) -> bool {
        self.paths.is_some() && self.root.is_some()
    }

    pub fn paths(&self) -> Option<&WorldPaths> {
        self.paths.as_ref()
    }

    pub fn root(&self) -> Option<&WorldRoot> {
        self.root.as_ref()
    }

    pub fn root_mut(&mut self) -> Option<&mut WorldRoot> {
        self.root.as_mut()
    }
}

/// 请求加载一个世界（读取磁盘目录）。
#[derive(Message, Debug, Clone)]
pub struct LoadWorldRequest {
    pub dir: PathBuf,
}

/// 请求卸载当前世界（写回并清空 `CurrentWorld`）。
#[derive(Message, Debug, Clone)]
pub struct UnloadWorldRequest {
    /// 是否在卸载前 `save_all`。默认应该 `true`。
    pub save: bool,
}

/// 加载/卸载完成后的通知消息。
#[derive(Message, Debug, Clone)]
pub struct WorldLoaded {
    pub id: String,
    pub name: String,
}

#[derive(Message, Debug, Clone)]
pub struct WorldUnloaded {
    pub id: String,
}

/// 加载错误通知（用于 UI 层做提示）。
#[derive(Message, Debug, Clone)]
pub struct WorldLoadFailed {
    pub dir: PathBuf,
    pub reason: String,
}

/// Session 插件 —— 注册资源、消息与处理系统。
pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CurrentWorld>()
            .add_message::<LoadWorldRequest>()
            .add_message::<UnloadWorldRequest>()
            .add_message::<WorldLoaded>()
            .add_message::<WorldUnloaded>()
            .add_message::<WorldLoadFailed>()
            .add_systems(Update, (handle_load_world, handle_unload_world).chain());
    }
}

fn handle_load_world(
    mut requests: MessageReader<LoadWorldRequest>,
    mut current: ResMut<CurrentWorld>,
    mut loaded_ev: MessageWriter<WorldLoaded>,
    mut failed_ev: MessageWriter<WorldLoadFailed>,
) {
    for req in requests.read() {
        let paths = WorldPaths::new(&req.dir);
        match load_world_inner(&paths) {
            Ok(root) => {
                let id = root.meta.id.clone();
                let name = root.meta.name.clone();
                current.paths = Some(paths);
                current.root = Some(root);
                tracing::info!(target: "akasha::session", world = %id, %name, "world loaded");
                loaded_ev.write(WorldLoaded { id, name });
            }
            Err(e) => {
                tracing::warn!(target: "akasha::session", ?e, "world load failed");
                failed_ev.write(WorldLoadFailed {
                    dir: req.dir.clone(),
                    reason: e.to_string(),
                });
            }
        }
    }
}

fn handle_unload_world(
    mut requests: MessageReader<UnloadWorldRequest>,
    mut current: ResMut<CurrentWorld>,
    mut unloaded_ev: MessageWriter<WorldUnloaded>,
) {
    for req in requests.read() {
        let Some(paths) = current.paths.clone() else {
            continue;
        };
        let Some(root) = current.root.as_ref() else {
            continue;
        };
        let id = root.meta.id.clone();
        if req.save {
            if let Err(e) = root.save_all(&paths) {
                tracing::error!(target: "akasha::session", ?e, "world save failed on unload");
            }
        }
        current.paths = None;
        current.root = None;
        current.agents = AgentPool::new();
        tracing::info!(target: "akasha::session", world = %id, "world unloaded");
        unloaded_ev.write(WorldUnloaded { id });
    }
}

fn load_world_inner(paths: &WorldPaths) -> Result<WorldRoot, WorldRootError> {
    WorldRoot::load(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::WorldRoot;
    use tempfile::tempdir;

    fn seed_world(dir: &std::path::Path) -> String {
        let paths = WorldPaths::new(dir);
        let mut root = WorldRoot::empty("w-session", "会话测试世界");
        root.card.data.description = "test".into();
        root.save_all(&paths).unwrap();
        root.meta.id
    }

    #[test]
    fn load_and_unload_message_flow() {
        let dir = tempdir().unwrap();
        let world_id = seed_world(dir.path());

        let mut app = App::new();
        app.add_plugins(SessionPlugin);

        // 触发加载
        app.world_mut().write_message(LoadWorldRequest {
            dir: dir.path().to_path_buf(),
        });
        app.update();

        {
            let current = app.world().resource::<CurrentWorld>();
            assert!(current.is_loaded());
            assert_eq!(current.root.as_ref().unwrap().meta.id, world_id);
        }

        // 触发卸载
        app.world_mut()
            .write_message(UnloadWorldRequest { save: true });
        app.update();

        let current = app.world().resource::<CurrentWorld>();
        assert!(!current.is_loaded());
    }

    #[test]
    fn load_failure_emits_failed_message() {
        let dir = tempdir().unwrap();
        let mut app = App::new();
        app.add_plugins(SessionPlugin);
        app.world_mut().write_message(LoadWorldRequest {
            dir: dir.path().to_path_buf(),
        });
        app.update();

        let events = app.world().resource::<Messages<WorldLoadFailed>>();
        assert!(!events.is_empty());
    }
}
