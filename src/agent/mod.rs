//! `agent` — ECS Agent 智能层（Phase 4）。
//!
//! 本模块承担"何时以什么上下文调用 Coding Agent"的调度决策，本身不做
//! 具体 LLM 调用（那是 `agent_backend` 的事）。设计为 headless-first：
//! 所有数据类型是纯 serde-friendly 的 struct/enum，不依赖 Bevy ECS 实体；
//! 与 ECS 的接线在 Phase 1 实体骨架落地后追加。
//!
//! # 子模块
//! - [`perception`] —— `Perception` / `PerceptionFilter` 感知视图（#01/#09）。
//! - [`action`] —— `CandidateAction` / `AgentAction`（#02/#03）。
//! - [`memory`] —— `AgentMemory` + 容量与衰减（#07）。
//! - [`character_agent`] —— perceive / evaluate / act 三段式管线（#04-#06）。
//! - [`scheduler`] —— 异步调度，不阻塞 Tick（#08）。
//! - [`bus`] —— Agent 间事件总线 + AgentTurn 事件流（Phase 4.4）。

pub mod action;
#[cfg(not(target_arch = "wasm32"))]
pub mod bus;
pub mod character_agent;
pub mod memory;
pub mod perception;
#[cfg(not(target_arch = "wasm32"))]
pub mod scheduler;

pub use action::{
    ActionKind, AgentAction, CandidateAction, Emotion, Motivation,
};
#[cfg(not(target_arch = "wasm32"))]
pub use bus::{
    AgentTurnCompleted, AgentTurnRequest, AgentTurnStatus, EventBus, EventEnvelope, EventSubscription,
};
pub use character_agent::{
    evaluate_candidates, pick_best_action, run_character_turn, CharacterAgent,
    CharacterTurnError, CharacterTurnOutcome,
};
pub use memory::{AgentMemory, MemoryEntry, MemoryKind};
pub use perception::{
    Perception, PerceivedCharacter, PerceivedEnvironment, PerceivedEvent, PerceptionFilter,
    Position, SelfState, DEFAULT_PERCEPTION_RANGE,
};
#[cfg(not(target_arch = "wasm32"))]
pub use scheduler::{AgentScheduler, SchedulerError, TurnJobHandle};
