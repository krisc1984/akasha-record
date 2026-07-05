//! `ingest` — 监听世界 `inbox/` 目录，把 Coding Agent 落盘的产物转换为 ECS 事件。
//!
//! 触发的事件：
//! - [`ResponseReady`]  —— `inbox/response.txt` 有新内容
//! - [`PendingLoreLine`] —— `inbox/pending_lore.jsonl` 追加了一行
//!
//! notify watcher 运行在后台线程，通过 `crossbeam`-style unbounded channel
//! 把事件送入 ECS 主循环。系统 [`drain_ingest_events`] 每帧读取通道。
//!
//! # Wasm 兼容性
//!
//! 浏览器没有文件系统，watcher / 读文件路径不可用。wasm 下 `IngestChannel`
//! 退化为空 resource，`drain_ingest_events` 每帧检查通道后立即返回（不会
//! 触发任何消息）。`on_world_loaded` 也变成 no-op。整体对外接口（`Plugin`、
//! `Resource`、两个 `Message`）在两个 target 上保持一致。

use std::path::{Path, PathBuf};

use bevy::prelude::*;

/// Coding Agent 写回 `inbox/response.txt` 的通知。
#[derive(Message, Debug, Clone)]
pub struct ResponseReady {
    pub world_dir: PathBuf,
    pub text: String,
}

/// `inbox/pending_lore.jsonl` 新增一行的通知（一次 flush 可能触发多个）。
#[derive(Message, Debug, Clone)]
pub struct PendingLoreLine {
    pub world_dir: PathBuf,
    pub json: serde_json::Value,
}

// ── Desktop 实现：notify + std::sync::mpsc ─────────────────────────────
#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
    use std::sync::{Arc, Mutex};

    use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

    /// 内部事件：notify 回调 → Bevy 主循环的桥梁。
    pub(crate) enum IngestSignal {
        Response { world_dir: PathBuf, path: PathBuf },
        LoreAppend { world_dir: PathBuf, path: PathBuf },
    }

    pub(crate) struct IngestChannelInner {
        pub rx: Mutex<Receiver<IngestSignal>>,
        pub tx: Sender<IngestSignal>,
        pub watcher: Option<Arc<Mutex<RecommendedWatcher>>>,
        pub watched_dir: Option<PathBuf>,
        pub lore_cursor: Mutex<u64>,
    }

    impl IngestChannelInner {
        pub fn new() -> Self {
            let (tx, rx) = mpsc::channel();
            Self {
                rx: Mutex::new(rx),
                tx,
                watcher: None,
                watched_dir: None,
                lore_cursor: Mutex::new(0),
            }
        }

        pub fn watch(&mut self, world_dir: &Path) -> notify::Result<()> {
            let inbox = world_dir.join("inbox");
            std::fs::create_dir_all(&inbox).ok();
            let tx = self.tx.clone();
            let dir_for_cb = world_dir.to_path_buf();
            let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if let Ok(event) = res {
                    if matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                        for path in event.paths {
                            let filename = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                            match filename {
                                "response.txt" => {
                                    let _ = tx.send(IngestSignal::Response {
                                        world_dir: dir_for_cb.clone(),
                                        path,
                                    });
                                }
                                "pending_lore.jsonl" => {
                                    let _ = tx.send(IngestSignal::LoreAppend {
                                        world_dir: dir_for_cb.clone(),
                                        path,
                                    });
                                }
                                _ => {}
                            }
                        }
                    }
                }
            })?;
            watcher.watch(&inbox, RecursiveMode::NonRecursive)?;
            self.watcher = Some(Arc::new(Mutex::new(watcher)));
            self.watched_dir = Some(world_dir.to_path_buf());
            *self.lore_cursor.lock().unwrap() = 0;
            Ok(())
        }

        pub fn stop(&mut self) {
            self.watcher = None;
            self.watched_dir = None;
        }

        pub fn try_recv_all(&self) -> Vec<IngestSignal> {
            let rx_guard = self.rx.lock().unwrap();
            let mut out = Vec::new();
            loop {
                match rx_guard.try_recv() {
                    Ok(s) => out.push(s),
                    Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
                }
            }
            out
        }
    }

    pub(crate) fn read_new_lines(path: &Path, cursor: &mut u64) -> Vec<String> {
        use std::io::{BufRead, BufReader, Seek, SeekFrom};
        let Ok(mut file) = std::fs::File::open(path) else {
            return Vec::new();
        };
        let len = match file.metadata().map(|m| m.len()) {
            Ok(l) => l,
            Err(_) => return Vec::new(),
        };
        if len < *cursor {
            *cursor = 0;
        }
        if file.seek(SeekFrom::Start(*cursor)).is_err() {
            return Vec::new();
        }
        let reader = BufReader::new(&mut file);
        let mut out = Vec::new();
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
        *cursor = len;
        out
    }
}

// ── Wasm 实现：空 stub（没有文件系统）────────────────────────────────
#[cfg(target_arch = "wasm32")]
mod platform {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    pub(crate) enum IngestSignal {
        Response { world_dir: PathBuf, path: PathBuf },
        LoreAppend { world_dir: PathBuf, path: PathBuf },
    }

    /// 永远空的占位 — wasm 下没有 notify，没有 inbox。
    pub(crate) struct IngestChannelInner {
        /// 占位字段，保持和 desktop 一样的字段集，避免 `drain_ingest_events`
        /// 拆成两套实现。
        pub lore_cursor: Mutex<u64>,
    }
    impl IngestChannelInner {
        pub fn new() -> Self {
            Self { lore_cursor: Mutex::new(0) }
        }
        pub fn watch(&mut self, _world_dir: &Path) -> Result<(), &'static str> { Ok(()) }
        pub fn stop(&mut self) {}
        pub fn try_recv_all(&self) -> Vec<IngestSignal> { Vec::new() }
    }

    pub(crate) fn read_new_lines(_path: &Path, _cursor: &mut u64) -> Vec<String> {
        Vec::new()
    }
}

/// Bevy `Resource`：持有后台 watcher 与读取 endpoint（wasm 下为空）。
#[derive(Resource)]
pub struct IngestChannel {
    inner: platform::IngestChannelInner,
}

impl Default for IngestChannel {
    fn default() -> Self {
        Self { inner: platform::IngestChannelInner::new() }
    }
}

impl IngestChannel {
    /// 开始监视一个世界目录的 `inbox/`。wasm 下永远是 no-op。
    #[cfg(not(target_arch = "wasm32"))]
    pub fn watch(&mut self, world_dir: impl AsRef<Path>) -> notify::Result<()> {
        self.inner.watch(world_dir.as_ref())
    }
    #[cfg(target_arch = "wasm32")]
    pub fn watch(&mut self, world_dir: impl AsRef<Path>) -> Result<(), &'static str> {
        self.inner.watch(world_dir.as_ref())
    }

    pub fn stop(&mut self) {
        self.inner.stop();
    }
}

/// Bevy 系统：每帧排空通道，转成 ECS 消息。
pub fn drain_ingest_events(
    channel: ResMut<IngestChannel>,
    mut response_writer: MessageWriter<ResponseReady>,
    mut lore_writer: MessageWriter<PendingLoreLine>,
) {
    let signals = channel.inner.try_recv_all();
    for sig in signals {
        match sig {
            platform::IngestSignal::Response { world_dir, path } => {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    response_writer.write(ResponseReady { world_dir, text });
                }
            }
            platform::IngestSignal::LoreAppend { world_dir, path } => {
                let mut cursor = channel.inner.lore_cursor.lock().expect("lore_cursor poisoned");
                let new_lines = platform::read_new_lines(&path, &mut cursor);
                drop(cursor);
                for line in new_lines {
                    match serde_json::from_str::<serde_json::Value>(&line) {
                        Ok(value) => {
                            lore_writer.write(PendingLoreLine {
                                world_dir: world_dir.clone(),
                                json: value,
                            });
                        }
                        Err(e) => {
                            tracing::warn!(target: "akasha::ingest", %line, ?e, "pending_lore.jsonl 行解析失败");
                        }
                    }
                }
            }
        }
    }
}

/// Bevy 插件：注册资源、消息与系统。
pub struct IngestPlugin;

impl Plugin for IngestPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<IngestChannel>()
            .add_message::<ResponseReady>()
            .add_message::<PendingLoreLine>()
            .add_systems(Update, drain_ingest_events)
            .add_systems(Update, on_world_loaded);
    }
}

/// 当 `WorldLoaded` 消息触发时，自动开始 watch 该世界的 inbox。
/// wasm 下为 no-op。
fn on_world_loaded(
    #[cfg(not(target_arch = "wasm32"))] mut loaded: MessageReader<crate::session::WorldLoaded>,
    #[cfg(target_arch = "wasm32")] mut loaded: MessageReader<crate::session::WorldLoaded>,
    mut unloaded: MessageReader<crate::session::WorldUnloaded>,
    #[cfg(not(target_arch = "wasm32"))] current: Res<crate::session::CurrentWorld>,
    #[cfg(target_arch = "wasm32")] _current: Res<crate::session::CurrentWorld>,
    mut ingest: ResMut<IngestChannel>,
) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        for _ in loaded.read() {
            if let Some(paths) = current.paths() {
                if let Err(e) = ingest.watch(paths.root()) {
                    tracing::error!(target: "akasha::ingest", ?e, "notify watcher 启动失败");
                } else {
                    tracing::info!(target: "akasha::ingest", dir = %paths.root().display(), "inbox watcher started");
                }
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        // wasm 下没有文件系统，loaded 永远不处理
        for _ in loaded.read() {}
    }
    for _ in unloaded.read() {
        ingest.stop();
        tracing::info!(target: "akasha::ingest", "inbox watcher stopped");
    }
}
