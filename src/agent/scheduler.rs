//! AgentScheduler —— Phase 4.1 #08 异步调度器。
//!
//! 让 Coding Agent 推理**不阻塞 Tick**：调用方在系统里通过 `spawn` 提交
//! 一个 `run_character_turn` future 到 tokio runtime，得到
//! `TurnJobHandle`；下游系统每 Tick 通过 `try_take()` 检查是否
//! 有已完成的结果，无就返回，跳过等待。
//!
//! 两种构造姿势：
//! - [`AgentScheduler::current`]：借用当前 tokio 上下文的 `Handle`。ECS
//!   系统 / async 测试里推荐这种，避免嵌套 runtime。
//! - [`AgentScheduler::owned`]：自建一个多线程 tokio runtime，适合 CLI /
//!   同步 caller。owned runtime 只能从**非 async** 上下文里 Drop。

use std::sync::Arc;

use tokio::runtime::{Builder, Handle, Runtime};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::character_agent::{CharacterTurnError, CharacterTurnOutcome};

#[derive(Debug, thiserror::Error)]
pub enum SchedulerError {
    #[error("调度器已关闭")]
    Closed,
    #[error("构建 tokio runtime 失败：{0}")]
    Runtime(#[from] std::io::Error),
    #[error("当前不在 tokio 上下文里")]
    NoTokioContext,
}

/// 已提交任务的句柄。可以 `try_take()` 非阻塞取回结果，也可以
/// `.await_result()` 在 async 上下文里等待。丢弃 handle 不会取消任务，
/// 但结果会被静默丢弃。
pub struct TurnJobHandle {
    rx: Option<oneshot::Receiver<Result<CharacterTurnOutcome, CharacterTurnError>>>,
    _join: JoinHandle<()>,
}

impl TurnJobHandle {
    /// 非阻塞尝试取结果。
    pub fn try_take(
        &mut self,
    ) -> Result<Option<Result<CharacterTurnOutcome, CharacterTurnError>>, SchedulerError> {
        let rx = match self.rx.as_mut() {
            Some(r) => r,
            None => return Err(SchedulerError::Closed),
        };
        match rx.try_recv() {
            Ok(res) => {
                self.rx = None;
                Ok(Some(res))
            }
            Err(oneshot::error::TryRecvError::Empty) => Ok(None),
            Err(oneshot::error::TryRecvError::Closed) => {
                self.rx = None;
                Err(SchedulerError::Closed)
            }
        }
    }

    /// 在 async 上下文里等待任务完成。
    pub async fn await_result(mut self) -> Result<CharacterTurnOutcome, CharacterTurnError> {
        let rx = self.rx.take().expect("handle awaited twice");
        rx.await
            .unwrap_or(Err(CharacterTurnError::BadResponse(
                "sender dropped".into(),
            )))
    }

    /// 任务是否仍在执行。
    pub fn is_pending(&self) -> bool {
        self.rx.is_some()
    }
}

/// tokio 上下文承载体，两种形态。
enum Ctx {
    /// 借用当前 tokio 上下文。
    Borrowed(Handle),
    /// 自己拥有一个 runtime。
    Owned(Arc<Runtime>),
}

impl Ctx {
    fn handle(&self) -> Handle {
        match self {
            Ctx::Borrowed(h) => h.clone(),
            Ctx::Owned(rt) => rt.handle().clone(),
        }
    }
}

/// Agent 异步调度器。
pub struct AgentScheduler {
    ctx: Ctx,
}

impl AgentScheduler {
    /// 借用当前 tokio 上下文 —— 推荐：ECS 系统 / `#[tokio::test]` 场景。
    pub fn current() -> Result<Self, SchedulerError> {
        let handle = Handle::try_current().map_err(|_| SchedulerError::NoTokioContext)?;
        Ok(Self {
            ctx: Ctx::Borrowed(handle),
        })
    }

    /// 从给定 Handle 构造。
    pub fn from_handle(h: Handle) -> Self {
        Self {
            ctx: Ctx::Borrowed(h),
        }
    }

    /// 自建多线程 runtime。**必须**从非 async 上下文构造，Drop 时也要在
    /// 非 async 上下文（否则触发 tokio "cannot drop runtime in async"）。
    pub fn owned() -> Result<Self, SchedulerError> {
        let rt = Builder::new_multi_thread()
            .enable_all()
            .thread_name("akasha-agent")
            .build()?;
        Ok(Self {
            ctx: Ctx::Owned(Arc::new(rt)),
        })
    }

    /// 指定 owned runtime 的 worker 线程数。0 走默认。
    pub fn owned_with_workers(n: usize) -> Result<Self, SchedulerError> {
        let mut b = Builder::new_multi_thread();
        b.enable_all().thread_name("akasha-agent");
        if n > 0 {
            b.worker_threads(n);
        }
        Ok(Self {
            ctx: Ctx::Owned(Arc::new(b.build()?)),
        })
    }

    /// 提交一个 turn future，立刻返回 handle。
    pub fn spawn_turn<F>(&self, fut: F) -> TurnJobHandle
    where
        F: std::future::Future<Output = Result<CharacterTurnOutcome, CharacterTurnError>>
            + Send
            + 'static,
    {
        let (tx, rx) = oneshot::channel();
        let join = self.ctx.handle().spawn(async move {
            let res = fut.await;
            let _ = tx.send(res);
        });
        TurnJobHandle {
            rx: Some(rx),
            _join: join,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_outcome() -> CharacterTurnOutcome {
        CharacterTurnOutcome {
            perception: crate::agent::Perception::default(),
            candidates: Vec::new(),
            action: crate::agent::AgentAction::new(
                "hero",
                crate::agent::CandidateAction::new("wait", crate::agent::ActionKind::Wait),
            ),
        }
    }

    #[tokio::test]
    async fn borrowed_scheduler_runs_task() {
        let sched = AgentScheduler::current().unwrap();
        let mut handle = sched.spawn_turn(async {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            Ok(stub_outcome())
        });
        // 立刻 try_take 应该未完成
        let _ = handle.try_take().unwrap();
        // 在 async 上下文里等它
        let out = handle.await_result().await.unwrap();
        assert_eq!(out.action.actor, "hero");
    }

    #[tokio::test]
    async fn borrowed_scheduler_try_take_after_completion() {
        let sched = AgentScheduler::current().unwrap();
        let mut handle = sched.spawn_turn(async { Ok(stub_outcome()) });
        // 轮询直到拿到结果
        loop {
            if let Some(res) = handle.try_take().unwrap() {
                assert!(res.is_ok());
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        // 再问一次应报 Closed
        let err = handle.try_take().unwrap_err();
        assert!(matches!(err, SchedulerError::Closed));
    }

    #[test]
    fn owned_scheduler_runs_task_from_sync_context() {
        let sched = AgentScheduler::owned_with_workers(2).unwrap();
        let mut handle = sched.spawn_turn(async {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            Ok(stub_outcome())
        });
        // 用 std::thread::sleep + try_take 轮询（同步上下文）
        let out = loop {
            match handle.try_take().unwrap() {
                Some(res) => break res.unwrap(),
                None => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        };
        assert_eq!(out.action.actor, "hero");
    }

    #[test]
    fn current_outside_tokio_returns_err() {
        assert!(matches!(
            AgentScheduler::current(),
            Err(SchedulerError::NoTokioContext)
        ));
    }

    #[tokio::test]
    async fn many_turns_in_parallel_via_borrowed() {
        let sched = AgentScheduler::current().unwrap();
        let mut handles: Vec<_> = (0..8)
            .map(|i| {
                sched.spawn_turn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    let mut o = stub_outcome();
                    o.action.actor = format!("hero-{i}");
                    Ok(o)
                })
            })
            .collect();
        let mut names = Vec::new();
        while let Some(h) = handles.pop() {
            names.push(h.await_result().await.unwrap().action.actor);
        }
        assert_eq!(names.len(), 8);
    }
}
