//! Phase 1 端到端流水线测试。
//!
//! 该测试演示"世界目录 + Mock Coding Agent + chat_log" 三件套如何协作：
//!
//! 1. 创建一个新的世界目录（`WorldMeta` + `CharacterCardV2` + 世界书）；
//! 2. 通过 `AgentPool` 里的 Mock reply_agent 处理一次玩家输入；
//! 3. 断言 `inbox/response.txt` 被写入；
//! 4. 将 Mock 的响应作为 ChatLog 条目落盘；
//! 5. 重新加载世界并回放。
//!
//! 只在启用 `mock-agent` feature 时编译。

#![cfg(feature = "mock-agent")]

use std::sync::Arc;

use akasha_record::agent_backend::{
    AgentInvocation, AgentPool, AgentRole, CodingAgentBackend,
};
use akasha_record::agent_backend::mock::MockAgent;
use akasha_record::persistence::{
    CharacterCardV2, ChatLog, ChatLogEntry, WorldMeta, WorldPaths, Worldbook, WorldbookEntry,
};

#[tokio::test]
async fn phase1_pipeline_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let paths = WorldPaths::new(dir.path());
    paths.ensure_dirs().unwrap();

    // 1) 世界元数据 + 主角卡 + 一条世界书
    let mut meta = WorldMeta::new("world-phase1", "示例世界");
    meta.description = "Phase 1 端到端测试世界".into();
    meta.default_backend = "mock".into();
    meta.save(&paths).unwrap();

    let mut card = CharacterCardV2::empty("Ada");
    card.data.description = "神秘的银发少女".into();
    card.data.first_mes = "夜风吹过，你抬头看见我。".into();
    card.save(&paths).unwrap();

    let book = Worldbook::new(&paths);
    book.append(&WorldbookEntry {
        uid: "arcadia".into(),
        keys: vec!["Arcadia".into()],
        content: "Arcadia 是位于星海之下的浮空之城。".into(),
        ..Default::default()
    })
    .unwrap();

    // 2) 组装 AgentPool（reply + editor 都是 Mock）
    let mut pool = AgentPool::new();
    pool.set(
        AgentRole::Reply,
        Arc::new(MockAgent::new(AgentRole::Reply)) as Arc<dyn CodingAgentBackend>,
    );
    pool.set(
        AgentRole::Editor,
        Arc::new(MockAgent::new(AgentRole::Editor)) as Arc<dyn CodingAgentBackend>,
    );
    assert!(pool.is_ready());

    // 3) 玩家发起一次输入
    let reply_backend = pool.reply().expect("reply agent 已注册");
    let invocation = AgentInvocation {
        id: "inv-0001".into(),
        world_dir: paths.root().to_path_buf(),
        prompt: "我沿着长街走去。".into(),
        attachments: Vec::new(),
        expected_outputs: vec![paths.inbox_response()],
    };
    let reply = reply_backend.invoke(invocation).await.unwrap();
    assert_eq!(reply.id, "inv-0001");
    assert_eq!(reply.produced_files.len(), 1);
    assert!(paths.inbox_response().exists());

    let response_text = std::fs::read_to_string(paths.inbox_response()).unwrap();
    assert!(response_text.contains("我沿着长街走去。"));

    // 4) 把 Mock 输出写入 chat_log
    let mut log = ChatLog::load(&paths).unwrap();
    assert!(log.is_empty());
    log.append_and_save(
        &paths,
        ChatLogEntry::new("player", "dialogue", "我沿着长街走去。"),
    )
    .unwrap();
    log.append_and_save(
        &paths,
        ChatLogEntry::new("reply_agent", "narration", response_text.trim()),
    )
    .unwrap();

    // 5) 回放：新建一个 WorldPaths 视图，重新加载所有资产
    let replay_paths = WorldPaths::new(dir.path());
    let replay_meta = WorldMeta::load(&replay_paths).unwrap();
    let replay_card = CharacterCardV2::load(&replay_paths).unwrap();
    let replay_book = Worldbook::new(&replay_paths).list().unwrap();
    let replay_log = ChatLog::load(&replay_paths).unwrap();

    assert_eq!(replay_meta.name, "示例世界");
    assert_eq!(replay_card.data.name, "Ada");
    assert_eq!(replay_book.len(), 1);
    assert_eq!(replay_book[0].1.keys[0], "Arcadia");
    assert_eq!(replay_log.len(), 2);
    assert_eq!(replay_log.entries[0].actor, "player");
    assert_eq!(replay_log.entries[1].actor, "reply_agent");
}
