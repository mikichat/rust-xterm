//! SFTP connection running on its own thread. The UI sends commands and
//! reads replies, so a slow server never freezes the window.

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::sessions::config_dir;

#[derive(Clone, Debug)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub key_file: String,
    pub password: Option<String>,
    /// SSH jump host ("user@host:port", the user and port optional), or empty for a direct connection.
    pub jump: String,
    /// Password for the jump host, when one is known (saved encrypted by the app).
    pub jump_password: Option<String>,
}

impl Target {
    /// Blank user name means "use my Windows user name" (MECHANICS.md).
    pub fn effective_user(&self) -> String {
        if self.user.trim().is_empty() {
            std::env::var("USERNAME").unwrap_or_else(|_| "root".into())
        } else {
            self.user.trim().to_string()
        }
    }
}

/// How long the tunnel waits for its own local connection (see `run_tunnel`).
const TUNNEL_ACCEPT_TIMEOUT: Duration = Duration::from_secs(10);

/// "user@host:port" / "host:port" / "user@host" / "host" → (user, host, port). Default port 22, empty user = None.
/// Returns None for an empty string, a host starting with '-', or text with whitespace.
pub fn parse_jump(s: &str) -> Option<(Option<String>, String, u16)> {
    if s.is_empty() || s.chars().any(char::is_whitespace) {
        return None;
    }
    let (user, hostport) = match s.rsplit_once('@') {
        Some((u, rest)) => (Some(u), rest),
        None => (None, s),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().ok().filter(|&p| p != 0)?),
        None => (hostport, 22),
    };
    if host.is_empty() || host.starts_with('-') || host.contains(':') {
        return None;
    }
    let user = user.filter(|u| !u.is_empty()).map(str::to_string);
    Some((user, host.to_string(), port))
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: u64,
}

pub enum Cmd {
    List(String),
    Download { remote: String, local_dir: PathBuf },
    Upload { local: PathBuf, remote_dir: String },
    Mkdir(String),
    Delete { path: String, is_dir: bool },
    Rename { from: String, to: String },
    /// Download one remote file to this exact local path (overwrites it).
    /// Replies `Downloaded` on success, `Error` on failure.
    DownloadTo { remote: String, local_file: PathBuf },
    /// Write a local file to this exact remote path (overwrites it, no "(1)" copy).
    /// Used for saves of edited files: replies `Info` on success, `Error` on failure.
    UploadTo { local: PathBuf, remote: String },
}

pub enum Reply {
    Connected { home: String, fingerprint: String },
    NeedPassword(String),
    Failed(String),
    Listing { path: String, entries: Vec<Entry> },
    Info(String),
    Error(String),
    /// Something changed in this folder: list it again.
    Changed(String),
    /// A `DownloadTo` finished: the copy is at `local`.
    Downloaded { remote: String, local: PathBuf },
}

pub struct Conn {
    tx: Sender<Cmd>,
    pub rx: Receiver<Reply>,
}

impl Conn {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

pub fn connect(target: Target, ctx: egui::Context) -> Conn {
    let (tx, cmd_rx) = channel::<Cmd>();
    let (reply_tx, rx) = channel::<Reply>();
    std::thread::spawn(move || {
        let send = |r: Reply| {
            let _ = reply_tx.send(r);
            ctx.request_repaint();
        };
        let (sess, fingerprint) = match open_session(&target) {
            Ok(v) => v,
            Err(OpenError::NeedPassword(m)) => return send(Reply::NeedPassword(m)),
            Err(OpenError::Failed(m)) => return send(Reply::Failed(m)),
        };
        let sftp = match sess.sftp() {
            Ok(s) => s,
            Err(e) => return send(Reply::Failed(format!("서버가 SFTP 연결을 거부했습니다: {e}"))),
        };
        let home = sftp
            .realpath(Path::new("."))
            .map(|p| to_remote(&p))
            .unwrap_or_else(|_| "/".into());
        send(Reply::Connected { home: home.clone(), fingerprint });
        send(list(&sftp, &home));
        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
                Cmd::List(p) => send(list(&sftp, &p)),
                Cmd::Download { remote, local_dir } => {
                    send(Reply::Info(format!("{} 다운로드 중…", base_name(&remote))));
                    match download(&sftp, &remote, &local_dir) {
                        Ok(dest) => send(Reply::Info(format!("저장 완료: {}", dest.display()))),
                        Err(e) => send(Reply::Error(format!("다운로드 실패: {e}"))),
                    }
                }
                Cmd::Upload { local, remote_dir } => {
                    let name = local.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    send(Reply::Info(format!("{name} 업로드 중…")));
                    match upload(&sftp, &local, &remote_dir) {
                        Ok(()) => {
                            send(Reply::Info(format!("{name} 업로드 완료")));
                            send(Reply::Changed(remote_dir));
                        }
                        Err(e) => send(Reply::Error(format!("업로드 실패: {e}"))),
                    }
                }
                Cmd::DownloadTo { remote, local_file } => {
                    send(Reply::Info(format!("{} 다운로드 중…", base_name(&remote))));
                    let result = match local_file.parent() {
                        Some(dir) => std::fs::create_dir_all(dir).map_err(|e| e.to_string()),
                        None => Ok(()),
                    }
                    .and_then(|()| copy_down(&sftp, &remote, &local_file));
                    match result {
                        Ok(()) => send(Reply::Downloaded { remote, local: local_file }),
                        Err(e) => send(Reply::Error(format!("다운로드 실패: {e}"))),
                    }
                }
                Cmd::UploadTo { local, remote } => {
                    let name = base_name(&remote);
                    send(Reply::Info(format!("{name} 업로드 중…")));
                    match copy_up(&sftp, &local, &remote) {
                        Ok(()) => send(Reply::Info(format!("{name} 저장됨 → 서버에 업로드했습니다"))),
                        Err(e) => send(Reply::Error(format!("{name} 업로드 실패: {e}"))),
                    }
                }
                Cmd::Mkdir(p) => match sftp.mkdir(Path::new(&p), 0o755) {
                    Ok(()) => send(Reply::Changed(parent_of(&p))),
                    Err(e) => send(Reply::Error(format!("폴더를 만들 수 없습니다: {e}"))),
                },
                Cmd::Delete { path, is_dir } => {
                    let r = if is_dir { remove_tree(&sftp, &path) } else { sftp.unlink(Path::new(&path)).map_err(|e| e.to_string()) };
                    match r {
                        Ok(()) => send(Reply::Changed(parent_of(&path))),
                        Err(e) => send(Reply::Error(format!("삭제할 수 없습니다: {e}"))),
                    }
                }
                Cmd::Rename { from, to } => match sftp.rename(Path::new(&from), Path::new(&to), None) {
                    Ok(()) => send(Reply::Changed(parent_of(&from))),
                    Err(e) => send(Reply::Error(format!("이름을 바꿀 수 없습니다: {e}"))),
                },
            }
        }
    });
    Conn { tx, rx }
}

enum OpenError {
    NeedPassword(String),
    Failed(String),
}

fn open_session(t: &Target) -> Result<(ssh2::Session, String), OpenError> {
    let tcp = if t.jump.trim().is_empty() {
        connect_tcp(&t.host, t.port)?
    } else {
        open_tunnel(t)?
    };
    let (sess, fingerprint) = handshake(tcp, &t.host, t.port)?;
    authenticate(&sess, &t.effective_user(), &t.host, &t.key_file, t.password.as_deref())?;
    Ok((sess, fingerprint))
}

/// TCP connection to `host:port`, giving up after 10 seconds.
fn connect_tcp(host: &str, port: u16) -> Result<TcpStream, OpenError> {
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| OpenError::Failed(format!("알 수 없는 호스트 {host}: {e}")))?
        .next()
        .ok_or_else(|| OpenError::Failed(format!("알 수 없는 호스트 {host}")))?;
    TcpStream::connect_timeout(&addr, Duration::from_secs(10))
        .map_err(|e| OpenError::Failed(format!("{host}:{port}에 연결할 수 없습니다: {e}")))
}

/// SSH handshake over `tcp`, then the host key check for `host:port`.
/// Returns the session (not logged in yet) and the key's SHA-256 fingerprint.
/// The algorithms the file panel offers, newest first. The old ones at the end
/// (SHA-1 key exchange, ssh-rsa host keys, CBC ciphers) reach old servers such
/// as Sun_SSH 1.1 that offer nothing newer; a modern server still picks a
/// modern one, as the client's order decides. Names this libssh2 build does not
/// know are dropped before they are set.
const PREFERRED: [(ssh2::MethodType, &str); 4] = [
    (
        ssh2::MethodType::Kex,
        "curve25519-sha256,curve25519-sha256@libssh.org,ecdh-sha2-nistp256,ecdh-sha2-nistp384,ecdh-sha2-nistp521,\
         diffie-hellman-group-exchange-sha256,diffie-hellman-group16-sha512,diffie-hellman-group18-sha512,\
         diffie-hellman-group14-sha256,diffie-hellman-group14-sha1,diffie-hellman-group-exchange-sha1,diffie-hellman-group1-sha1",
    ),
    (
        ssh2::MethodType::HostKey,
        "ssh-ed25519,ecdsa-sha2-nistp256,ecdsa-sha2-nistp384,ecdsa-sha2-nistp521,rsa-sha2-512,rsa-sha2-256,ssh-rsa,ssh-dss",
    ),
    (
        ssh2::MethodType::CryptCs,
        "aes256-gcm@openssh.com,aes128-gcm@openssh.com,aes256-ctr,aes192-ctr,aes128-ctr,aes256-cbc,aes192-cbc,aes128-cbc,3des-cbc",
    ),
    (
        ssh2::MethodType::CryptSc,
        "aes256-gcm@openssh.com,aes128-gcm@openssh.com,aes256-ctr,aes192-ctr,aes128-ctr,aes256-cbc,aes192-cbc,aes128-cbc,3des-cbc",
    ),
];

/// Keeps the names of `wanted` that `supported` lists, in `wanted`'s order.
fn known_methods(wanted: &str, supported: &[&str]) -> String {
    wanted.split(',').filter(|m| supported.contains(m)).collect::<Vec<_>>().join(",")
}

fn allow_legacy_algorithms(sess: &ssh2::Session) {
    for (kind, wanted) in PREFERRED {
        let Ok(supported) = sess.supported_algs(kind) else { continue };
        let list = known_methods(wanted, &supported);
        // A failure leaves libssh2's own list, which is no worse than before.
        if !list.is_empty() {
            let _ = sess.method_pref(kind, &list);
        }
    }
}

fn handshake(tcp: TcpStream, host: &str, port: u16) -> Result<(ssh2::Session, String), OpenError> {
    let mut sess = ssh2::Session::new().map_err(|e| OpenError::Failed(e.to_string()))?;
    sess.set_tcp_stream(tcp);
    sess.set_timeout(30_000);
    allow_legacy_algorithms(&sess);
    sess.handshake().map_err(|e| OpenError::Failed(format!("SSH 핸드셰이크에 실패했습니다: {e}")))?;

    let fingerprint = sess
        .host_key_hash(ssh2::HashType::Sha256)
        .map(|h| h.iter().map(|b| format!("{b:02x}")).collect::<String>())
        .unwrap_or_default();
    check_host(host, port, &fingerprint).map_err(OpenError::Failed)?;
    Ok((sess, fingerprint))
}

/// Logs in with `password` when one is given. Otherwise tries the SSH agent,
/// then the key file and the usual keys in ~/.ssh. Asks for a password when
/// nothing works.
fn authenticate(
    sess: &ssh2::Session,
    user: &str,
    host: &str,
    key_file: &str,
    password: Option<&str>,
) -> Result<(), OpenError> {
    if let Some(pw) = password {
        sess.userauth_password(user, pw)
            .map_err(|_| OpenError::NeedPassword("비밀번호가 틀렸습니다. 다시 시도하세요.".into()))?;
    } else {
        let _ = sess.userauth_agent(user);
        let mut keys: Vec<PathBuf> = Vec::new();
        if !key_file.trim().is_empty() {
            keys.push(PathBuf::from(key_file.trim()));
        }
        if let Some(home) = dirs::home_dir() {
            for k in ["id_rsa", "id_ecdsa", "id_ed25519"] {
                keys.push(home.join(".ssh").join(k));
            }
        }
        for k in keys {
            if sess.authenticated() {
                break;
            }
            if k.exists() {
                let _ = sess.userauth_pubkey_file(user, None, &k, None);
            }
        }
        if !sess.authenticated() {
            return Err(OpenError::NeedPassword(format!("{user}@{host}의 비밀번호")));
        }
    }
    if !sess.authenticated() {
        return Err(OpenError::NeedPassword("로그인이 거부되었습니다. 다시 시도하세요.".into()));
    }
    Ok(())
}

/// Reaches the target through the jump host `t.jump` (like `ssh -J`). Logs in to
/// the jump host, opens a direct-tcpip channel from it to the target, and returns
/// a local TCP stream. `run_tunnel` thread copies that stream's bytes over the channel.
fn open_tunnel(t: &Target) -> Result<TcpStream, OpenError> {
    let (jump_user, jump_host, jump_port) = parse_jump(t.jump.trim())
        .ok_or_else(|| OpenError::Failed(format!("점프 호스트 주소를 읽을 수 없습니다: {}", t.jump)))?;
    let jump_user = jump_user.unwrap_or_else(|| t.effective_user());

    // The session stays blocking during the handshake (it honours the 30 s timeout),
    // but the socket must be non-blocking: libssh2 needs that before the session
    // is switched to non-blocking mode in run_tunnel.
    let jump_tcp = connect_tcp(&jump_host, jump_port)?;
    jump_tcp
        .set_nonblocking(true)
        .map_err(|e| OpenError::Failed(format!("점프 호스트 연결을 준비할 수 없습니다: {e}")))?;
    let (jump_sess, _) = handshake(jump_tcp, &jump_host, jump_port)?;
    authenticate(&jump_sess, &jump_user, &jump_host, &t.key_file, t.jump_password.as_deref()).map_err(|e| match e {
        OpenError::NeedPassword(_) => OpenError::Failed(format!(
            "점프 호스트 {jump_user}@{jump_host}에 로그인할 수 없습니다. 세션 설정에서 점프 호스트 비밀번호를 저장하거나 SSH 키를 사용하세요."
        )),
        failed => failed,
    })?;

    let chan = jump_sess
        .channel_direct_tcpip(&t.host, t.port, None)
        .map_err(|e| OpenError::Failed(format!("점프 호스트에서 {}:{}로 연결할 수 없습니다: {e}", t.host, t.port)))?;

    // ssh2 needs a real socket for the SSH session (set_tcp_stream), so the
    // channel is bridged to a loopback socket. Only our own connection is accepted.
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| OpenError::Failed(format!("터널용 로컬 포트를 열 수 없습니다: {e}")))?;
    let local = listener.local_addr().map_err(|e| OpenError::Failed(e.to_string()))?;
    let stream = TcpStream::connect(local).map_err(|e| OpenError::Failed(e.to_string()))?;
    let expected_peer = stream.local_addr().map_err(|e| OpenError::Failed(e.to_string()))?;
    std::thread::spawn(move || run_tunnel(listener, expected_peer, jump_sess, chan));
    Ok(stream)
}

/// Body of the tunnel thread. Takes the one local connection that `open_tunnel`
/// made, then copies bytes both ways until either side closes. It owns the jump
/// session and the channel, so both live as long as the tunnel.
fn run_tunnel(listener: TcpListener, expected_peer: SocketAddr, jump_sess: ssh2::Session, mut chan: ssh2::Channel) {
    let Some(mut sock) = accept_local(&listener, expected_peer) else {
        return;
    };
    drop(listener);
    let _ = sock.set_nonblocking(true);
    let _ = sock.set_nodelay(true);
    jump_sess.set_blocking(false);
    pump(&mut sock, &mut chan);
    jump_sess.set_blocking(true);
    let _ = chan.close();
    drop(sock);
    drop(chan);
    drop(jump_sess);
}

/// Waits up to `TUNNEL_ACCEPT_TIMEOUT` for the connection from `expected_peer`.
/// Connections from any other local program are dropped.
fn accept_local(listener: &TcpListener, expected_peer: SocketAddr) -> Option<TcpStream> {
    listener.set_nonblocking(true).ok()?;
    let deadline = Instant::now() + TUNNEL_ACCEPT_TIMEOUT;
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((sock, peer)) if peer == expected_peer => return Some(sock),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(_) => return None,
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

/// Copies bytes between the local socket and the channel until either side ends.
/// Both ends are non-blocking: each round tries both directions and sleeps
/// briefly when neither moved any data.
fn pump(sock: &mut TcpStream, chan: &mut ssh2::Channel) {
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        let mut moved = false;
        match sock.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                if write_all_retry(chan, &buf[..n]).is_err() {
                    return;
                }
                moved = true;
            }
            Err(e) if is_retry(&e) => {}
            Err(_) => return,
        }
        match chan.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                if write_all_retry(sock, &buf[..n]).is_err() {
                    return;
                }
                moved = true;
            }
            Err(e) if is_retry(&e) => {}
            Err(_) => return,
        }
        if !moved {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// WouldBlock (libssh2's EAGAIN) and Interrupted mean "try again shortly".
fn is_retry(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
}

/// Writes all of `data`, waiting while a non-blocking writer is full.
fn write_all_retry<W: Write>(w: &mut W, mut data: &[u8]) -> std::io::Result<()> {
    while !data.is_empty() {
        match w.write(data) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => data = &data[n..],
            Err(e) if is_retry(&e) => std::thread::sleep(Duration::from_millis(2)),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Text shown when a server's key changed. files.rs looks for the
/// "[HOST-KEY-CHANGED] " prefix, so keep it exact.
fn changed_key_message(key: &str, known_hosts: &Path) -> String {
    format!(
        "[HOST-KEY-CHANGED] 경고: {key} 서버의 호스트 키가 마지막 연결 이후 변경되었습니다. \
         보안을 위해 연결을 중단했습니다. 서버를 다시 설치했다면 다음 파일에서 해당 항목을 삭제하세요: {}",
        known_hosts.display()
    )
}

/// First connection: remember the server's key. Later: refuse if it changed.
fn check_host(host: &str, port: u16, fp: &str) -> Result<(), String> {
    if fp.is_empty() {
        return Ok(());
    }
    let path = config_dir().join("known_hosts.json");
    let mut map: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let key = format!("{host}:{port}");
    match map.get(&key).and_then(|v| v.as_str()) {
        Some(known) if known != fp => Err(changed_key_message(&key, &path)),
        Some(_) => Ok(()),
        None => {
            map.insert(key, serde_json::Value::String(fp.to_string()));
            let _ = std::fs::write(&path, serde_json::to_string_pretty(&map).unwrap_or_default());
            Ok(())
        }
    }
}

/// Removes the remembered fingerprint of `host:port` from the app's known-hosts
/// file, so the next connection stores the new one. Returns true when an entry
/// was removed.
pub fn forget_host(host: &str, port: u16) -> bool {
    let path = config_dir().join("known_hosts.json");
    forget_host_in(&path, host, port)
}

/// Same, but with an explicit file path (used by the tests).
///
/// A missing, unreadable or broken file is treated as an empty list of hosts:
/// nothing is written and the call reports that nothing was removed.
fn forget_host_in(path: &Path, host: &str, port: u16) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(mut map) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text) else {
        return false;
    };
    let key = format!("{host}:{port}");
    if map.remove(&key).is_none() {
        return false;
    }
    let Ok(out) = serde_json::to_string_pretty(&map) else {
        return false;
    };
    std::fs::write(path, out).is_ok()
}

fn to_remote(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

pub fn parent_of(p: &str) -> String {
    let t = p.trim_end_matches('/');
    match t.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => t[..i].to_string(),
    }
}

/// Last part of a remote path ("/a/b.txt" → "b.txt", "/a/dir/" → "dir").
pub fn base_name(p: &str) -> String {
    p.trim_end_matches('/').rsplit('/').next().unwrap_or(p).to_string()
}

fn list(sftp: &ssh2::Sftp, path: &str) -> Reply {
    match sftp.readdir(Path::new(path)) {
        Ok(items) => {
            let mut entries: Vec<Entry> = items
                .into_iter()
                .filter_map(|(p, st)| {
                    let name = p.file_name()?.to_string_lossy().to_string();
                    if name == "." || name == ".." {
                        return None;
                    }
                    let is_dir = st.is_dir() || (st.file_type().is_symlink() && sftp.stat(&p).map(|s| s.is_dir()).unwrap_or(false));
                    Some(Entry { name, is_dir, size: st.size.unwrap_or(0), mtime: st.mtime.unwrap_or(0) })
                })
                .collect();
            sort_entries(&mut entries);
            Reply::Listing { path: path.to_string(), entries }
        }
        Err(e) => Reply::Error(format!("{path} 폴더를 열 수 없습니다: {e}")),
    }
}

pub fn sort_entries(v: &mut [Entry]) {
    v.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

fn download(sftp: &ssh2::Sftp, remote: &str, local_dir: &Path) -> Result<PathBuf, String> {
    let st = sftp.stat(Path::new(remote)).map_err(|e| e.to_string())?;
    let dest = local_dir.join(base_name(remote));
    if st.is_dir() {
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        for (p, s) in sftp.readdir(Path::new(remote)).map_err(|e| e.to_string())? {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if name == "." || name == ".." {
                continue;
            }
            let child = join(remote, &name);
            if s.is_dir() {
                download(sftp, &child, &dest)?;
            } else {
                copy_down(sftp, &child, &dest.join(&name))?;
            }
        }
    } else {
        copy_down(sftp, remote, &dest)?;
    }
    Ok(dest)
}

fn copy_down(sftp: &ssh2::Sftp, remote: &str, dest: &Path) -> Result<(), String> {
    let mut f = sftp.open(Path::new(remote)).map_err(|e| e.to_string())?;
    let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn upload(sftp: &ssh2::Sftp, local: &Path, remote_dir: &str) -> Result<(), String> {
    let name = local.file_name().ok_or("파일 이름이 없습니다")?.to_string_lossy().to_string();
    let dest = join(remote_dir, &name);
    if local.is_dir() {
        let _ = sftp.mkdir(Path::new(&dest), 0o755);
        for e in std::fs::read_dir(local).map_err(|e| e.to_string())?.flatten() {
            upload(sftp, &e.path(), &dest)?;
        }
        return Ok(());
    }
    copy_up(sftp, local, &dest)
}

/// Streams a local file to `remote`, creating it or overwriting it in place.
/// The local file is opened first, so a missing local file never truncates the server copy.
fn copy_up(sftp: &ssh2::Sftp, local: &Path, remote: &str) -> Result<(), String> {
    let mut src = std::fs::File::open(local).map_err(|e| e.to_string())?;
    let mut f = sftp.create(Path::new(remote)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = src.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn remove_tree(sftp: &ssh2::Sftp, path: &str) -> Result<(), String> {
    for (p, s) in sftp.readdir(Path::new(path)).map_err(|e| e.to_string())? {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name == "." || name == ".." {
            continue;
        }
        let child = join(path, &name);
        if s.is_dir() {
            remove_tree(sftp, &child)?;
        } else {
            sftp.unlink(Path::new(&child)).map_err(|e| e.to_string())?;
        }
    }
    sftp.rmdir(Path::new(path)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_algorithms_are_offered_after_the_new_ones() {
        assert_eq!(known_methods("a,b,c", &["c", "a"]), "a,c", "order of the wish list, unknown names dropped");
        assert_eq!(known_methods("x", &["a"]), "");
        // This libssh2 build knows the old key exchange an old server needs.
        let sess = ssh2::Session::new().unwrap();
        let kex = sess.supported_algs(ssh2::MethodType::Kex).unwrap();
        let list = known_methods(PREFERRED[0].1, &kex);
        assert!(list.contains("diffie-hellman-group14-sha1"), "kex offered: {list}");
        let first = list.split(',').next().unwrap();
        assert!(!first.ends_with("sha1"), "a modern exchange comes first: {list}");
    }

    /// Handshake only (no login) with a real server:
    /// set SHELLSTATION_PROBE=host:port, then cargo test probe_handshake -- --ignored --nocapture
    #[test]
    #[ignore]
    fn probe_handshake() {
        let target = std::env::var("SHELLSTATION_PROBE").expect("SHELLSTATION_PROBE=host:port");
        let tcp = TcpStream::connect(&target).expect("connect");
        let mut sess = ssh2::Session::new().unwrap();
        sess.set_tcp_stream(tcp);
        sess.set_timeout(15_000);
        allow_legacy_algorithms(&sess);
        for (name, t) in [("kex", ssh2::MethodType::Kex), ("hostkey", ssh2::MethodType::HostKey), ("mac", ssh2::MethodType::MacCs)] {
            println!("supported {name}: {:?}", sess.supported_algs(t));
        }
        // SHELLSTATION_PROBE_KEX / _HOSTKEY try one method alone.
        if let Ok(k) = std::env::var("SHELLSTATION_PROBE_KEX") {
            sess.method_pref(ssh2::MethodType::Kex, &k).unwrap();
        }
        if let Ok(k) = std::env::var("SHELLSTATION_PROBE_HOSTKEY") {
            sess.method_pref(ssh2::MethodType::HostKey, &k).unwrap();
        }
        sess.handshake().expect("handshake");
        for (name, t) in [
            ("kex", ssh2::MethodType::Kex),
            ("hostkey", ssh2::MethodType::HostKey),
            ("cipher", ssh2::MethodType::CryptCs),
            ("mac", ssh2::MethodType::MacCs),
        ] {
            println!("{name}: {:?}", sess.methods(t));
        }
    }
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn paths() {
        assert_eq!(parent_of("/home/a/b"), "/home/a");
        assert_eq!(parent_of("/home"), "/");
        assert_eq!(join("/", "x"), "/x");
        assert_eq!(join("/a", "x"), "/a/x");
    }

    #[test]
    fn base_name_is_the_last_part_of_the_path() {
        assert_eq!(base_name("/home/a/report.txt"), "report.txt");
        assert_eq!(base_name("/home/a/dir/"), "dir");
        assert_eq!(base_name("file"), "file");
    }

    #[test]
    fn changed_key_message_keeps_the_prefix() {
        let msg = changed_key_message("10.0.0.1:22", Path::new("known_hosts.json"));
        assert!(msg.starts_with("[HOST-KEY-CHANGED] "));
        assert!(msg.contains("10.0.0.1:22"));
    }

    #[test]
    fn parse_jump_reads_user_host_and_port() {
        assert_eq!(parse_jump("user@host:2222"), Some((Some("user".into()), "host".into(), 2222)));
        assert_eq!(parse_jump("host"), Some((None, "host".into(), 22)));
        assert_eq!(parse_jump("a@b"), Some((Some("a".into()), "b".into(), 22)));
    }

    #[test]
    fn parse_jump_rejects_bad_text() {
        assert_eq!(parse_jump("host:x"), None);
        assert_eq!(parse_jump(""), None);
        assert_eq!(parse_jump("-oProxy"), None);
        assert_eq!(parse_jump("a b@c"), None);
    }

    /// A JSON file in the temp folder, removed when the test ends.
    struct TempFile(PathBuf);

    impl TempFile {
        fn new(name: &str) -> TempFile {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "shellstation-known-hosts-{}-{}-{}.json",
                std::process::id(),
                n,
                name
            ));
            let _ = std::fs::remove_file(&p);
            TempFile(p)
        }

        fn write(&self, text: &str) {
            std::fs::write(&self.0, text).unwrap();
        }

        fn read(&self) -> String {
            std::fs::read_to_string(&self.0).unwrap()
        }

        fn map(&self) -> serde_json::Map<String, serde_json::Value> {
            serde_json::from_str(&self.read()).unwrap()
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn forget_host_in_removes_only_that_host() {
        let f = TempFile::new("remove");
        f.write(r#"{"10.0.0.1:22":"SHA256:aaa","203.0.113.10:10022":"SHA256:bbb"}"#);
        assert!(forget_host_in(&f.0, "203.0.113.10", 10022));
        let map = f.map();
        assert!(!map.contains_key("203.0.113.10:10022"));
        assert_eq!(map.get("10.0.0.1:22").and_then(|v| v.as_str()), Some("SHA256:aaa"));
    }

    #[test]
    fn forget_host_in_keeps_the_file_when_the_host_is_unknown() {
        let f = TempFile::new("unknown");
        let before = r#"{"10.0.0.1:22":"SHA256:aaa"}"#;
        f.write(before);
        assert!(!forget_host_in(&f.0, "10.0.0.2", 22));
        assert_eq!(f.read(), before);
    }

    #[test]
    fn forget_host_in_on_a_missing_file_is_safe() {
        let f = TempFile::new("missing");
        assert!(!forget_host_in(&f.0, "10.0.0.1", 22));
        assert!(!f.0.exists());
    }

    #[test]
    fn forget_host_in_on_a_broken_file_is_safe() {
        let f = TempFile::new("broken");
        let before = "not json at all";
        f.write(before);
        assert!(!forget_host_in(&f.0, "10.0.0.1", 22));
        assert_eq!(f.read(), before);
    }
}
