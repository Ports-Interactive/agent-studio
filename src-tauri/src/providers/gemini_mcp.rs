//! Agent Studio's own tools for a Gemini chat (`gemini_acp`): send_files, compare_files and
//! visualize, offered to Antigravity as a session MCP server over HTTP on loopback, for one reply.
//! Requests carry a secret bearer token; each call goes to the reply, which answers it only for
//! its own session. WSL does not share this computer's loopback, so only a native Antigravity
//! gets the server.
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};

/// The server's name, as Antigravity names its tools (`mcp_agent_studio_send_files`).
pub const NAME: &str = "agent_studio";
const ENDED: &str = "This reply has ended, and Agent Studio's tools with it.";

/// A tools/call, for the reply to answer with its text and whether it failed.
pub struct Call {
    /// The Antigravity conversation that called: the reply's session, or one of its sub-agents.
    pub conversation: Option<String>,
    pub name: String,
    pub arguments: Value,
    pub answer: oneshot::Sender<(String, bool)>,
}

pub struct Server {
    port: u16,
    token: String,
    pub calls: mpsc::Receiver<Call>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Server {
    pub async fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let (tx, calls) = mpsc::channel(16);
        let secret = token.clone();
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (tx, secret) = (tx.clone(), secret.clone());
                tokio::spawn(async move {
                    let _ = serve(stream, &secret, &tx).await;
                });
            }
        });
        Ok(Self {
            port,
            token,
            calls,
            task,
        })
    }
    /// The server as `session/new` lists it in `mcpServers`.
    pub fn definition(&self) -> Value {
        json!({"type":"http","name":NAME,"url":format!("http://127.0.0.1:{}/mcp", self.port),
            "headers":[{"name":"Authorization","value":format!("Bearer {}", self.token)}]})
    }
}

/// The tools, each loaded with the session rather than found through Antigravity's tool search.
fn tools() -> Vec<Value> {
    [
        super::sent_files::tool(),
        super::sent_files::compare_tool(),
        super::visualize::tool(),
    ]
    .into_iter()
    .map(|mut tool| {
        tool["_meta"] = json!({"antigravity/alwaysLoad": true});
        tool
    })
    .collect()
}

/// One request, answered with `Connection: close`: Antigravity's client keeps connections alive,
/// and a server that never closes one leaves it waiting.
async fn serve(stream: TcpStream, token: &str, calls: &mpsc::Sender<Call>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    let mut words = line.split_whitespace();
    let (method, path) = (
        words.next().unwrap_or_default(),
        words.next().unwrap_or_default(),
    );
    let (method, path) = (method.to_string(), path.to_string());
    let mut length = None;
    let mut authorized = false;
    let expected = format!("Bearer {token}");
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).await? == 0 {
            return Ok(());
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse::<usize>().ok();
            } else if name.eq_ignore_ascii_case("authorization") {
                authorized = value.trim() == expected;
            }
        }
    }
    let (status, body) = if !authorized {
        ("401 Unauthorized", None)
    } else if method != "POST" {
        ("405 Method Not Allowed", None)
    } else if path != "/mcp" {
        ("404 Not Found", None)
    } else if let Some(length) = length {
        // Visualizations have no size limit, so neither has a request.
        let mut body = vec![0; length];
        reader.read_exact(&mut body).await?;
        match serde_json::from_slice::<Value>(&body) {
            Ok(message) => match answer(&message, calls).await {
                Some(response) => ("200 OK", Some(response.to_string())),
                None => ("202 Accepted", None),
            },
            Err(_) => ("400 Bad Request", None),
        }
    } else {
        ("411 Length Required", None)
    };
    let body = body.unwrap_or_default();
    let kind = if body.is_empty() {
        ""
    } else {
        "Content-Type: application/json\r\n"
    };
    let mut stream = reader.into_inner();
    stream
        .write_all(
            format!(
                "HTTP/1.1 {status}\r\n{kind}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await?;
    stream.shutdown().await
}

/// A JSON-RPC message's answer, or none for a notification.
async fn answer(message: &Value, calls: &mpsc::Sender<Call>) -> Option<Value> {
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "server/discover" | "ping" => json!({}),
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": NAME, "version": env!("CARGO_PKG_VERSION")},
        }),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let mut arguments = params["arguments"].clone();
            // Antigravity may add its own description of a call to every tool's arguments.
            if let Some(fields) = arguments.as_object_mut() {
                fields.remove("toolSummary");
            }
            let (answer, answered) = oneshot::channel();
            let call = Call {
                conversation: params["_meta"]["antigravity.google/conversation_id"]
                    .as_str()
                    .map(String::from),
                name: params["name"].as_str().unwrap_or_default().into(),
                arguments,
                answer,
            };
            let (text, error) = match calls.send(call).await {
                Ok(()) => answered.await.unwrap_or_else(|_| (ENDED.into(), true)),
                Err(_) => (ENDED.into(), true),
            };
            json!({"content":[{"type":"text","text":text}],"isError":error})
        }
        _ => {
            return Some(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}}),
            )
        }
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A raw HTTP exchange with the server, as Antigravity's client makes one.
    async fn exchange(server: &Server, request: String) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", server.port))
            .await
            .unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        response
    }
    fn post(token: &str, body: &Value) -> String {
        let body = body.to_string();
        format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nAccept: application/json, text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len())
    }
    fn json_body(response: &str) -> Value {
        serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    #[tokio::test]
    async fn only_the_token_holder_reaches_the_tools_and_each_answer_closes_its_connection() {
        let mut server = Server::start().await.unwrap();
        let token = server.token.clone();
        let definition = server.definition();
        assert_eq!(definition["type"], "http");
        assert_eq!(definition["name"], NAME);
        assert_eq!(definition["headers"][0]["value"], format!("Bearer {token}"));
        let discover = json!({"jsonrpc":"2.0","id":1,"method":"server/discover","params":{}});
        let refused = exchange(&server, post("wrong", &discover)).await;
        assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
        let get = format!("GET /mcp HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n");
        assert!(exchange(&server, get).await.starts_with("HTTP/1.1 405"));

        let response = exchange(&server, post(&token, &discover)).await;
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(response.contains("Connection: close\r\n"));
        assert_eq!(json_body(&response)["result"], json!({}));
        let init = json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2025-11-25"}});
        let init = json_body(&exchange(&server, post(&token, &init)).await);
        assert_eq!(init["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(init["result"]["serverInfo"]["name"], NAME);
        let note = json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}});
        assert!(exchange(&server, post(&token, &note))
            .await
            .starts_with("HTTP/1.1 202"));
        let list = json!({"jsonrpc":"2.0","id":3,"method":"tools/list","params":{}});
        let list = json_body(&exchange(&server, post(&token, &list)).await);
        let tools = list["result"]["tools"].as_array().unwrap();
        let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["send_files", "compare_files", "visualize"]);
        assert!(tools
            .iter()
            .all(|t| t["_meta"]["antigravity/alwaysLoad"] == true));
        let unknown = json!({"jsonrpc":"2.0","id":4,"method":"resources/list"});
        let unknown = json_body(&exchange(&server, post(&token, &unknown)).await);
        assert_eq!(unknown["error"]["code"], -32601);

        // A call goes to the reply, with its conversation and without Antigravity's summary.
        let call = json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"_meta":{"antigravity.google/conversation_id":"session-1"},"name":"visualize","arguments":{"id":"v","title":"T","html":"<p>x</p>","toolSummary":"Draw"}}});
        let request = post(&token, &call);
        let port = server.port;
        let client = tokio::spawn(async move {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).await.unwrap();
            response
        });
        let received = server.calls.recv().await.unwrap();
        assert_eq!(received.conversation.as_deref(), Some("session-1"));
        assert_eq!(received.name, "visualize");
        assert_eq!(
            received.arguments,
            json!({"id":"v","title":"T","html":"<p>x</p>"})
        );
        received.answer.send(("Shown.".into(), false)).unwrap();
        let response = json_body(&client.await.unwrap());
        assert_eq!(
            response["result"],
            json!({"content":[{"type":"text","text":"Shown."}],"isError":false})
        );
        // Once the reply stops listening, a call is refused rather than left waiting.
        server.calls.close();
        let refused = json_body(&exchange(&server, post(&token, &call)).await);
        assert_eq!(refused["result"]["isError"], true);
        assert_eq!(refused["result"]["content"][0]["text"], ENDED);
    }
}
