//! 子进程通用运行器 —— OpenCode / Claude Code / Aider 等 CLI 后端共享。
//!
//! 提供两种运行模式：
//! - [`run_command`]：一次性执行 CLI，捕获 stdout。
//! - [`run_with_prompt_stdin`]：将 prompt 通过 stdin 送入并读取 stdout。
//!
//! 所有函数都遵守超时；超时后子进程会被 kill。

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use super::backend::BackendError;

/// 运行一条 CLI 命令，将 stdout 捕获返回。
///
/// - `program`：可执行文件名（依赖 `PATH`）或绝对路径。
/// - `args`：命令行参数。
/// - `cwd`：工作目录（一般是世界目录）。
/// - `env`：附加环境变量。
/// - `timeout_secs`：0 表示不限。
pub async fn run_command(
    program: &str,
    args: &[String],
    cwd: &Path,
    env: &std::collections::BTreeMap<String, String>,
    timeout_secs: u64,
) -> Result<String, BackendError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (k, v) in env {
        cmd.env(k, v);
    }

    let child = cmd.spawn().map_err(BackendError::Io)?;
    wait_child(child, timeout_secs).await
}

/// 运行 CLI，并将 `prompt` 通过 stdin 写入子进程。
pub async fn run_with_prompt_stdin(
    program: &str,
    args: &[String],
    cwd: &Path,
    env: &std::collections::BTreeMap<String, String>,
    prompt: &str,
    timeout_secs: u64,
) -> Result<String, BackendError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (k, v) in env {
        cmd.env(k, v);
    }

    let mut child = cmd.spawn().map_err(BackendError::Io)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(prompt.as_bytes())
            .await
            .map_err(BackendError::Io)?;
        stdin.flush().await.map_err(BackendError::Io)?;
        // drop stdin → EOF
    }
    wait_child(child, timeout_secs).await
}

async fn wait_child(child: tokio::process::Child, timeout_secs: u64) -> Result<String, BackendError> {
    let wait = async move {
        let out = child.wait_with_output().await.map_err(BackendError::Io)?;
        if !out.status.success() {
            let code = out.status.code().unwrap_or(-1);
            let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
            tracing::warn!(target: "akasha::agent", %code, %stderr, "coding agent CLI exited non-zero");
            return Err(BackendError::ExitStatus(code));
        }
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        Ok::<String, BackendError>(stdout)
    };

    if timeout_secs == 0 {
        wait.await
    } else {
        match tokio::time::timeout(Duration::from_secs(timeout_secs), wait).await {
            Ok(result) => result,
            Err(_) => Err(BackendError::Timeout(timeout_secs)),
        }
    }
}

/// 便捷函数：确保 `inbox/response.txt` 已被 backend 写入并返回内容。
pub async fn read_response_txt(world_dir: &Path) -> Result<String, BackendError> {
    let path = world_dir.join("inbox").join("response.txt");
    tokio::fs::read_to_string(&path).await.map_err(BackendError::Io)
}
