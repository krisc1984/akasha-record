//! Phase 2 端到端流水线：AGENTS.md → MockAgent (reply+editor) → notify ingest
//! → MVU parser/store。演示所有 Phase 2 组件的协作。

#![cfg(feature = "mock-agent")]

use std::sync::Arc;
use std::time::Duration;

use akasha_record::agent_backend::{
    factory::spawn_backend, AgentInvocation, AgentPool, AgentRole, AgentSpawnConfig,
    CodingAgentBackend,
};
use akasha_record::agents_md;
use akasha_record::ingest::{IngestPlugin, PendingLoreLine, ResponseReady};
use akasha_record::mvu::{MvuParser, MvuStore};
use akasha_record::persistence::{ChatLog, ChatLogEntry, WorldPaths, WorldRoot};
use akasha_record::session::{
    CurrentWorld, LoadWorldRequest, SessionPlugin, UnloadWorldRequest,
};

use bevy::prelude::*;
use bevy::MinimalPlugins;

fn seed_world(dir: &std::path::Path) -> WorldPaths {
    let paths = WorldPaths::new(dir);
    paths.ensure_dirs().unwrap();
    let mut root = WorldRoot::empty("w-phase2", "Phase 2 世界");
    root.card.data.description = "端到端 pipeline".into();
    root.save_all(&paths).unwrap();
    agents_md::write(&paths, &root.meta).unwrap();
    paths
}

#[test]
fn agents_md_template_written_on_seed() {
    let dir = tempfile::tempdir().unwrap();
    let paths = seed_world(dir.path());
    let md = std::fs::read_to_string(paths.agents_md()).unwrap();
    assert!(md.contains("Coding Agent 操作契约"));
    assert!(md.contains("world_id: w-phase2"));
}

#[test]
fn spawn_backend_via_factory_works_for_mock() {
    let cfg = AgentSpawnConfig::mock(AgentRole::Reply, ".");
    let backend = spawn_backend(&cfg).unwrap();
    assert_eq!(backend.kind(), "mock");
}

#[test]
fn mvu_end_to_end_from_agent_reply() {
    // 模拟 reply_agent 的完整输出：叙事 + MVU 块
    let reply = r#"银发少女缓步走近，眼里带着一丝警惕。

<UpdateVariable>
<JSONPatch>
[
  { "op": "add", "path": "/npc", "value": {} },
  { "op": "add", "path": "/npc/alice", "value": { "mood": "calm", "hp": 10 } },
  { "op": "replace", "path": "/npc/alice/mood", "value": "cautious" },
  { "op": "delta", "path": "/npc/alice/hp", "value": -3 }
]
</JSONPatch>
</UpdateVariable>
"#;
    let parser = MvuParser::new();
    let patch = parser.try_parse(reply).unwrap();
    let mut store = MvuStore::new();
    store.apply(&patch).unwrap();
    assert_eq!(store.root["npc"]["alice"]["mood"], "cautious");
    assert_eq!(store.root["npc"]["alice"]["hp"], 7.0);
}

#[test]
fn session_plugin_load_unload_flow_with_ingest() {
    let dir = tempfile::tempdir().unwrap();
    let _paths = seed_world(dir.path());

    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(SessionPlugin)
        .add_plugins(IngestPlugin);

    // 加载世界
    app.world_mut().write_message(LoadWorldRequest {
        dir: dir.path().to_path_buf(),
    });
    app.update();
    assert!(app.world().resource::<CurrentWorld>().is_loaded());

    // 卸载世界
    app.world_mut()
        .write_message(UnloadWorldRequest { save: true });
    app.update();
    assert!(!app.world().resource::<CurrentWorld>().is_loaded());
}

/// 端到端：Load 世界 → Mock reply_agent 写 inbox → notify 触发 ResponseReady 消息。
#[test]
fn ingest_picks_up_mock_agent_response() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let paths = seed_world(dir.path());

    // 组装 Bevy App
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(SessionPlugin)
        .add_plugins(IngestPlugin);
    app.world_mut().write_message(LoadWorldRequest {
        dir: dir.path().to_path_buf(),
    });
    // 让 SessionPlugin + IngestPlugin 完成 world loaded + watcher 启动
    app.update();
    // WorldLoaded 消息在这一帧写入；IngestPlugin::on_world_loaded 会在下一帧才读到
    app.update();
    // watcher 需要短暂时间就绪
    std::thread::sleep(Duration::from_millis(200));

    // 触发一次 Mock reply_agent 调用（异步）
    rt.block_on(async {
        let backend = spawn_backend(&AgentSpawnConfig::mock(
            AgentRole::Reply,
            paths.root().to_path_buf(),
        ))
        .unwrap();
        let reply = backend
            .invoke(AgentInvocation {
                id: "inv".into(),
                world_dir: paths.root().to_path_buf(),
                prompt: "开始".into(),
                attachments: vec![],
                expected_outputs: vec![paths.inbox_response()],
            })
            .await
            .unwrap();
        assert!(!reply.produced_files.is_empty());
    });

    // 给 notify 一点时间投递事件
    for _ in 0..20 {
        app.update();
        let events = app.world().resource::<Messages<ResponseReady>>();
        if !events.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let events = app.world().resource::<Messages<ResponseReady>>();
    assert!(!events.is_empty(), "ResponseReady message should be emitted after mock agent write");
}

/// 端到端：Mock editor_agent 追加 pending_lore.jsonl → notify 触发 PendingLoreLine 消息。
#[test]
fn ingest_picks_up_pending_lore_lines() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let paths = seed_world(dir.path());

    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_plugins(SessionPlugin)
        .add_plugins(IngestPlugin);
    app.world_mut().write_message(LoadWorldRequest {
        dir: dir.path().to_path_buf(),
    });
    app.update();
    app.update();
    std::thread::sleep(Duration::from_millis(200));

    rt.block_on(async {
        let backend = spawn_backend(&AgentSpawnConfig::mock(
            AgentRole::Editor,
            paths.root().to_path_buf(),
        ))
        .unwrap();
        for i in 0..3 {
            backend
                .invoke(AgentInvocation {
                    id: format!("inv-{i}"),
                    world_dir: paths.root().to_path_buf(),
                    prompt: format!("追加 lore {i}"),
                    attachments: vec![],
                    expected_outputs: vec![paths.inbox_pending_lore()],
                })
                .await
                .unwrap();
        }
    });

    let mut got = 0;
    for _ in 0..40 {
        app.update();
        got = app.world().resource::<Messages<PendingLoreLine>>().len();
        if got >= 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        got >= 1,
        "expected pending_lore messages, got {got}"
    );
}

/// AgentPool + ChatLog 的组合调用 —— Phase 1.2 已覆盖但这里作为完整链路的完整性测试。
#[tokio::test]
async fn full_pipeline_smoke() {
    let dir = tempfile::tempdir().unwrap();
    let paths = seed_world(dir.path());
    let mut pool = AgentPool::new();
    pool.set(
        AgentRole::Reply,
        spawn_backend(&AgentSpawnConfig::mock(AgentRole::Reply, paths.root().to_path_buf())).unwrap()
            as Arc<dyn CodingAgentBackend>,
    );
    let backend = pool.reply().unwrap();
    let reply = backend
        .invoke(AgentInvocation {
            id: "smoke".into(),
            world_dir: paths.root().to_path_buf(),
            prompt: "你好".into(),
            attachments: vec![],
            expected_outputs: vec![paths.inbox_response()],
        })
        .await
        .unwrap();
    assert!(reply.text.contains("你好") || paths.inbox_response().exists());

    let mut log = ChatLog::load(&paths).unwrap();
    log.append_and_save(&paths, ChatLogEntry::new("player", "dialogue", "你好"))
        .unwrap();
    log.append_and_save(&paths, ChatLogEntry::new("reply_agent", "narration", reply.text))
        .unwrap();
    assert_eq!(ChatLog::load(&paths).unwrap().len(), 2);
}
