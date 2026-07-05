//! Event Bus + AgentTurnRequest/Completed —— Phase 4.4 (#24 #25 #26)。
//!
//! design.md 里 Agent 之间"通过 WorldState 间接交互，无直接消息" ——
//! 因此 Event Bus 是**发布-订阅**语义（不是点对点邮箱）：
//! `EventBus::publish(env)` 会把包装好的 `EventEnvelope` 复制给每一个
//! 订阅者。订阅者拿到 `EventSubscription`（async_channel::Receiver 包装），
//! 用 `try_recv` 非阻塞、`recv` 异步阻塞地拉事件。
//!
//! AgentTurnRequest / AgentTurnCompleted 是**桥事件**：ECS Agent 决定要
//! 让 Coding Agent 跑一个 turn 时，往 bus publish 一个 request；执行
//! 完毕后 publish 一个 completed —— 观察者可以据此更新 UI / 记录日志 / 触发
//! 下一步动作。

use std::sync::Arc;

use async_channel::{Receiver, Sender};
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use super::action::AgentAction;
use super::perception::Perception;

/// 单条事件的通用外壳。`payload` 是 serde_json，随事件类型不同意义不同。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub id: String,
    pub topic: String,
    pub at_tick: u64,
    pub payload: serde_json::Value,
}

impl EventEnvelope {
    pub fn new(id: impl Into<String>, topic: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            topic: topic.into(),
            at_tick: 0,
            payload: serde_json::Value::Null,
        }
    }

    pub fn at_tick(mut self, tick: u64) -> Self {
        self.at_tick = tick;
        self
    }

    pub fn with_payload<T: Serialize>(mut self, payload: &T) -> Self {
        self.payload = serde_json::to_value(payload).unwrap_or(serde_json::Value::Null);
        self
    }

    /// 反解 payload 到具体类型。
    pub fn parse_payload<T: for<'de> Deserialize<'de>>(&self) -> Option<T> {
        serde_json::from_value(self.payload.clone()).ok()
    }
}

/// AgentTurnRequest —— ECS Agent 决定要一次 Coding Agent 推理。
///
/// bus 里以 `topic = "agent.turn.request"` 发出。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTurnRequest {
    /// 世界内的稳定 id（比如 `"turn-<tick>-<char>"`），用于关联 completed。
    pub turn_id: String,
    pub actor: String,
    pub tick: u64,
    /// 请求的感知视图（Coding Agent 需要拿到这个来生成候选）。
    pub perception: Perception,
    /// 备注（可选，供人类审阅）。
    #[serde(default)]
    pub note: String,
}

impl AgentTurnRequest {
    pub const TOPIC: &'static str = "agent.turn.request";

    pub fn envelope(&self) -> EventEnvelope {
        EventEnvelope::new(self.turn_id.clone(), Self::TOPIC)
            .at_tick(self.tick)
            .with_payload(self)
    }
}

/// AgentTurnCompleted —— Coding Agent 推理完成后回执。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTurnCompleted {
    pub turn_id: String,
    pub actor: String,
    pub tick: u64,
    pub status: AgentTurnStatus,
    /// 成功时的最终行动（可为空表示 Wait）。
    #[serde(default)]
    pub action: Option<AgentAction>,
    /// 失败时的错误摘要。
    #[serde(default)]
    pub error: String,
}

impl AgentTurnCompleted {
    pub const TOPIC: &'static str = "agent.turn.completed";

    pub fn envelope(&self) -> EventEnvelope {
        EventEnvelope::new(self.turn_id.clone(), Self::TOPIC)
            .at_tick(self.tick)
            .with_payload(self)
    }
}

/// AgentTurn 结束状态。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentTurnStatus {
    Ok,
    Failed,
    Aborted,
}

/// 事件订阅句柄。Drop 掉时 Bus 侧的 Sender 会在下一次 publish 时被清理。
pub struct EventSubscription {
    rx: Receiver<EventEnvelope>,
    /// 可选 topic 过滤 —— 只把匹配的事件转发到用户；不匹配的直接丢弃。
    filter: Option<String>,
}

impl EventSubscription {
    /// 非阻塞取一条事件。返回 `None` 表示当前无待处理事件。
    pub fn try_recv(&self) -> Option<EventEnvelope> {
        loop {
            match self.rx.try_recv() {
                Ok(env) => {
                    if self.matches(&env) {
                        return Some(env);
                    }
                    // else: 继续循环丢弃不匹配的事件
                }
                Err(_) => return None,
            }
        }
    }

    /// 异步阻塞取一条事件（跳过不匹配的）。
    pub async fn recv(&self) -> Option<EventEnvelope> {
        loop {
            match self.rx.recv().await {
                Ok(env) => {
                    if self.matches(&env) {
                        return Some(env);
                    }
                }
                Err(_) => return None,
            }
        }
    }

    fn matches(&self, env: &EventEnvelope) -> bool {
        match &self.filter {
            None => true,
            Some(t) => env.topic == *t,
        }
    }
}

/// 发布-订阅事件总线。`publish` fan-out 到所有存活的订阅者。
///
/// 该资源用 `Arc<Mutex<Vec<Sender>>>` 管理订阅者列表；`publish` 时会顺带
/// 清理已关闭的 sender（Receiver 被 drop 或 channel 满）。
#[derive(Resource, Clone, Default)]
pub struct EventBus {
    inner: Arc<Mutex<Vec<Sender<EventEnvelope>>>>,
    /// 每个订阅者 channel 容量。默认 128。
    channel_capacity: usize,
}

impl EventBus {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Vec::new())),
            channel_capacity: 128,
        }
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Vec::new())),
            channel_capacity: cap.max(1),
        }
    }

    /// 订阅所有事件。
    pub async fn subscribe(&self) -> EventSubscription {
        self.subscribe_impl(None).await
    }

    /// 订阅指定 topic。
    pub async fn subscribe_topic(&self, topic: impl Into<String>) -> EventSubscription {
        self.subscribe_impl(Some(topic.into())).await
    }

    async fn subscribe_impl(&self, filter: Option<String>) -> EventSubscription {
        let (tx, rx) = async_channel::bounded::<EventEnvelope>(self.channel_capacity);
        let mut guard = self.inner.lock().await;
        guard.push(tx);
        EventSubscription { rx, filter }
    }

    /// 发布一条事件。若某订阅者 channel 已关闭会被清理。
    ///
    /// 返回**成功送达**的订阅者数（用于测试断言）。已关闭的订阅者不算。
    pub async fn publish(&self, env: EventEnvelope) -> usize {
        let mut guard = self.inner.lock().await;
        // 先做一次 fan-out 尝试；收集失败索引
        let mut delivered = 0usize;
        let mut to_remove = Vec::new();
        for (idx, tx) in guard.iter().enumerate() {
            match tx.try_send(env.clone()) {
                Ok(()) => delivered += 1,
                Err(async_channel::TrySendError::Full(_)) => {
                    // 满了不清理，保留；调用方可以 backpressure
                }
                Err(async_channel::TrySendError::Closed(_)) => {
                    to_remove.push(idx);
                }
            }
        }
        // 逆序删除
        for idx in to_remove.into_iter().rev() {
            guard.remove(idx);
        }
        delivered
    }

    /// 当前存活订阅者数量（含 filter 未清理的）。
    pub async fn subscriber_count(&self) -> usize {
        self.inner.lock().await.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::action::ActionKind;
    use crate::agent::action::CandidateAction;

    #[tokio::test]
    async fn publish_fanout_to_all_subscribers() {
        let bus = EventBus::new();
        let s1 = bus.subscribe().await;
        let s2 = bus.subscribe().await;
        let env = EventEnvelope::new("e1", "test.topic").at_tick(1);
        let n = bus.publish(env.clone()).await;
        assert_eq!(n, 2);
        assert_eq!(s1.recv().await.unwrap().id, "e1");
        assert_eq!(s2.recv().await.unwrap().id, "e1");
    }

    #[tokio::test]
    async fn topic_filter_drops_non_matching() {
        let bus = EventBus::new();
        let sub = bus.subscribe_topic("world.tick").await;
        let _ = bus
            .publish(EventEnvelope::new("a", "other.topic"))
            .await;
        assert!(sub.try_recv().is_none());
        let _ = bus.publish(EventEnvelope::new("b", "world.tick")).await;
        let got = sub.recv().await.unwrap();
        assert_eq!(got.id, "b");
    }

    #[tokio::test]
    async fn dropped_subscriber_is_cleaned_up() {
        let bus = EventBus::new();
        {
            let _s = bus.subscribe().await;
            assert_eq!(bus.subscriber_count().await, 1);
            // sub goes out of scope here → rx drop → channel closed
        }
        // 一次 publish 会清掉已关闭的 sender
        let _ = bus.publish(EventEnvelope::new("x", "t")).await;
        assert_eq!(bus.subscriber_count().await, 0);
    }

    #[tokio::test]
    async fn agent_turn_request_and_completed_flow() {
        let bus = EventBus::new();
        let sub_req = bus.subscribe_topic(AgentTurnRequest::TOPIC).await;
        let sub_done = bus.subscribe_topic(AgentTurnCompleted::TOPIC).await;

        let req = AgentTurnRequest {
            turn_id: "t1".into(),
            actor: "hero".into(),
            tick: 3,
            perception: Perception::default(),
            note: "test".into(),
        };
        bus.publish(req.envelope()).await;

        let got = sub_req.recv().await.unwrap();
        let back: AgentTurnRequest = got.parse_payload().unwrap();
        assert_eq!(back.turn_id, "t1");
        assert_eq!(back.actor, "hero");

        let done = AgentTurnCompleted {
            turn_id: "t1".into(),
            actor: "hero".into(),
            tick: 3,
            status: AgentTurnStatus::Ok,
            action: Some(AgentAction::new(
                "hero",
                CandidateAction::new("a", ActionKind::Wait),
            )),
            error: String::new(),
        };
        bus.publish(done.envelope()).await;
        let got = sub_done.recv().await.unwrap();
        let back: AgentTurnCompleted = got.parse_payload().unwrap();
        assert_eq!(back.status, AgentTurnStatus::Ok);
    }

    #[tokio::test]
    async fn envelope_payload_roundtrip_preserves_json() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Inner {
            value: i32,
            label: String,
        }
        let payload = Inner {
            value: 42,
            label: "hi".into(),
        };
        let env = EventEnvelope::new("id", "topic").with_payload(&payload);
        let back: Inner = env.parse_payload().unwrap();
        assert_eq!(back, payload);
    }
}
