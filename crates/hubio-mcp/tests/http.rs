//! The whole way: HTTP, hubio-mcpd, the core's socket, a real folder.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use hubio_core::audit::AuditLog;
use hubio_core::client::CoreClient;
use hubio_core::identity::IdentityMode;
use hubio_core::policy::Policy;
use hubio_core::protocol::{ConnectionAccess, Request, Resolution};
use serde_json::{Value, json};

struct Machine {
    dir: tempfile::TempDir,
    socket: PathBuf,
    address: SocketAddr,
    token: String,
}

fn machine() -> Machine {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("home/Documents/Docs")).unwrap();
    let mut core = hubio_core::Core::new(Policy::default(), AuditLog::in_memory());
    core.load_components(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../components"))
        .unwrap();
    core.set_home(dir.path().join("home")).unwrap();
    let socket = dir.path().join("hubio.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let core = Arc::new(Mutex::new(core));
    std::thread::spawn(move || {
        hubio_core::server::serve_listener(listener, core, IdentityMode::Declared)
    });
    let (tell, told) = std::sync::mpsc::channel();
    let to = socket.clone();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tell.send(listener.local_addr().unwrap()).unwrap();
            hubio_mcp::http::serve(listener, to).await.unwrap();
        });
    });
    let mut m = Machine {
        dir,
        socket,
        address: told.recv().unwrap(),
        token: String::new(),
    };
    m.token = m.core(&Request::CreateConnection {
        name: "Claude".into(),
        access: ConnectionAccess::Full,
        home: Default::default(),
        memory: Default::default(),
        profile: Default::default(),
        threads: Default::default(),
        timeline: Default::default(),
        appearance: Default::default(),
        review: true,
    })["token"]
        .as_str()
        .unwrap()
        .to_owned();
    m
}

impl Machine {
    fn core(&self, request: &Request) -> Value {
        let r = CoreClient::connect(&self.socket)
            .unwrap()
            .call(request)
            .unwrap();
        assert!(r.ok, "{:?}", r.error);
        r.result.unwrap()
    }

    fn post(&self, path: &str, headers: &[(&str, &str)], body: &Value) -> String {
        let body = body.to_string();
        let mut stream = TcpStream::connect(self.address).unwrap();
        let mut head = format!(
            "POST {path} HTTP/1.1\r\nconnection: close\r\ncontent-type: application/json\r\naccept: application/json, text/event-stream\r\ncontent-length: {}\r\n",
            body.len()
        );
        if !headers.iter().any(|(k, _)| *k == "host") {
            head.push_str(&format!("host: {}\r\n", self.address));
        }
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        stream
            .write_all(format!("{head}\r\n{body}").as_bytes())
            .unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    /// A request as the 2026-07-28 specification has them.
    fn mcp(&self, method: &str, name: Option<&str>, mut params: Value) -> String {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
            "io.modelcontextprotocol/clientCapabilities": {}
        });
        let auth = format!("Bearer {}", self.token);
        let mut headers = vec![
            ("authorization", auth.as_str()),
            ("mcp-protocol-version", "2026-07-28"),
            ("mcp-method", method),
        ];
        headers.extend(name.map(|n| ("mcp-name", n)));
        self.post(
            "/mcp",
            &headers,
            &json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}),
        )
    }

    fn tool(&self, name: &str, arguments: Value) -> String {
        self.mcp(
            "tools/call",
            Some(name),
            json!({"name": name, "arguments": arguments}),
        )
    }
}

#[test]
fn nobody_gets_in_without_a_token_or_from_a_web_page() {
    let m = machine();
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}});
    let good = format!("Bearer {}", m.token);
    let auth = ("authorization", good.as_str());
    let status =
        |headers: &[(&str, &str)], path: &str| m.post(path, headers, &hello)[9..12].to_owned();
    assert_eq!(status(&[], "/mcp"), "401");
    assert_eq!(
        status(&[("authorization", "Bearer hubio_0")], "/mcp"),
        "401"
    );
    assert_eq!(status(&[auth], "/"), "404");
    assert_eq!(
        status(&[auth, ("origin", "https://evil.example")], "/mcp"),
        "403"
    );
    assert_eq!(status(&[auth, ("host", "evil.example")], "/mcp"), "403");
    // A client of the previous specification still gets in.
    let old = m.post("/mcp", &[auth], &hello);
    assert!(
        old.contains("200 OK") && old.contains("work_start"),
        "{old}"
    );
}

#[test]
fn an_agent_writes_a_file_once_the_user_agrees() {
    let m = machine();
    let found = m.mcp("server/discover", None, json!({}));
    assert!(found.contains("2026-07-28"), "{found}");
    let tools = m.mcp("tools/list", None, json!({}));
    assert!(
        tools.contains("\"fs_write\"") && tools.contains("readOnlyHint"),
        "{tools}"
    );
    let started = m.tool("work_start", json!({"title": "Write a note"}));
    assert!(started.contains("200 OK"), "{started}");

    // The call stays open while the user decides, then returns the result.
    let file = m.dir.path().join("home/Documents/Docs/a.md");
    let written = std::thread::scope(|s| {
        let call = s.spawn(|| {
            m.tool(
                "fs_write",
                json!({"path": "~/Documents/Docs/a.md", "content": "hello"}),
            )
        });
        let request = loop {
            let pending = m.core(&Request::ListPending);
            if let Some(r) = pending[0]["request"].as_u64() {
                break r;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(!file.exists());
        m.core(&Request::Resolve {
            request,
            approve: true,
            decision: Some(Resolution::Once),
        });
        call.join().unwrap()
    });
    assert!(written.contains("\"isError\":false"), "{written}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "hello");
    let end = m.tool("work_finish", json!({"summary": "Wrote a.md."}));
    assert!(end.contains("finished"), "{end}");
}
