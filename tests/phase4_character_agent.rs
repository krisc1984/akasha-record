//! Phase 4.1 端到端 —— CharacterAgent 通过 MockAgent 走完 perceive/evaluate/act。
//!
//! 该测试直接使用 `run_character_turn` 驱动一次完整回合，
//! 检查：
//! - 视野内有 peer 时 MockAgent 会返回 speak/observe 候选，act 选出 speak；
//! - 视野被 filter 剪光时 candidates 只剩 wait；
//! - 事件流通过 EventBus 正确 fan-out。

#![cfg(feature = "mock-agent")]

use std::sync::Arc;

use akasha_record::agent::{
    run_character_turn, ActionKind, AgentScheduler, AgentTurnCompleted, AgentTurnRequest,
    AgentTurnStatus, CharacterAgent, EventBus, PerceivedCharacter, Perception, PerceptionFilter,
    Position, SelfState,
};
use akasha_record::agent_backend::{config::AgentRole, mock::MockAgent};
use akasha_record::persistence::layout::WorldPaths;

fn setup_world() -> (tempfile::TempDir, WorldPaths) {
    let tmp = tempfile::tempdir().unwrap();
    let paths = WorldPaths::new(tmp.path().to_path_buf());
    paths.ensure_dirs().unwrap();
    (tmp, paths)
}

fn scene_with_peer(actor: &str, peer: &str) -> Perception {
    Perception {
        self_state: SelfState {
            character_id: actor.into(),
            name: actor.into(),
            position: Position::new(0.0, 0.0),
            ..Default::default()
        },
        visible_characters: vec![PerceivedCharacter {
            character_id: peer.into(),
            name: peer.into(),
            position: Position::new(2.0, 0.0),
            is_player: peer == "player",
            ..Default::default()
        }],
        visible_events: Vec::new(),
        environment: Default::default(),
        at_tick: 3,
    }
}

#[tokio::test]
async fn character_turn_with_peer_picks_speak() {
    let (_tmp, paths) = setup_world();
    let backend = MockAgent::new(AgentRole::Reply);
    let agent = CharacterAgent::new("hero", "少年");
    let p = scene_with_peer("hero", "player");

    let out = run_character_turn(paths.root(), &backend, &agent, &p, 3, "turn-3-hero")
        .await
        .expect("run turn");

    assert!(out.candidates.len() >= 1, "candidates should be non-empty");
    // MockAgent 面对 peer 时给 speak(0.7) + observe(0.4) → 挑 speak
    assert!(matches!(out.action.action.kind, ActionKind::Speak));
    assert_eq!(out.action.actor, "hero");
    assert_eq!(out.action.at_tick, 3);
    assert!(out.action.decision_reason.contains("highest weight"));
}

#[tokio::test]
async fn character_turn_isolated_falls_back_to_wait() {
    let (_tmp, paths) = setup_world();
    let backend = MockAgent::new(AgentRole::Reply);
    // 视力半径 0.5 → 2.0 处的 peer 被剪掉，perception 里只剩 wait
    let agent = CharacterAgent::new("hero", "少年")
        .with_filter(PerceptionFilter::default().with_sight(0.5));
    let p = scene_with_peer("hero", "player");

    let out = run_character_turn(paths.root(), &backend, &agent, &p, 4, "turn-4-hero")
        .await
        .expect("run turn");

    assert!(matches!(out.action.action.kind, ActionKind::Wait));
    // filter 之后 evaluate 阶段拿到的 perception 是空的
    assert!(out.perception.visible_characters.is_empty());
}

#[tokio::test]
async fn scheduler_drives_turn_and_publishes_events() {
    let (_tmp, paths) = setup_world();
    let backend = Arc::new(MockAgent::new(AgentRole::Reply));
    let agent = Arc::new(CharacterAgent::new("hero", "少年"));
    let sched = AgentScheduler::current().unwrap();
    let bus = EventBus::new();

    let sub_req = bus.subscribe_topic(AgentTurnRequest::TOPIC).await;
    let sub_done = bus.subscribe_topic(AgentTurnCompleted::TOPIC).await;

    let p = scene_with_peer("hero", "player");
    // 手动 publish request（模拟 ECS 决策器）
    let req = AgentTurnRequest {
        turn_id: "t-1".into(),
        actor: "hero".into(),
        tick: 3,
        perception: p.clone(),
        note: "test".into(),
    };
    bus.publish(req.envelope()).await;

    // 拿到 request 后 spawn 一个 turn，跑完后 publish completed
    let heard = sub_req.recv().await.unwrap();
    let req_back: AgentTurnRequest = heard.parse_payload().unwrap();
    assert_eq!(req_back.turn_id, "t-1");

    let backend_c = backend.clone();
    let agent_c = agent.clone();
    let world_dir = paths.root().to_path_buf();
    let bus_c = bus.clone();

    let mut handle = sched.spawn_turn(async move {
        let out = run_character_turn(
            &world_dir,
            backend_c.as_ref(),
            agent_c.as_ref(),
            &p,
            3,
            "t-1",
        )
        .await;
        // 发布 completed
        let done = match &out {
            Ok(o) => AgentTurnCompleted {
                turn_id: "t-1".into(),
                actor: "hero".into(),
                tick: 3,
                status: AgentTurnStatus::Ok,
                action: Some(o.action.clone()),
                error: String::new(),
            },
            Err(e) => AgentTurnCompleted {
                turn_id: "t-1".into(),
                actor: "hero".into(),
                tick: 3,
                status: AgentTurnStatus::Failed,
                action: None,
                error: e.to_string(),
            },
        };
        bus_c.publish(done.envelope()).await;
        out
    });

    // 非阻塞轮询 —— 模拟 ECS Tick 系统调用姿势；`join_blocking` 会尝试
    // 在 tokio task 里 block_on 一个新 runtime，触发 tokio 的运行时嵌套 panic。
    let out = loop {
        if let Some(res) = handle.try_take().unwrap() {
            break res.expect("turn ok");
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    };
    assert!(matches!(out.action.action.kind, ActionKind::Speak));

    // completed 事件必须已达
    let done_env = sub_done.recv().await.unwrap();
    let done: AgentTurnCompleted = done_env.parse_payload().unwrap();
    assert_eq!(done.status, AgentTurnStatus::Ok);
    assert!(done.action.is_some());
}
