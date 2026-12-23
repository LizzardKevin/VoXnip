//! Private, offline llama.cpp instance. The executable path and the peer
//! belong to this installation. No address, proxy, URL or model from a job.
use crate::compact::MODEL;
use serde_json::Value;
use std::{
    env,
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpStream},
    os::windows::process::CommandExt,
    path::{Component, Path, PathBuf, Prefix},
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::ERROR_INSUFFICIENT_BUFFER,
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCP_STATE_ESTAB, MIB_TCP_STATE_LISTEN,
        TCP_TABLE_OWNER_PID_ALL,
    },
    Networking::WinSock::AF_INET,
    System::Threading::CREATE_NO_WINDOW,
};

// The host terminates the session at 240s. Reserve time for CPU recovery and
// for the plugin to deliver a specific error before the host deadline.
const TOTAL: Duration = Duration::from_secs(230);
const FIRST_GPU: Duration = Duration::from_secs(110);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Runtime,
    Startup,
    Connection,
    Timeout,
    Interrupted,
    InvalidReply,
}

type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    fn code(self) -> &'static str {
        match self {
            Self::Runtime => "runtime",
            Self::Startup => "startup",
            Self::Connection => "connection",
            Self::Timeout => "timeout",
            Self::Interrupted | Self::InvalidReply => "inference",
        }
    }

    fn io(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Self::Timeout,
            io::ErrorKind::InvalidData => Self::InvalidReply,
            _ => Self::Interrupted,
        }
    }

    fn at_startup(self) -> Self {
        match self {
            Self::Interrupted | Self::InvalidReply => Self::Startup,
            other => other,
        }
    }

    fn from_exit(status: ExitStatus) -> Self {
        // Missing, incompatible, or uninitializable Windows runtime libraries.
        match status.code().map(|code| code as u32) {
            Some(0xc0000135 | 0xc0000139 | 0xc000007b | 0xc0000142) => Self::Runtime,
            _ => Self::Startup,
        }
    }

    fn recoverable(self) -> bool {
        matches!(self, Self::Startup | Self::Interrupted | Self::Timeout)
    }
}

fn remaining(deadline: Instant) -> Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|v| !v.is_zero())
        .ok_or(Failure::Timeout)
}

pub struct Engine {
    cpu: bool,
    server: Option<Server>,
}

impl Engine {
    pub fn new(cpu: bool) -> Self {
        Self { cpu, server: None }
    }

    pub fn infer(
        &mut self,
        context: usize,
        request: &Value,
    ) -> std::result::Result<Value, &'static str> {
        let vision = env::var_os("VOXNIP_AGENT_VISION")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        if request["messages"][1]["content"].is_array() != vision.is_some() {
            return Err("missing");
        }
        let model = PathBuf::from(env::var_os("VOXNIP_AGENT_MODEL").ok_or("missing")?);
        if !local_path(&model)
            || !model.is_file()
            || vision
                .as_ref()
                .is_some_and(|p| !local_path(p) || !p.is_file())
        {
            return Err("missing");
        }
        let exe = env::current_exe().map_err(|_| "runtime")?;
        let runtime = exe
            .ancestors()
            .nth(3)
            .ok_or("runtime")?
            .join("resources/llama/llama-server.exe");
        if !local_path(&runtime) || !runtime.is_file() {
            return Err("runtime");
        }
        if self.server.as_ref().is_some_and(|s| s.context < context) {
            self.server = None;
        }
        let started = Instant::now();
        loop {
            let first_gpu = self.server.is_none() && !self.cpu;
            let deadline = started + if first_gpu { FIRST_GPU } else { TOTAL };
            let result = (|| {
                if self.server.is_none() {
                    self.server = Some(Server::start(
                        &runtime,
                        &model,
                        vision.as_deref(),
                        context,
                        self.cpu,
                        deadline,
                    )?);
                }
                let server = self.server.as_mut().ok_or(Failure::Startup)?;
                match server.exchange(Some(request), deadline)? {
                    (200, value) => Ok(value),
                    _ => Err(Failure::Interrupted),
                }
            })();
            match result {
                // Semantic checks happen after this return. A completed response
                // is never resubmitted just because it fails a text constraint.
                Ok(value) => return Ok(value),
                Err(error) => {
                    self.server = None;
                    if !first_gpu || !error.recoverable() {
                        return Err(error.code());
                    }
                    self.cpu = true;
                }
            }
        }
    }
}

fn local_path(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
}

struct Server {
    child: Child,
    context: usize,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn start(
        runtime: &Path,
        model: &Path,
        vision: Option<&Path>,
        context: usize,
        cpu: bool,
        deadline: Instant,
    ) -> Result<Self> {
        let mut cmd = Command::new(runtime);
        cmd.current_dir(runtime.parent().ok_or(Failure::Runtime)?)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env_clear()
            .arg("-m")
            .arg(model)
            .args([
                "--alias",
                MODEL,
                "--host",
                "127.0.0.1",
                "--port",
                "0",
                "--offline",
                "--cors-origins",
                "localhost",
                "--no-cors-credentials",
                "--no-ui",
                "--no-ui-mcp-proxy",
                "--no-agent",
                "--no-slots",
                "--no-cache-prompt",
                "--no-cache-idle-slots",
                "-cram",
                "0",
                "--no-context-shift",
                "--reasoning",
                "off",
                "--jinja",
                "--log-disable",
                "-np",
                "1",
                "-t",
                "6",
                "-tb",
                "6",
                "--threads-http",
                "2",
                "--prio",
                "-1",
                "-c",
            ])
            .arg(context.to_string());
        if let Some(projector) = vision {
            cmd.arg("--mmproj")
                .arg(projector)
                .args(["--image-max-tokens", "2048"]);
            if cpu {
                cmd.arg("--no-mmproj-offload");
            }
        } else {
            cmd.arg("--no-mmproj");
        }
        // Do not inherit LLAMA_ARG_*, model URLs, GPU library overrides, etc.
        for key in [
            "SystemRoot",
            "WINDIR",
            "TEMP",
            "TMP",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
            "PROGRAMDATA",
        ] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        if cpu {
            // --device none disables offload but this build still enumerates
            // Vulkan adapters at startup. Keep broken drivers out of recovery.
            cmd.env("VK_LOADER_DRIVERS_DISABLE", "*")
                .args(["-ngl", "0", "--device", "none"]);
        } else {
            cmd.args(["-ngl", "99"]);
        }
        let child = cmd.spawn().map_err(|_| Failure::Runtime)?;
        let mut server = Self {
            child,
            context,
            port: 0,
        };
        loop {
            remaining(deadline)?;
            if let Some(status) = server.child.try_wait().map_err(|_| Failure::Runtime)? {
                return Err(Failure::from_exit(status));
            }
            if server.port == 0 {
                if let Some(row) = tcp_row(server.child.id(), |row| {
                    row.dwState == MIB_TCP_STATE_LISTEN as u32
                })? {
                    server.port = port(row.dwLocalPort);
                }
            }
            if server.port != 0 {
                match server
                    .exchange(None, deadline)
                    .map_err(Failure::at_startup)?
                {
                    (503, _) => {}
                    (200, value) if valid_model(&value) => return Ok(server),
                    (200, _) => return Err(Failure::Connection),
                    _ => return Err(Failure::Startup),
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn exchange(&mut self, request: Option<&Value>, deadline: Instant) -> Result<(u16, Value)> {
        let addr = (Ipv4Addr::LOCALHOST, self.port).into();
        let mut socket =
            TcpStream::connect_timeout(&addr, remaining(deadline)?.min(Duration::from_secs(5)))
                .map_err(Failure::io)?;
        let local_port = socket.local_addr().map_err(|_| Failure::Connection)?.port();
        // Check the *established* connection, not just the listening port.
        // This same socket receives the request. No reconnect or redirect.
        let owned = owned_connection(self.child.id(), self.port, local_port)?;
        if let Some(status) = self.child.try_wait().map_err(|_| Failure::Runtime)? {
            return Err(if request.is_none() {
                Failure::from_exit(status)
            } else {
                Failure::Interrupted
            });
        }
        if !owned {
            return Err(Failure::Connection);
        }
        let (route, body) = match request {
            Some(data) => ("POST /v1/chat/completions", data.to_string()),
            None => ("GET /v1/models", String::new()),
        };
        socket
            .set_write_timeout(Some(remaining(deadline)?.min(Duration::from_secs(10))))
            .map_err(Failure::io)?;
        write!(socket,"{route} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",self.port,body.len()).map_err(Failure::io)?;
        let mut response = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            socket
                .set_read_timeout(Some(remaining(deadline)?))
                .map_err(Failure::io)?;
            let count = socket.read(&mut chunk).map_err(Failure::io)?;
            if count == 0 {
                break;
            }
            if response.len() + count > 1024 * 1024 {
                return Err(Failure::InvalidReply);
            }
            response.extend_from_slice(&chunk[..count]);
        }
        parse_response(std::str::from_utf8(&response).map_err(|_| Failure::InvalidReply)?)
    }
}

fn valid_model(value: &Value) -> bool {
    let model = &value["data"][0];
    model["id"] == MODEL && model["meta"]["n_params"].as_u64() == Some(4_205_751_296)
}

fn parse_response(response: &str) -> Result<(u16, Value)> {
    let (header, body) = response
        .split_once("\r\n\r\n")
        .ok_or(Failure::Interrupted)?;
    let mut lines = header.lines();
    let status = match lines.next().and_then(|line| line.split_whitespace().nth(1)) {
        Some("200") => 200,
        Some("503") => 503,
        Some("500" | "502" | "504") => return Err(Failure::Interrupted),
        _ => return Err(Failure::InvalidReply),
    };
    let size = lines.find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key.eq_ignore_ascii_case("content-length") {
            value.trim().parse::<usize>().ok()
        } else {
            None
        }
    });
    let size = size.ok_or(Failure::InvalidReply)?;
    if body.len() < size {
        return Err(Failure::Interrupted);
    }
    if body.len() > size {
        return Err(Failure::InvalidReply);
    }
    Ok((
        status,
        serde_json::from_str(body).map_err(|_| Failure::InvalidReply)?,
    ))
}

fn port(n: u32) -> u16 {
    u16::from_be(n as u16)
}
const LOCALHOST: u32 = u32::from_ne_bytes(Ipv4Addr::LOCALHOST.octets());

fn owned_connection(pid: u32, server: u16, client: u16) -> Result<bool> {
    Ok(tcp_row(pid, |row| {
        row.dwState == MIB_TCP_STATE_ESTAB as u32
            && row.dwRemoteAddr == LOCALHOST
            && port(row.dwLocalPort) == server
            && port(row.dwRemotePort) == client
    })?
    .is_some())
}

fn tcp_row(
    pid: u32,
    predicate: impl Fn(&MIB_TCPROW_OWNER_PID) -> bool,
) -> Result<Option<MIB_TCPROW_OWNER_PID>> {
    let mut table = vec![0u32; 4096];
    loop {
        let mut size = (table.len() * 4) as u32;
        // MIB_TCPTABLE_OWNER_PID is one DWORD count followed by rows of DWORDs.
        // The buffer is DWORD-aligned and its byte capacity is passed to Windows.
        let code = unsafe {
            GetExtendedTcpTable(
                table.as_mut_ptr().cast(),
                &mut size,
                0,
                AF_INET as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if code == ERROR_INSUFFICIENT_BUFFER {
            table.resize((size as usize).div_ceil(4), 0);
            continue;
        }
        if code != 0 {
            return Err(Failure::Connection);
        }
        let count = table[0] as usize;
        if count > (table.len() - 1) * 4 / size_of::<MIB_TCPROW_OWNER_PID>() {
            return Err(Failure::Connection);
        }
        // All fields are DWORDs. Bound checked above before creating this view.
        let rows = unsafe {
            std::slice::from_raw_parts(table[1..].as_ptr().cast::<MIB_TCPROW_OWNER_PID>(), count)
        };
        return Ok(rows
            .iter()
            .copied()
            .find(|row| row.dwOwningPid == pid && row.dwLocalAddr == LOCALHOST && predicate(row)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::os::windows::process::ExitStatusExt;

    #[test]
    fn startup_disconnect_and_timeout_allow_cpu_but_unverified_peers_do_not() {
        let reset = Failure::io(io::Error::from(io::ErrorKind::ConnectionReset));
        assert_eq!(reset.at_startup().code(), "startup");
        assert_eq!(reset.code(), "inference");
        assert!(reset.at_startup().recoverable());
        assert!(reset.recoverable());
        let timeout = remaining(Instant::now()).unwrap_err();
        assert!(timeout.recoverable());
        assert_eq!(timeout.code(), "timeout");
        assert!(!Failure::Connection.recoverable());
        assert!(!Failure::InvalidReply.recoverable());
        assert_eq!(
            Failure::from_exit(ExitStatus::from_raw(0xc0000135)).code(),
            "runtime"
        );
        assert_eq!(
            Failure::from_exit(ExitStatus::from_raw(1)).code(),
            "startup"
        );
    }

    #[test]
    fn only_interruptions_may_repeat_inference() {
        for response in [
            "",
            "HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n{",
            "HTTP/1.1 500 Error\r\nContent-Length: 7\r\n\r\nprivate",
        ] {
            assert!(parse_response(response).unwrap_err().recoverable());
        }
        for response in [
            "HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\ninvalid",
            "HTTP/1.1 400 Rejected\r\nContent-Length: 2\r\n\r\n{}",
            "HTTP/1.1 307 Redirect\r\nLocation: /next\r\nContent-Length: 2\r\n\r\n{}",
        ] {
            assert!(!parse_response(response).unwrap_err().recoverable());
        }
    }

    #[test]
    fn verifies_the_peer_of_the_open_socket_before_writing() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let socket = TcpStream::connect(addr).unwrap();
        let (_peer, client) = listener.accept().unwrap();
        assert_eq!(socket.local_addr().unwrap(), client);
        let pid = std::process::id();
        assert!(owned_connection(pid, addr.port(), client.port()).unwrap());
        assert!(!owned_connection(0, addr.port(), client.port()).unwrap());
        assert!(!owned_connection(pid, addr.port(), 0).unwrap());
    }

    #[test]
    fn no_remote_models_redirects_or_truncated_bodies() {
        assert!(local_path(Path::new(r"C:\模型\local.gguf")));
        for path in [
            r"\\server\share\model.gguf",
            "https://example.com/a",
            "relative.gguf",
        ] {
            assert!(!local_path(Path::new(path)));
        }
        for response in [
            "HTTP/1.1 307 Redirect\r\nLocation: /next\r\nContent-Length: 2\r\n\r\n{}",
            "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n{}",
            "HTTP/1.1 500 Error\r\nContent-Length: 7\r\n\r\nprivate",
        ] {
            assert!(parse_response(response).is_err());
        }
        assert!(!valid_model(
            &serde_json::json!({"data":[{"id":MODEL,"meta":{"n_params":100}}]})
        ));
    }
}
