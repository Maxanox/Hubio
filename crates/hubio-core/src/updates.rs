//! System updates (Settings › Updates): the core only relays a closed list
//! of actions to `hubio-updaterd`, the one service that may change the
//! system. See docs/mises-a-jour.md.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use hubio_protocol::updates::UpdateAction;
use serde_json::json;

use crate::core::{Core, Step};
use crate::protocol::Response;

/// The daemon answers at once, except for reading the status of bootc;
/// downloads go on in the background.
const TIMEOUT: Duration = Duration::from_secs(30);

/// A request for `hubio-updaterd`, to run off-lock.
#[derive(Debug)]
pub struct UpdateTicket {
    socket: PathBuf,
    action: UpdateAction,
}

impl UpdateTicket {
    pub fn run(&self) -> Response {
        self.ask()
            .unwrap_or_else(|e| Response::err(format!("the update service doesn't answer: {e}")))
    }

    fn ask(&self) -> anyhow::Result<Response> {
        let mut stream = UnixStream::connect(&self.socket)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        stream.write_all(format!("{}\n", serde_json::to_string(&self.action)?).as_bytes())?;
        let mut answer = String::new();
        BufReader::new(stream).read_line(&mut answer)?;
        let mut response: Response = serde_json::from_str(&answer)?;
        if let Some(result) = &mut response.result {
            result["configured"] = json!(true);
        }
        Ok(response)
    }
}

impl Core {
    /// Where to reach `hubio-updaterd`.
    pub fn set_updater(&mut self, socket: impl Into<PathBuf>) {
        self.updater = Some(socket.into());
    }

    pub(crate) fn updates(&mut self, action: UpdateAction) -> anyhow::Result<Step> {
        let Some(socket) = self.updater.clone() else {
            anyhow::ensure!(
                action == UpdateAction::Get,
                "this Hubio doesn't update itself"
            );
            return Ok(Step::Reply(Response::ok(json!({"configured": false}))));
        };
        if action != UpdateAction::Get {
            // Before asking: a restart could cut the entry.
            let mut event = serde_json::to_value(action)?;
            event["type"] = json!("system_update_asked");
            self.audit("user", event)?;
        }
        Ok(Step::RunUpdate(UpdateTicket { socket, action }))
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;

    use super::*;
    use crate::audit::AuditLog;
    use crate::policy::Policy;
    use crate::protocol::Request;

    fn request(text: &str) -> Request {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn relays_only_known_actions() {
        let mut core = Core::new(Policy::default(), AuditLog::in_memory());
        let get = r#"{"method":"updates","params":{"action":"get"}}"#;
        let download = r#"{"method":"updates","params":{"action":"download"}}"#;
        // Without the service: said, not pretended.
        let r = core.handle(request(get));
        assert_eq!(r.result.unwrap()["configured"], false);
        assert!(!core.handle(request(download)).ok);

        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("u.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let service = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            (&stream)
                .write_all(b"{\"ok\":true,\"result\":{\"busy\":\"downloading\"}}\n")
                .unwrap();
            line
        });
        core.set_updater(&socket);
        let r = core.handle(request(download));
        assert_eq!(r.result.unwrap()["busy"], "downloading");
        assert_eq!(service.join().unwrap(), "{\"action\":\"download\"}\n");
        // The service has gone.
        let r = core.handle(request(get));
        assert!(r.error.unwrap().contains("doesn't answer"));

        assert!(
            serde_json::from_str::<Request>(
                r#"{"method":"updates","params":{"action":"switch","image":"x"}}"#
            )
            .is_err()
        );
    }
}
