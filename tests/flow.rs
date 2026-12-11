use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Node {
    dir: PathBuf,
    child: Option<Child>,
}

impl Node {
    fn new(name: &str) -> Node {
        let dir = std::env::temp_dir().join(format!("porter-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Node { dir, child: None }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_porter"));
        command.args(args).env("PORTER_CONFIG", self.dir.join("porter.json")).env("PORTER_SOCKET", self.dir.join("porter.sock"));
        command
    }

    fn porter(&self, args: &[&str]) -> (bool, String) {
        let output = self.command(args).output().unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        (output.status.success(), text)
    }

    fn expect(&self, args: &[&str]) -> String {
        let (ok, text) = self.porter(args);
        assert!(ok, "porter {args:?} failed: {text}");
        text
    }

    fn edit(&self, change: impl FnOnce(&mut serde_json::Value)) {
        let path = self.dir.join("porter.json");
        let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        change(&mut value);
        std::fs::write(&path, value.to_string()).unwrap();
    }

    fn start(&mut self) {
        let log = std::fs::File::create(self.dir.join("log")).unwrap();
        self.child = Some(self.command(&["run"]).stdout(Stdio::null()).stderr(log).spawn().unwrap());
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.dir.join("porter.sock").exists() {
            assert!(Instant::now() < deadline, "porter did not start");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn until(&self, args: &[&str], wanted: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let (_, text) = self.porter(args);
            if text.contains(wanted) {
                return text;
            }
            assert!(Instant::now() < deadline, "never saw {wanted:?}, last output: {text}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn varint(out: &mut Vec<u8>, mut value: u32) {
    loop {
        if value & !0x7F == 0 {
            out.push(value as u8);
            return;
        }
        out.push((value as u8 & 0x7F) | 0x80);
        value >>= 7;
    }
}

fn handshake(host: &str) -> Vec<u8> {
    let mut body = vec![0x00];
    varint(&mut body, 769);
    varint(&mut body, host.len() as u32);
    body.extend_from_slice(host.as_bytes());
    body.extend_from_slice(&25565u16.to_be_bytes());
    varint(&mut body, 2);
    let mut out = Vec::new();
    varint(&mut out, body.len() as u32);
    out.extend_from_slice(&body);
    out
}

fn echo_tcp() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                while let Ok(n) = stream.read(&mut buf) {
                    if n == 0 || stream.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            });
        }
    });
    port
}

fn echo_udp() -> u16 {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut buf = [0u8; 2048];
        while let Ok((n, from)) = socket.recv_from(&mut buf) {
            let _ = socket.send_to(&buf[..n], from);
        }
    });
    port
}

fn player(java: u16, host: &str, payload: &[u8], expect: usize) -> Vec<u8> {
    let mut stream = TcpStream::connect(("127.0.0.1", java)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut sent = handshake(host);
    sent.extend_from_slice(payload);
    stream.write_all(&sent).unwrap();
    let mut got = vec![0u8; expect];
    stream.read_exact(&mut got).unwrap();
    got
}

#[test]
fn players_reach_servers_behind_a_client() {
    let (control, java, bedrock, voice) = (free_port(), free_port(), free_port(), free_port());
    let (game_tcp, game_udp) = (echo_tcp(), echo_udp());

    let mut server = Node::new("server");
    server.expect(&["init", "server"]);
    server.edit(|c| {
        c["listen"] = format!("127.0.0.1:{control}").into();
        c["javaListen"] = format!("127.0.0.1:{java}").into();
    });
    let made = server.expect(&["token", "new", "home"]);
    let token = made.split_whitespace().find(|w| w.len() == 73 && w.as_bytes()[8] == b'.').unwrap().to_string();
    server.start();

    let mut client = Node::new("client");
    client.expect(&["init", "client"]);
    client.start();
    let linked = client.expect(&["connect", &format!("127.0.0.1:{control}"), "--token", &token]);
    assert!(linked.contains("Connected to"), "{linked}");

    let to = format!("127.0.0.1:{game_tcp}");
    assert!(client.expect(&["add", "java", "Play.Test", "--to", &to]).contains("is live"));
    assert!(client.expect(&["add", "java", "proxied.test", "--to", &to, "--proxy-protocol"]).contains("is live"));
    let udp_to = format!("127.0.0.1:{game_udp}");
    assert!(client.expect(&["add", "bedrock", &bedrock.to_string(), "--to", &udp_to]).contains("is live"));

    let voice_to = format!("127.0.0.1:{game_udp}");
    assert!(client.expect(&["add", "udp", &voice.to_string(), "--to", &voice_to]).contains("now reaches"));

    let mut sent = handshake("play.test");
    sent.extend_from_slice(b"hello");
    assert_eq!(player(java, "play.test", b"hello", sent.len()), sent);

    let plain = handshake("proxied.test").len() + 1;
    let proxied = player(java, "proxied.test", b"x", 28 + plain);
    assert_eq!(&proxied[..12], b"\r\n\r\n\0\r\nQUIT\n");
    assert_eq!(&proxied[16..20], &[127, 0, 0, 1]);

    let mut stranger = TcpStream::connect(("127.0.0.1", java)).unwrap();
    stranger.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    stranger.write_all(&handshake("nobody.test")).unwrap();
    let mut refusal = Vec::new();
    let _ = stranger.read_to_end(&mut refusal);
    assert!(String::from_utf8_lossy(&refusal).contains("No server is linked"));

    let phone = UdpSocket::bind("127.0.0.1:0").unwrap();
    phone.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    phone.send_to(b"unconnected ping", ("127.0.0.1", bedrock)).unwrap();
    let mut buf = [0u8; 64];
    let (n, _) = phone.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"unconnected ping");

    phone.send_to(b"voice packet", ("127.0.0.1", voice)).unwrap();
    let (n, _) = phone.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"voice packet");

    let status = client.expect(&["status"]);
    assert!(status.contains("Connected to") && status.contains("play.test"), "{status}");
    assert!(server.expect(&["clients"]).contains("home"));
    assert!(client.porter(&["add", "java", "play.test"]).1.contains("already"));

    server.expect(&["token", "revoke", "home"]);
    client.until(&["status"], "Not connected");
}
