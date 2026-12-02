use super::*;
use std::io::{ErrorKind, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Ready,
    NeedsLogin,
    Network,
    Unavailable,
}

#[derive(Serialize)]
pub(super) struct Connection {
    status: Status,
    pub(super) detail: String,
}

impl Connection {
    fn new(status: Status, detail: impl Into<String>) -> Self {
        Self {
            status,
            detail: detail.into(),
        }
    }
}

pub(super) fn command(path: &Path) -> Command {
    let mut cmd = Command::new(path);
    cmd.env("PATH", build_rich_path())
        .stdin(Stdio::null())
        .kill_on_drop(true);
    cmd
}

fn google_proxy_exception(entry: &str) -> bool {
    let entry = entry.trim().to_ascii_lowercase();
    let domain = entry
        .trim_start_matches("*.")
        .trim_start_matches('.')
        .trim_end_matches(":443")
        .trim_end_matches('.');
    entry == "*"
        || [
            "oauth2.googleapis.com",
            "daily-cloudcode-pa.googleapis.com",
            "cloudcode-pa.googleapis.com",
        ]
        .iter()
        .any(|host| {
            *host == domain
                || host
                    .strip_suffix(domain)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
}

fn system_https_proxy(config: &str) -> Option<String> {
    if config.lines().any(|line| {
        let line = line.trim();
        line == "ProxyAutoConfigEnable : 1"
            || line == "ProxyAutoDiscoveryEnable : 1"
            || line.split_once(" : ").is_some_and(|(key, value)| {
                key.parse::<usize>().is_ok() && google_proxy_exception(value)
            })
    }) {
        return None;
    }
    let field = |name| {
        config.lines().find_map(|line| {
            // scutil lists per-interface proxies inside a nested dictionary.
            let line = line.strip_prefix("  ")?;
            let (key, value) = line.split_once(" : ")?;
            (key == name).then_some(value.trim())
        })
    };
    if field("HTTPSEnable")? != "1" {
        return None;
    }
    let host = field("HTTPSProxy")?;
    let port = field("HTTPSPort")?.parse::<u16>().ok()?;
    let host = if host.parse::<Ipv6Addr>().is_ok() {
        format!("[{host}]")
    } else {
        host.into()
    };
    Some(format!("http://{host}:{port}"))
}

fn loopback_proxy(value: &str) -> Option<(String, Vec<SocketAddr>)> {
    let proxy = if value.contains("://") {
        value.to_owned()
    } else {
        format!("http://{value}")
    };
    let url = tauri::Url::parse(&proxy).ok()?;
    let host = url.host_str()?;
    let port = url.port_or_known_default()?;
    let ips = if host.eq_ignore_ascii_case("localhost") {
        vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ]
    } else {
        let ip = host.trim_matches(['[', ']']).parse::<IpAddr>().ok()?;
        if !ip.is_loopback() {
            return None;
        }
        vec![ip]
    };
    Some((
        format!("{host}:{port}"),
        ips.into_iter()
            .map(|ip| SocketAddr::new(ip, port))
            .collect(),
    ))
}

fn env_value(upper: &str, lower: &str) -> Option<String> {
    [upper, lower]
        .iter()
        .find_map(|key| env::var(key).ok().filter(|value| !value.trim().is_empty()))
}

pub(super) async fn agy_proxy_problem() -> Option<Connection> {
    if env_value("NO_PROXY", "no_proxy")
        .is_some_and(|value| value.split(',').any(google_proxy_exception))
    {
        return None;
    }
    let proxy = match env_value("HTTPS_PROXY", "https_proxy") {
        Some(value) => value,
        None => {
            let output = tokio::time::timeout(
                Duration::from_secs(1),
                Command::new("/usr/sbin/scutil")
                    .arg("--proxy")
                    .stdin(Stdio::null())
                    .kill_on_drop(true)
                    .output(),
            )
            .await
            .ok()?
            .ok()?;
            system_https_proxy(&String::from_utf8_lossy(&output.stdout))?
        }
    };
    let (address, sockets) = loopback_proxy(&proxy)?;
    let refused = tokio::task::spawn_blocking(move || {
        sockets.iter().all(|socket| {
            TcpStream::connect_timeout(socket, Duration::from_millis(300))
                .is_err_and(|error| error.kind() == ErrorKind::ConnectionRefused)
        })
    })
    .await
    .ok()?;
    refused.then(|| {
        Connection::new(
            Status::Network,
            format!(
                "Antigravity 的本机 HTTPS 代理 {address} 拒绝连接。恢复代理后再检查连接或派单。"
            ),
        )
    })
}

pub(super) fn failure(engine: &str, diagnostic: &str) -> Option<Connection> {
    let message = diagnostic.to_ascii_lowercase();
    if message.contains("proxyconnect tcp") || message.contains("could not resolve proxy") {
        return Some(Connection::new(
            Status::Network,
            "连接代理失败。请恢复本机网络代理，再在「引擎与本机工具」检查连接。",
        ));
    }
    if message.contains("authentication failed or timed out") {
        return Some(Connection::new(Status::Unavailable, "Antigravity 认证等待超时。请在「引擎与本机工具」检查连接，确认是网络异常还是需要登录。"));
    }
    if [
        "not logged in",
        "not logged into",
        "authentication required",
        "invalid_grant",
        "refresh token has expired",
        "refresh token was revoked",
        "please run \x60codex login\x60",
    ]
    .iter()
    .any(|needle| message.contains(needle))
    {
        let name = if engine == "agy" {
            "Antigravity"
        } else {
            "Codex"
        };
        return Some(Connection::new(
            Status::NeedsLogin,
            format!("{name} 需要重新认证。到「引擎与本机工具」点「去登录」。"),
        ));
    }
    if [
        "no such host",
        "network is unreachable",
        "tls handshake timeout",
        "error sending request",
    ]
    .iter()
    .any(|needle| message.contains(needle))
    {
        return Some(Connection::new(
            Status::Network,
            "引擎连接服务失败。请在「引擎与本机工具」检查连接后重试。",
        ));
    }
    None
}

pub(super) async fn check(engine: &str, custom: &str) -> Connection {
    let Some(path) = resolve_binary(engine, custom) else {
        return Connection::new(
            Status::Unavailable,
            "找不到可执行的 CLI。检查已保存的路径，或清空路径后保存以恢复自动识别。",
        );
    };
    if engine == "agy" {
        if let Some(problem) = agy_proxy_problem().await {
            return problem;
        }
    }
    let args: &[&str] = if engine == "agy" {
        &["models"]
    } else {
        &["login", "status"]
    };
    let output = tokio::time::timeout(
        Duration::from_secs(18),
        command(&path)
            .args(args)
            .current_dir(env::temp_dir())
            .output(),
    )
    .await;
    match output {
        Ok(Ok(output)) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let diagnostic = format!("{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
            if output.status.success() && (engine == "codex" || !stdout.trim().is_empty()) {
                let detail = if engine == "agy" {
                    "Antigravity 已登录，模型列表可读取。"
                } else {
                    "Codex 当前有可用的本地登录凭据。"
                };
                return Connection::new(Status::Ready, detail);
            }
            failure(engine, &diagnostic).unwrap_or_else(|| {
                Connection::new(
                    Status::Unavailable,
                    format!(
                        "CLI 没有确认连接状态（{}）。重新检测版本后再检查。",
                        output.status
                    ),
                )
            })
        }
        Ok(Err(error)) => Connection::new(Status::Unavailable, format!("CLI 无法启动。{error}")),
        Err(_) => Connection::new(
            Status::Unavailable,
            "连接检查超时。确认网络可用后再点「检查连接」。",
        ),
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub(super) async fn open_login(engine: &str, custom: &str) -> Result<(), String> {
    let path = resolve_binary(engine, custom).ok_or("请先设置可执行的 CLI 路径。")?;
    if engine == "agy" {
        if let Some(problem) = agy_proxy_problem().await {
            return Err(problem.detail);
        }
    }
    let args = if engine == "agy" {
        "acp --login"
    } else {
        "login"
    };
    let script = env::temp_dir()
        .join(gen_id("oyster-cli-login"))
        .with_extension("command");
    let text = format!(
        "#!/bin/sh\n/bin/rm -f -- \"$0\"\nexport PATH={}\nexec {} {args}\n",
        shell_quote(&build_rich_path()),
        shell_quote(&path.to_string_lossy())
    );
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(&script)
        .map_err(|error| format!("无法创建终端登录入口。{error}"))?;
    if let Err(error) = file.write_all(text.as_bytes()) {
        let _ = fs::remove_file(&script);
        return Err(format!("无法写入终端登录入口。{error}"));
    }
    drop(file);
    let opened = tokio::time::timeout(
        Duration::from_secs(6),
        Command::new("/usr/bin/open")
            .args(["-a", "Terminal"])
            .arg(&script)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await;
    match opened {
        Ok(Ok(output)) if output.status.success() => Ok(()),
        result => {
            let _ = fs::remove_file(&script);
            let detail = match result {
                Ok(Ok(output)) => String::from_utf8_lossy(&output.stderr).trim().to_owned(),
                Ok(Err(error)) => error.to_string(),
                Err(_) => "打开终端超时。".into(),
            };
            Err(format!("无法打开终端登录。{detail}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_check_targets_only_enabled_loopback_https_proxies() {
        let cfg =
            "<dictionary> {\n  HTTPSEnable : 1\n  HTTPSPort : 60480\n  HTTPSProxy : 127.0.0.1\n}";
        let detected = system_https_proxy(cfg).unwrap();
        assert_eq!(loopback_proxy(&detected).unwrap().0, "127.0.0.1:60480");
        assert!(system_https_proxy(&cfg.replace("Enable : 1", "Enable : 0")).is_none());
        assert!(system_https_proxy(&format!("{cfg}\n  ProxyAutoConfigEnable : 1")).is_none());
        assert!(system_https_proxy(&format!("{cfg}\n  0 : *.googleapis.com")).is_none());
        assert!(loopback_proxy("https://proxy.example.com:443").is_none());
        assert_eq!(
            loopback_proxy("http://[::1]:3128").unwrap().1[0].port(),
            3128
        );
    }

    #[test]
    fn auth_timeout_and_proxy_refusal_do_not_request_login() {
        assert_eq!(
            failure(
                "agy",
                "proxyconnect tcp: dial tcp 127.0.0.1:60480: connection refused"
            )
            .unwrap()
            .status,
            Status::Network
        );
        assert_eq!(
            failure("agy", "authentication failed or timed out")
                .unwrap()
                .status,
            Status::Unavailable
        );
        assert_eq!(
            failure("codex", "Not logged in").unwrap().status,
            Status::NeedsLogin
        );
    }
}
