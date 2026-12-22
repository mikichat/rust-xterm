//! Saved sessions, kept in an INI file laid out like the original's
//! (see MECHANICS.md, "Session storage").

use std::path::PathBuf;

pub const DEFAULT_SSH_PORT: u16 = 22;
pub const SSH_PORT_MIN: u16 = 1;
pub const SSH_PORT_MAX: u16 = 65535;

const SSH_PREFIX: &str = " #109#0%";
const SHELL_PREFIX: &str = " #shell#0%";
/// A serial port session: port%speed%data bits%parity%stop bits%flow.
/// Own design; the original's serial line is not recorded in the capture.
const SERIAL_PREFIX: &str = " #serial#0%";
/// Older builds of this app wrote a separate file-transfer entry type. The
/// original has no such type — one SSH entry drives both the terminal and the
/// file browser — so such lines are still read, but as the SSH entry they
/// always meant.
const LEGACY_SFTP_PREFIX: &str = " #sftp#0%";
const SEMICOLON_ESCAPE: &str = "__PTVIRG__";
const PERCENT_ESCAPE: &str = "__PCT__";
/// Separates the levels of a folder path ("Work\\Prod"), as in the original's SubRep.
pub const FOLDER_SEP: char = '\\';
/// Longest folder name (one level), in characters.
pub const FOLDER_NAME_MAX: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalShell {
    PowerShell,
    Cmd,
    Bash,
    Wsl,
}

impl LocalShell {
    pub const ALL: [LocalShell; 4] = [LocalShell::PowerShell, LocalShell::Cmd, LocalShell::Bash, LocalShell::Wsl];

    pub fn label(self) -> &'static str {
        match self {
            LocalShell::PowerShell => "PowerShell",
            LocalShell::Cmd => "명령 프롬프트",
            LocalShell::Bash => "Bash (Git)",
            LocalShell::Wsl => "WSL",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            LocalShell::PowerShell => "powershell",
            LocalShell::Cmd => "cmd",
            LocalShell::Bash => "bash",
            LocalShell::Wsl => "wsl",
        }
    }

    pub fn from_key(k: &str) -> LocalShell {
        match k {
            "cmd" => LocalShell::Cmd,
            "bash" => LocalShell::Bash,
            "wsl" => LocalShell::Wsl,
            _ => LocalShell::PowerShell,
        }
    }

    /// Program and arguments that start this shell.
    pub fn command(self) -> (String, Vec<String>) {
        match self {
            LocalShell::PowerShell => ("powershell.exe".into(), vec!["-NoLogo".into()]),
            LocalShell::Cmd => ("cmd.exe".into(), vec![]),
            LocalShell::Wsl => ("wsl.exe".into(), vec![]),
            LocalShell::Bash => {
                let candidates = [
                    r"C:\Program Files\Git\bin\bash.exe",
                    r"C:\Program Files (x86)\Git\bin\bash.exe",
                ];
                let exe = candidates
                    .iter()
                    .find(|p| std::path::Path::new(p).exists())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "bash.exe".into());
                (exe, vec!["--login".into(), "-i".into()])
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SessionKind {
    Ssh {
        host: String,
        port: u16,
        user: String,
        key_file: String,
        command: String,
        /// SSH jump host the connection goes through first ("user@host:port",
        /// user and port optional), empty for a direct connection. Saved as
        /// field 5 of the line, after the command, so older files still load.
        jump: String,
    },
    Shell(LocalShell),
    /// A serial port (COM), opened by the program itself.
    Serial(crate::serial::SerialConfig),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub name: String,
    pub folder: String,
    pub kind: SessionKind,
}

impl Session {
    pub fn new_ssh(host: &str, port: u16, user: &str) -> Session {
        Session {
            name: host.to_string(),
            folder: String::new(),
            kind: SessionKind::Ssh {
                host: host.to_string(),
                port,
                user: user.to_string(),
                key_file: String::new(),
                command: String::new(),
                jump: String::new(),
            },
        }
    }

    /// Text shown in the session list and tab titles.
    pub fn display_target(&self) -> String {
        match &self.kind {
            SessionKind::Ssh { host, port, user, .. } => {
                let mut s = String::new();
                if !user.is_empty() {
                    s.push_str(user);
                    s.push('@');
                }
                s.push_str(host);
                if *port != DEFAULT_SSH_PORT {
                    s.push_str(&format!(":{port}"));
                }
                s
            }
            SessionKind::Shell(sh) => sh.label().to_string(),
            SessionKind::Serial(c) => c.display(),
        }
    }

    fn encode(&self) -> String {
        match &self.kind {
            SessionKind::Ssh { host, port, user, key_file, command, jump } => {
                let mut line = format!("{SSH_PREFIX}{}%{}%{}%{}%{}", esc(host), port, esc(user), esc(key_file), esc(command));
                // Written only when set, so a direct session's line is the
                // same as before.
                if !jump.is_empty() {
                    line.push('%');
                    line.push_str(&esc(jump));
                }
                line
            }
            SessionKind::Shell(sh) => format!("{SHELL_PREFIX}{}", sh.key()),
            SessionKind::Serial(c) => {
                let f: Vec<String> = c.fields().iter().map(|x| esc(x)).collect();
                format!("{SERIAL_PREFIX}{}", f.join("%"))
            }
        }
    }

    fn decode(name: &str, folder: &str, value: &str) -> Option<Session> {
        let kind = if let Some(rest) = value.strip_prefix(SSH_PREFIX) {
            let f: Vec<String> = rest.split('%').map(unesc).collect();
            let get = |i: usize| f.get(i).cloned().unwrap_or_default();
            SessionKind::Ssh {
                host: get(0),
                port: get(1).parse().unwrap_or(DEFAULT_SSH_PORT),
                user: get(2),
                key_file: get(3),
                command: get(4),
                jump: get(5),
            }
        } else if let Some(rest) = value.strip_prefix(LEGACY_SFTP_PREFIX) {
            // An old file-transfer line. There is no separate file-transfer
            // type in the original's session table, so read it as the SSH
            // entry it always meant.
            let f: Vec<String> = rest.split('%').map(unesc).collect();
            let get = |i: usize| f.get(i).cloned().unwrap_or_default();
            SessionKind::Ssh {
                host: get(0),
                port: get(1).parse().unwrap_or(DEFAULT_SSH_PORT),
                user: get(2),
                key_file: get(3),
                command: String::new(),
                jump: String::new(),
            }
        } else if let Some(rest) = value.strip_prefix(SERIAL_PREFIX) {
            let f: Vec<String> = rest.split('%').map(unesc).collect();
            SessionKind::Serial(crate::serial::SerialConfig::from_fields(&f))
        } else if let Some(rest) = value.strip_prefix(SHELL_PREFIX) {
            SessionKind::Shell(LocalShell::from_key(rest.split('%').next().unwrap_or("")))
        } else {
            return None;
        };
        Some(Session { name: unesc(name), folder: folder.to_string(), kind })
    }
}

fn esc(s: &str) -> String {
    s.replace('%', PERCENT_ESCAPE).replace(';', SEMICOLON_ESCAPE)
}

fn unesc(s: &str) -> String {
    s.replace(SEMICOLON_ESCAPE, ";").replace(PERCENT_ESCAPE, "%")
}

pub fn config_dir() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(std::env::temp_dir);
    let dir = base.join("ShellStation");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn sessions_path() -> PathBuf {
    config_dir().join("sessions.ini")
}

/// The saved sessions and the folders, empty folders included.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub sessions: Vec<Session>,
    pub folders: Vec<String>,
}

/// Reads sessions.ini; a missing file gives an empty book.
pub fn load() -> Book {
    let Ok(text) = std::fs::read_to_string(sessions_path()) else {
        return Book::default();
    };
    parse_ini(&text)
}

/// Rewrites the whole file (see `render_ini`).
pub fn save(sessions: &[Session], folders: &[String]) {
    let _ = std::fs::write(sessions_path(), render_ini(sessions, folders));
}

/// Reads the INI text. Sessions come from the `[Bookmarks...]` sections; every
/// non-empty `SubRep` value is a folder, even one without sessions.
pub fn parse_ini(text: &str) -> Book {
    let mut book = Book::default();
    let mut folder = String::new();
    let mut in_bookmarks = false;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with('[') && line.ends_with(']') {
            let sec = &line[1..line.len() - 1];
            in_bookmarks = sec == "Bookmarks" || sec.starts_with("Bookmarks_");
            folder.clear();
            continue;
        }
        if !in_bookmarks {
            continue;
        }
        let Some((k, v)) = split_entry(line) else { continue };
        match k {
            "SubRep" => {
                folder = v.to_string();
                if !folder.is_empty() && !book.folders.contains(&folder) {
                    book.folders.push(folder.clone());
                }
            }
            "ImgNum" => {}
            _ => {
                if let Some(s) = Session::decode(k, &folder, v) {
                    book.sessions.push(s);
                }
            }
        }
    }
    book
}

/// Splits a `[Bookmarks]` line into key and value. A session's value always
/// starts with " #" (" #109#0%...", " #shell#0%..."), so the key ends at the
/// first "= #": a session name may hold "=" itself ("a=b= #109#0%host..."),
/// and splitting at the first "=" would lose that session. Other lines
/// (SubRep, ImgNum) split at the first "=".
fn split_entry(line: &str) -> Option<(&str, &str)> {
    if line.starts_with("SubRep=") || line.starts_with("ImgNum=") {
        return line.split_once('=');
    }
    match line.find("= #") {
        Some(i) => Some((&line[..i], &line[i + 1..])),
        None => line.split_once('='),
    }
}

/// Writes the INI text: the root section first, then one section per path of
/// `folder_tree`, numbered from 1. A folder with no sessions still gets one.
pub fn render_ini(sessions: &[Session], folders: &[String]) -> String {
    let mut text = String::from("[Bookmarks]\r\nSubRep=\r\nImgNum=42\r\n");
    push_entries(&mut text, sessions, "");
    text.push_str("\r\n");
    for (i, path) in folder_tree(sessions, folders).iter().enumerate() {
        text.push_str(&format!("[Bookmarks_{}]\r\nSubRep={path}\r\nImgNum=41\r\n", i + 1));
        push_entries(&mut text, sessions, path);
        text.push_str("\r\n");
    }
    text
}

/// Appends the session lines whose folder is `folder`, in their order.
fn push_entries(text: &mut String, sessions: &[Session], folder: &str) {
    for s in sessions.iter().filter(|s| s.folder == folder) {
        text.push_str(&format!("{}={}\r\n", esc(&s.name), s.encode()));
    }
}

/// Every folder path in use, from `folders` and the sessions, with each
/// parent of a nested path included. Sorted, no duplicates, never "".
pub fn folder_tree(sessions: &[Session], folders: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let paths = folders.iter().map(String::as_str).chain(sessions.iter().map(|s| s.folder.as_str()));
    for path in paths {
        let mut p = path;
        while !p.is_empty() {
            out.push(p.to_string());
            p = folder_parent(p);
        }
    }
    out.sort();
    out.dedup();
    out
}

/// "A\\B" gives "A"; a top-level folder gives "".
pub fn folder_parent(path: &str) -> &str {
    match path.rfind(FOLDER_SEP) {
        Some(i) => &path[..i],
        None => "",
    }
}

/// The last level of a path: "A\\B" gives "B".
pub fn folder_leaf(path: &str) -> &str {
    match path.rfind(FOLDER_SEP) {
        Some(i) => &path[i + FOLDER_SEP.len_utf8()..],
        None => path,
    }
}

/// Joins a parent path and a name; "" as the parent gives the name alone.
pub fn folder_join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}{FOLDER_SEP}{name}")
    }
}

/// True when `path` is `folder` or lies under it. The root ("") holds everything.
pub fn is_in_folder(path: &str, folder: &str) -> bool {
    folder.is_empty() || path == folder || path.starts_with(&format!("{folder}{FOLDER_SEP}"))
}

/// Trims a typed folder name and says why it cannot be used.
pub fn check_folder_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("폴더 이름을 입력하세요.".into());
    }
    if name.chars().any(|c| c == FOLDER_SEP || matches!(c, '[' | ']' | '=') || c.is_control()) {
        return Err("폴더 이름에 \\ [ ] = 문자는 쓸 수 없습니다.".into());
    }
    if name.chars().count() > FOLDER_NAME_MAX {
        return Err(format!("폴더 이름은 {FOLDER_NAME_MAX}자까지 쓸 수 있습니다."));
    }
    Ok(name.to_string())
}

/// Renames folder `old` (and its subfolders) to `new_path` in the sessions and
/// the folder list. Duplicates in the list are dropped, first one kept.
pub fn rename_folder(sessions: &mut [Session], folders: &mut Vec<String>, old: &str, new_path: &str) {
    if old.is_empty() {
        return;
    }
    let moved = |path: &str| -> Option<String> {
        is_in_folder(path, old).then(|| format!("{new_path}{}", &path[old.len()..]))
    };
    for s in sessions.iter_mut() {
        if let Some(path) = moved(&s.folder) {
            s.folder = path;
        }
    }
    for f in folders.iter_mut() {
        if let Some(path) = moved(f) {
            *f = path;
        }
    }
    let mut seen = std::collections::HashSet::new();
    folders.retain(|f| seen.insert(f.clone()));
}

/// Removes folder `path` and its subfolders from the list. Their sessions move
/// to the parent folder; no session is removed.
pub fn remove_folder(sessions: &mut [Session], folders: &mut Vec<String>, path: &str) {
    if path.is_empty() {
        return;
    }
    folders.retain(|f| !is_in_folder(f, path));
    for s in sessions.iter_mut() {
        if is_in_folder(&s.folder, path) {
            s.folder = folder_parent(path).to_string();
        }
    }
}

/// Reads "user@host:port", "host", "ssh user@host -p 2222" and similar.
pub fn parse_quick_connect(input: &str) -> Option<(String, u16, String)> {
    let mut words: Vec<&str> = input.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    if words[0].eq_ignore_ascii_case("ssh") {
        words.remove(0);
    }
    let mut port = DEFAULT_SSH_PORT;
    let mut user = String::new();
    let mut target = None;
    let mut i = 0;
    while i < words.len() {
        match words[i] {
            "-p" if i + 1 < words.len() => {
                port = words[i + 1].parse().ok()?;
                i += 2;
                continue;
            }
            "-l" if i + 1 < words.len() => {
                user = words[i + 1].to_string();
                i += 2;
                continue;
            }
            w if !w.starts_with('-') && target.is_none() => target = Some(w.to_string()),
            _ => {}
        }
        i += 1;
    }
    let mut t = target?;
    if let Some(rest) = t.strip_prefix("ssh://") {
        t = rest.trim_end_matches('/').to_string();
    }
    if let Some((u, h)) = t.rsplit_once('@') {
        user = u.to_string();
        t = h.to_string();
    }
    if let Some((h, p)) = t.rsplit_once(':') {
        if !h.contains(':') {
            if let Ok(pn) = p.parse::<u16>() {
                port = pn;
                t = h.to_string();
            }
        }
    }
    if t.is_empty() || !(SSH_PORT_MIN..=SSH_PORT_MAX).contains(&port) {
        return None;
    }
    Some((t, port, user))
}

/// Reads a bare server address for the Home tab: an IPv4 address, a name with
/// a dot, `user@host`, `host:port` or `localhost`. Whitespace or a plain word
/// such as "PowerShell" gives None. Uses `parse_quick_connect`.
pub fn host_from_text(text: &str) -> Option<(String, u16, String)> {
    let t = text.trim();
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return None;
    }
    // An IPv4 address also contains '.', so the dot rule covers it.
    let server_like = t.eq_ignore_ascii_case("localhost") || t.contains(['.', '@', ':']);
    if !server_like {
        return None;
    }
    let (host, port, user) = parse_quick_connect(t)?;
    // A bad port ("host:99999") or an IPv6 literal leaves ':' in the host.
    if host.contains(':') {
        return None;
    }
    Some((host, port, user))
}

/// Old algorithms OpenSSH no longer offers by default, added after its own
/// list ("+"), so a modern server still uses the modern ones and an old one
/// (offering only diffie-hellman-group1/14-sha1, ssh-rsa or CBC ciphers) can
/// still be reached. The key exchange signs both sides' lists, so nobody in
/// between can strip the modern ones. `PubkeyAcceptedKeyTypes` is the older
/// name of the option, which OpenSSH 8.1 (Windows 10) also knows.
pub const LEGACY_ALGORITHMS: [&str; 5] = [
    "KexAlgorithms=+diffie-hellman-group14-sha1,diffie-hellman-group-exchange-sha1,diffie-hellman-group1-sha1",
    "HostKeyAlgorithms=+ssh-rsa",
    "PubkeyAcceptedKeyTypes=+ssh-rsa",
    "Ciphers=+aes128-cbc,aes256-cbc,3des-cbc",
    // OpenSSH for Windows leaves hmac-sha1 out of its default MACs.
    "MACs=+hmac-sha1,hmac-sha1-96",
];

/// OpenSSH client arguments for a saved SSH session (see `App::open_session`).
/// `program` is the OpenSSH client that runs the session (`ssh_program` in
/// app.rs); the jump host's ProxyCommand starts the same program.
pub fn ssh_args(host: &str, port: u16, user: &str, key_file: &str, command: &str, jump: &str, program: &str) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-p".into(),
        port.to_string(),
        "-o".into(),
        "ServerAliveInterval=60".into(),
        "-o".into(),
        "ConnectTimeout=15".into(),
        "-o".into(),
        "StrictHostKeyChecking=accept-new".into(),
    ];
    for opt in LEGACY_ALGORITHMS {
        args.push("-o".into());
        args.push(opt.into());
    }
    if !key_file.is_empty() {
        args.push("-i".into());
        args.push(key_file.into());
    }
    // A plain jump host goes through a ProxyCommand with the legacy options:
    // `-J` gives the jump host's ssh none of the `-o` options above, so an old
    // jump host fails to negotiate. Other jump texts keep `-J`. Text that could
    // be read as an option is left out.
    let jump = jump.trim();
    if let Some(proxy) = jump_proxy_command(jump, program) {
        args.push("-o".into());
        args.push(format!("ProxyCommand={proxy}"));
    } else if !jump.is_empty() && !jump.starts_with('-') {
        args.push("-J".into());
        args.push(jump.into());
    }
    if !command.is_empty() {
        args.push("-t".into());
    }
    if user.is_empty() {
        args.push(host.into());
    } else {
        args.push(format!("{user}@{host}"));
    }
    if !command.is_empty() {
        args.push(command.into());
    }
    args
}

/// The ProxyCommand value for a plain jump host ("user@host:port"): the same
/// OpenSSH client with the legacy options, `-l` when the jump has a user, and
/// `-W` to the session's own host and port. None when the text is anything
/// else (several hops, IPv6, characters a shell or ssh would read as syntax);
/// those keep `-J`. ssh expands `%` tokens in a ProxyCommand, so a `%` in the
/// program path is doubled.
fn jump_proxy_command(jump: &str, program: &str) -> Option<String> {
    let (user, host, port) = crate::sftp::parse_jump(jump)?;
    if program.is_empty() || program.contains('"') || !plain_jump_name(&host) {
        return None;
    }
    let mut proxy = format!("\"{}\"", program.replace('%', "%%"));
    for opt in LEGACY_ALGORITHMS {
        proxy.push_str(" -o ");
        proxy.push_str(opt);
    }
    if let Some(user) = &user {
        if !plain_jump_name(user) {
            return None;
        }
        proxy.push_str(" -l ");
        proxy.push_str(user);
    }
    proxy.push_str(&format!(" -p {port} -W [%h]:%p {host}"));
    Some(proxy)
}

/// Says true when a jump host name or user has only ASCII letters, digits and
/// `.`, `_`, `-`, `+`, and does not start with `-`. Nothing here is a shell
/// or ssh metacharacter. `\` and `@` are left out: a shell reads `\` as an
/// escape, and a user with `@` is rare enough to keep `-J` for it.
fn plain_jump_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_connect_forms() {
        assert_eq!(parse_quick_connect("root@10.0.0.1"), Some(("10.0.0.1".into(), 22, "root".into())));
        assert_eq!(parse_quick_connect("bob@srv:2222"), Some(("srv".into(), 2222, "bob".into())));
        assert_eq!(parse_quick_connect("ssh -p 2200 me@h"), Some(("h".into(), 2200, "me".into())));
        assert_eq!(parse_quick_connect("example.org"), Some(("example.org".into(), 22, "".into())));
        assert_eq!(parse_quick_connect(""), None);
    }

    #[test]
    fn encode_roundtrip() {
        let s = Session {
            name: "web;1".into(),
            folder: "Work".into(),
            kind: SessionKind::Ssh {
                host: "h".into(),
                port: 2022,
                user: "u%x".into(),
                key_file: "".into(),
                command: "top".into(),
                jump: String::new(),
            },
        };
        let enc = s.encode();
        assert!(enc.starts_with(" #109#0%h%2022%"));
        let back = Session::decode(&esc(&s.name), "Work", &enc).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn serial_session_round_trips_through_the_ini() {
        let mut c = crate::serial::SerialConfig::new("COM4");
        c.baud = 9600;
        c.parity = crate::serial::Parity::Odd;
        let s = Session { name: "콘솔 케이블".into(), folder: "장비".into(), kind: SessionKind::Serial(c) };
        assert_eq!(s.encode(), " #serial#0%COM4%9600%8%O%1%none");
        let book = parse_ini(&render_ini(&[s.clone()], &[]));
        assert_eq!(book.sessions, vec![s]);
    }

    /// A session name holding "=" survives a save and a load; it used to be
    /// cut at the first "=" and the session was dropped.
    #[test]
    fn session_name_with_equals_sign_round_trips() {
        let mut s = Session::new_ssh("10.0.0.5", 22, "root");
        s.name = "a=b = c".into();
        s.folder = "Work=1".into();
        let shell = Session { name: "x=".into(), folder: String::new(), kind: SessionKind::Shell(LocalShell::Cmd) };
        let sessions = vec![s, shell];
        let book = parse_ini(&render_ini(&sessions, &[]));
        assert_eq!(book.sessions.len(), 2);
        assert!(book.sessions.contains(&sessions[0]));
        assert!(book.sessions.contains(&sessions[1]));
        assert_eq!(book.folders, vec!["Work=1".to_string()]);
    }

    /// A file-transfer line written by an older build is read as the SSH
    /// entry it always meant — there is only one address book.
    #[test]
    fn legacy_file_transfer_line_reads_as_ssh() {
        let s = Session::decode("files", "", " #sftp#0%10.0.0.9%2222%bob%key%").unwrap();
        match &s.kind {
            SessionKind::Ssh { host, port, user, key_file, command, .. } => {
                assert_eq!(host, "10.0.0.9");
                assert_eq!(*port, 2222);
                assert_eq!(user, "bob");
                assert_eq!(key_file, "key");
                assert!(command.is_empty());
            }
            other => panic!("expected an SSH entry, got {other:?}"),
        }
    }

    #[test]
    fn host_from_text_accepts_server_forms() {
        assert_eq!(host_from_text("203.0.113.10"), Some(("203.0.113.10".into(), 22, "".into())));
        assert_eq!(host_from_text("root@10.0.0.1:2222"), Some(("10.0.0.1".into(), 2222, "root".into())));
        assert_eq!(host_from_text("  example.org  "), Some(("example.org".into(), 22, "".into())));
        assert_eq!(host_from_text("bob@srv"), Some(("srv".into(), 22, "bob".into())));
        assert_eq!(host_from_text("localhost"), Some(("localhost".into(), 22, "".into())));
        assert_eq!(host_from_text("LocalHost"), Some(("LocalHost".into(), 22, "".into())));
    }

    #[test]
    fn host_from_text_rejects_non_servers() {
        assert_eq!(host_from_text("My server"), None);
        assert_eq!(host_from_text("PowerShell"), None);
        assert_eq!(host_from_text("Git Bash"), None);
        assert_eq!(host_from_text(""), None);
        assert_eq!(host_from_text("   "), None);
        assert_eq!(host_from_text("root@"), None);
        assert_eq!(host_from_text("srv:99999"), None);
        assert_eq!(host_from_text("bob@srv:0"), None);
    }

    /// A session with a jump host keeps it through a save and a load, and a
    /// direct session's line is the same as before the field existed.
    #[test]
    fn jump_host_round_trips() {
        let mut s = Session::new_ssh("10.1.0.5", 22, "root");
        s.kind = SessionKind::Ssh {
            host: "10.1.0.5".into(),
            port: 22,
            user: "root".into(),
            key_file: String::new(),
            command: String::new(),
            jump: "admin@gw.example.com:2222".into(),
        };
        let enc = s.encode();
        assert!(enc.ends_with("%admin@gw.example.com:2222"));
        assert_eq!(Session::decode("x", "", &enc).unwrap().kind, s.kind);
        let direct = Session::new_ssh("h", 22, "u");
        assert_eq!(direct.encode(), " #109#0%h%22%u%%");
    }

    const SSH: &str = r"C:\Windows\System32\OpenSSH\ssh.exe";

    /// The legacy options as one string, the way `jump_proxy_command` writes them.
    fn legacy_options() -> String {
        LEGACY_ALGORITHMS.map(|o| format!("-o {o}")).join(" ")
    }

    #[test]
    fn jump_host_goes_through_a_proxy_command_with_the_legacy_options() {
        let args = ssh_args("10.1.0.5", 22, "root", "", "", "admin@gw:2222", SSH);
        let proxy = format!("\"{SSH}\" {} -l admin -p 2222 -W [%h]:%p gw", legacy_options());
        let at = args.iter().position(|a| a.starts_with("ProxyCommand=")).expect("ProxyCommand");
        assert_eq!(args[at - 1], "-o");
        assert_eq!(args[at], format!("ProxyCommand={proxy}"));
        assert!(!args.iter().any(|a| a == "-J"));
        assert_eq!(args.last().unwrap(), "root@10.1.0.5");
    }

    #[test]
    fn jump_host_without_user_takes_no_l_and_uses_its_port() {
        let args = ssh_args("10.1.0.5", 22, "", "", "", "gw:2222", SSH);
        let proxy = format!("\"{SSH}\" {} -p 2222 -W [%h]:%p gw", legacy_options());
        assert!(args.contains(&format!("ProxyCommand={proxy}")), "{args:?}");
        assert!(!args.iter().any(|a| a == "-l" || a == "-J"));
        let plain = ssh_args("10.1.0.5", 22, "", "", "", "gw", SSH);
        assert!(plain.contains(&format!("ProxyCommand=\"{SSH}\" {} -p 22 -W [%h]:%p gw", legacy_options())));
    }

    #[test]
    fn jump_text_that_is_not_plain_keeps_j() {
        for jump in ["a,b", "[::1]:2222", "a,b@h:2"] {
            let args = ssh_args("10.1.0.5", 22, "", "", "", jump, SSH);
            let at = args.iter().position(|a| a == "-J").unwrap_or_else(|| panic!("-J for {jump}"));
            assert_eq!(args[at + 1], jump);
            assert!(!args.iter().any(|a| a.starts_with("ProxyCommand=")), "{jump}");
        }
    }

    #[test]
    fn injected_jump_text_never_reaches_the_proxy_command() {
        for bad in ["h -o X=y", "h\"&calc", "u%h@x", "h;calc", "h%p", "u\\x@h", "a@b@h", "-oProxyCommand=x"] {
            let args = ssh_args("10.1.0.5", 22, "", "", "", bad, SSH);
            assert!(!args.iter().any(|a| a.starts_with("ProxyCommand=")), "{bad}: {args:?}");
            assert!(!args.contains(&"X=y".to_string()), "{bad}: {args:?}");
        }
        // Text that starts with '-' is dropped, as before.
        let args = ssh_args("h", 22, "", "", "", "-oProxyCommand=x", SSH);
        assert!(!args.iter().any(|a| a == "-J"));
        // Text with a space is passed to -J as one argument, as before.
        let args = ssh_args("h", 22, "", "", "", "h -o X=y", SSH);
        let at = args.iter().position(|a| a == "-J").expect("-J");
        assert_eq!(args[at + 1], "h -o X=y");
    }

    #[test]
    fn program_path_is_quoted_and_percent_doubled() {
        let spaced = r"C:\Program Files\OpenSSH\ssh.exe";
        let args = ssh_args("10.1.0.5", 22, "", "", "", "gw", spaced);
        assert!(args.contains(&format!("ProxyCommand=\"{spaced}\" {} -p 22 -W [%h]:%p gw", legacy_options())));
        let pct = ssh_args("10.1.0.5", 22, "", "", "", "gw", r"C:\50%\ssh.exe");
        assert!(pct.contains(&format!("ProxyCommand=\"C:\\50%%\\ssh.exe\" {} -p 22 -W [%h]:%p gw", legacy_options())));
        // A quote cannot be written in the value, so such a program keeps -J.
        let quoted = ssh_args("10.1.0.5", 22, "", "", "", "gw", "a\"b");
        assert!(quoted.iter().any(|a| a == "-J") && !quoted.iter().any(|a| a.starts_with("ProxyCommand=")));
    }

    #[test]
    fn ssh_args_plain_host() {
        assert_eq!(
            ssh_args("10.0.0.1", 22, "", "", "", "", SSH),
            ["-p", "22", "-o", "ServerAliveInterval=60", "-o", "ConnectTimeout=15", "-o", "StrictHostKeyChecking=accept-new", "-o", "KexAlgorithms=+diffie-hellman-group14-sha1,diffie-hellman-group-exchange-sha1,diffie-hellman-group1-sha1", "-o", "HostKeyAlgorithms=+ssh-rsa", "-o", "PubkeyAcceptedKeyTypes=+ssh-rsa", "-o", "Ciphers=+aes128-cbc,aes256-cbc,3des-cbc", "-o", "MACs=+hmac-sha1,hmac-sha1-96", "10.0.0.1"]
        );
    }

    #[test]
    fn ssh_args_with_user_port() {
        let args = ssh_args("10.0.0.1", 2222, "root", "", "", "", SSH);
        assert_eq!(args[1], "2222");
        assert_eq!(args.last().unwrap(), "root@10.0.0.1");
        assert!(!args.iter().any(|a| a == "-t" || a == "-i"));
    }

    #[test]
    fn ssh_args_with_key_and_command() {
        assert_eq!(
            ssh_args("h", 22, "bob", "C:\\keys\\id", "top", "", SSH),
            [
                "-p", "22", "-o", "ServerAliveInterval=60", "-o", "ConnectTimeout=15", "-o",
                "StrictHostKeyChecking=accept-new", "-o", "KexAlgorithms=+diffie-hellman-group14-sha1,diffie-hellman-group-exchange-sha1,diffie-hellman-group1-sha1", "-o", "HostKeyAlgorithms=+ssh-rsa", "-o", "PubkeyAcceptedKeyTypes=+ssh-rsa", "-o", "Ciphers=+aes128-cbc,aes256-cbc,3des-cbc", "-o", "MACs=+hmac-sha1,hmac-sha1-96", "-i", "C:\\keys\\id", "-t", "bob@h", "top"
            ]
        );
    }

    #[test]
    fn ssh_args_command_without_user() {
        assert_eq!(
            ssh_args("h", 2022, "", "", "uptime", "", SSH),
            [
                "-p", "2022", "-o", "ServerAliveInterval=60", "-o", "ConnectTimeout=15", "-o",
                "StrictHostKeyChecking=accept-new", "-o", "KexAlgorithms=+diffie-hellman-group14-sha1,diffie-hellman-group-exchange-sha1,diffie-hellman-group1-sha1", "-o", "HostKeyAlgorithms=+ssh-rsa", "-o", "PubkeyAcceptedKeyTypes=+ssh-rsa", "-o", "Ciphers=+aes128-cbc,aes256-cbc,3des-cbc", "-o", "MACs=+hmac-sha1,hmac-sha1-96", "-t", "h", "uptime"
            ]
        );
    }

    /// Checks the arguments against the real OpenSSH client; `-G` prints the
    /// resolved config without connecting. Skipped where it is not installed.
    #[test]
    fn ssh_args_resolve_with_openssh() {
        let ssh = std::path::Path::new(r"C:\Windows\System32\OpenSSH\ssh.exe");
        if !ssh.exists() {
            return;
        }
        let out = std::process::Command::new(ssh)
            .arg("-G")
            .args(ssh_args("10.0.0.1", 2222, "root", "", "", "", SSH))
            .output()
            .expect("run ssh.exe -G");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(out.status.success(), "ssh -G failed: {}", String::from_utf8_lossy(&out.stderr));
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for want in ["port 2222", "user root", "hostname 10.0.0.1"] {
            assert!(lines.contains(&want), "missing `{want}` in ssh -G output:\n{text}");
        }
    }

    /// The jump host's ProxyCommand as the real client reads it back. `-G`
    /// prints the resolved config and makes no connection; `-F NUL` keeps the
    /// developer's own ~/.ssh/config out of it.
    #[test]
    fn jump_proxy_command_reads_back_with_openssh() {
        let ssh = std::path::Path::new(r"C:\Windows\System32\OpenSSH\ssh.exe");
        if !ssh.exists() {
            return;
        }
        let out = std::process::Command::new(ssh)
            .args(["-G", "-F", "NUL"])
            .args(ssh_args("10.0.0.1", 6622, "root", "", "", "admin@gw:2222", SSH))
            .output()
            .expect("run ssh.exe -G");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(out.status.success(), "ssh -G failed: {}", String::from_utf8_lossy(&out.stderr));
        let want = format!("proxycommand \"{SSH}\" {} -l admin -p 2222 -W [%h]:%p gw", legacy_options());
        assert!(text.lines().any(|l| l.trim() == want), "missing `{want}` in ssh -G output:\n{text}");
    }

    /// What an old Sun_SSH 1.1 server offers. Each list OpenSSH ends up with
    /// (`ssh -G`, no connection) must share at least one name with it, or the
    /// connection fails with "Unable to negotiate".
    #[test]
    fn ssh_args_reach_an_old_sun_ssh_server() {
        let ssh = std::path::Path::new(r"C:\Windows\System32\OpenSSH\ssh.exe");
        if !ssh.exists() {
            return;
        }
        let offer = [
            ("kexalgorithms", "gss-group1-sha1-x,diffie-hellman-group-exchange-sha1,diffie-hellman-group14-sha1,diffie-hellman-group1-sha1"),
            ("hostkeyalgorithms", "ssh-rsa,ssh-dss"),
            ("ciphers", "aes128-ctr,aes128-cbc,arcfour,3des-cbc,blowfish-cbc,aes192-ctr,aes192-cbc,aes256-ctr,aes256-cbc"),
            ("macs", "hmac-md5,hmac-sha1,hmac-sha1-96,hmac-md5-96"),
        ];
        let out = std::process::Command::new(ssh)
            .arg("-G")
            .args(ssh_args("10.0.0.1", 6622, "root", "", "", "", SSH))
            .output()
            .expect("run ssh.exe -G");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(out.status.success(), "ssh -G failed: {}", String::from_utf8_lossy(&out.stderr));
        for (key, server) in offer {
            let ours = text
                .lines()
                .find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix(' ')))
                .unwrap_or_else(|| panic!("no `{key}` in ssh -G output"));
            let common = ours.split(',').any(|a| server.split(',').any(|b| a == b));
            assert!(common, "{key}: ours {ours} / server {server}");
        }
    }

    fn in_folder(name: &str, folder: &str) -> Session {
        Session { folder: folder.to_string(), ..Session::new_ssh(name, DEFAULT_SSH_PORT, "") }
    }

    #[test]
    fn folder_file_round_trip_keeps_sessions_and_empty_folder() {
        let sessions = vec![in_folder("web", ""), in_folder("db", "Work")];
        let folders = vec!["Work".to_string(), "Empty".to_string()];
        let text = render_ini(&sessions, &folders);
        let book = parse_ini(&text);
        assert_eq!(book.sessions, sessions);
        assert_eq!(book.folders, ["Empty", "Work"]);
        assert_eq!(render_ini(&book.sessions, &book.folders), text);
    }

    #[test]
    fn render_writes_an_empty_folder_section() {
        assert_eq!(
            render_ini(&[], &["Empty".to_string()]),
            "[Bookmarks]\r\nSubRep=\r\nImgNum=42\r\n\r\n[Bookmarks_1]\r\nSubRep=Empty\r\nImgNum=41\r\n\r\n"
        );
    }

    #[test]
    fn nested_subrep_parses_and_the_tree_adds_the_parent() {
        let text = "[Bookmarks_3]\r\nSubRep=A\\B\r\nImgNum=41\r\nweb= #109#0%web%22%%%\r\n\r\n";
        let book = parse_ini(text);
        assert_eq!(book.folders, ["A\\B"]);
        assert_eq!(book.sessions, vec![in_folder("web", "A\\B")]);
        assert_eq!(folder_tree(&book.sessions, &book.folders), ["A", "A\\B"]);
    }

    #[test]
    fn folder_tree_is_sorted_and_unique() {
        let sessions = vec![in_folder("a", "B\\C"), in_folder("b", "B")];
        let folders = vec!["B".to_string(), String::new()];
        assert_eq!(folder_tree(&sessions, &folders), ["B", "B\\C"]);
    }

    #[test]
    fn folder_path_helpers() {
        assert_eq!(folder_parent("A\\B"), "A");
        assert_eq!(folder_parent("A\\B\\C"), "A\\B");
        assert_eq!(folder_parent("A"), "");
        assert_eq!(folder_parent(""), "");
        assert_eq!(folder_leaf("A\\B"), "B");
        assert_eq!(folder_leaf("A"), "A");
        assert_eq!(folder_join("", "X"), "X");
        assert_eq!(folder_join("A", "X"), "A\\X");
    }

    #[test]
    fn is_in_folder_checks_whole_levels() {
        assert!(is_in_folder("anything", ""));
        assert!(is_in_folder("A", "A"));
        assert!(is_in_folder("A\\B", "A"));
        assert!(!is_in_folder("AB", "A"));
    }

    #[test]
    fn folder_names_are_checked() {
        assert_eq!(check_folder_name(" Work "), Ok("Work".to_string()));
        assert_eq!(check_folder_name("   "), Err("폴더 이름을 입력하세요.".to_string()));
        for bad in ["a\\b", "[x]", "a=b", "tab\there"] {
            assert!(check_folder_name(bad).is_err(), "{bad:?} should be rejected");
        }
        assert!(check_folder_name(&"a".repeat(FOLDER_NAME_MAX)).is_ok());
        assert_eq!(
            check_folder_name(&"a".repeat(FOLDER_NAME_MAX + 1)),
            Err(format!("폴더 이름은 {FOLDER_NAME_MAX}자까지 쓸 수 있습니다."))
        );
    }

    #[test]
    fn renaming_a_folder_moves_its_subfolders_and_sessions() {
        let mut sessions = vec![in_folder("web", "A"), in_folder("db", "A\\B"), in_folder("mail", "AB"), in_folder("top", "")];
        let mut folders = vec!["A".to_string(), "A\\B".to_string(), "AB".to_string()];
        rename_folder(&mut sessions, &mut folders, "A", "Z");
        let paths: Vec<&str> = sessions.iter().map(|s| s.folder.as_str()).collect();
        assert_eq!(paths, ["Z", "Z\\B", "AB", ""]);
        assert_eq!(folders, ["Z", "Z\\B", "AB"]);
    }

    #[test]
    fn renaming_onto_an_existing_folder_drops_the_duplicate() {
        let mut folders = vec!["A".to_string(), "Z".to_string()];
        rename_folder(&mut [], &mut folders, "A", "Z");
        assert_eq!(folders, ["Z"]);
    }

    #[test]
    fn removing_a_folder_moves_its_sessions_to_the_parent() {
        let mut sessions = vec![in_folder("web", "A\\B"), in_folder("db", "A"), in_folder("mail", "AB")];
        let mut folders = vec!["A".to_string(), "A\\B".to_string(), "AB".to_string()];
        remove_folder(&mut sessions, &mut folders, "A");
        assert_eq!(folders, ["AB"]);
        let placed: Vec<(&str, &str)> = sessions.iter().map(|s| (s.name.as_str(), s.folder.as_str())).collect();
        assert_eq!(placed, [("web", ""), ("db", ""), ("mail", "AB")]);
    }

    #[test]
    fn removing_a_subfolder_moves_its_sessions_up_one_level() {
        let mut sessions = vec![in_folder("web", "A\\B\\C")];
        let mut folders = vec!["A\\B".to_string()];
        remove_folder(&mut sessions, &mut folders, "A\\B");
        assert!(folders.is_empty());
        assert_eq!(sessions, vec![in_folder("web", "A")]);
    }
}
