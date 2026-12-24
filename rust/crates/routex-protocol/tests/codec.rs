use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use routex_protocol::{
    MESSAGE_LIMIT, ProtocolError, Reply, Request, RpcClient, Selector, decode_reply,
    decode_request, encode_reply, encode_request,
};
use serde_json::{Value, json};

fn fixtures() -> Vec<Value> {
    let manifest: Value =
        serde_json::from_str(include_str!("../../../fixtures/protocol/frames.txt")).unwrap();
    manifest["fixtures"].as_array().unwrap().clone()
}

fn fixture(name: &str) -> Value {
    fixtures()
        .into_iter()
        .find(|item| item["name"] == name)
        .unwrap_or_else(|| panic!("missing fixture {name}"))
}

fn fixture_frame(name: &str) -> Vec<u8> {
    fixture(name)["frame"].as_str().unwrap().as_bytes().to_vec()
}

#[test]
fn every_request_fixture_decodes_with_method_and_params() {
    let all = fixtures();
    let requests: Vec<&Value> = all
        .iter()
        .filter(|item| item["kind"] == "request")
        .collect();
    assert!(requests.len() >= 18);
    for item in &requests {
        let name = item["name"].as_str().unwrap();
        let frame = item["frame"].as_str().unwrap().as_bytes();
        let request = decode_request(frame).unwrap_or_else(|err| panic!("{name}: {err}"));
        assert_eq!(request.method, item["method"].as_str().unwrap(), "{name}");
        assert!(!request.id.is_empty(), "{name}");
        // Encoding the decoded request again keeps the same JSON fields.
        let encoded = encode_request(&request).unwrap();
        assert_eq!(encoded.last(), Some(&b'\n'), "{name}");
        let expected: Value = serde_json::from_str(item["frame"].as_str().unwrap()).unwrap();
        let actual: Value = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(actual, expected, "{name}");
    }

    let attach = decode_request(&fixture_frame("attach_request")).unwrap();
    assert_eq!(attach.id, "attach-1");
    assert_eq!(attach.engine_instance_id, "inst-1");
    assert_eq!(attach.epoch, 0);
    assert!(attach.revision.is_none());

    let start = decode_request(&fixture_frame("start_request")).unwrap();
    let revision = start.revision.unwrap();
    assert_eq!(revision.number, 7);
    assert_eq!(revision.config.lines.len(), 2);
    assert_eq!(revision.config.lines[0].id, "A");
    assert_eq!(revision.config.lines[0].interface, "Ethernet");
    assert_eq!(
        revision
            .config
            .app_lines
            .get("c:\\apps\\game.exe")
            .map(String::as_str),
        Some("A")
    );
    assert_eq!(revision.config.shares.get("A"), Some(&500000));
    assert!(revision.config.combine);
    assert!(revision.config.auto_balance);
    assert!(revision.config.ipv6);
    assert_eq!(revision.hash, routex_domain::policy::hash(&revision.config));

    let apply = decode_request(&fixture_frame("apply_request")).unwrap();
    let apply_rev = apply.revision.unwrap();
    assert_eq!(apply_rev.number, 8);
    assert!(!apply_rev.config.ipv6);

    let stop = decode_request(&fixture_frame("stop_request")).unwrap();
    assert_eq!(stop.method, "stop");
    assert_eq!(stop.epoch, 1);

    let close = decode_request(&fixture_frame("closeFlows_request")).unwrap();
    assert_eq!(close.op_id, "closure-1");
    assert_eq!(close.started_before, 42);
    assert_eq!(
        close.selector,
        Selector {
            ids: vec![7, 8],
            line: "A".to_string(),
            app: "c:\\apps\\game.exe".to_string(),
            not_line: String::new(),
            source: "198.18.0.2".to_string(),
            ipv6: false,
            outside_only: false,
        }
    );

    let ack = decode_request(&fixture_frame("ackTotals_request")).unwrap();
    assert_eq!(ack.op_id, "ack-op-1");
    assert_eq!(ack.receipt, "receipt-1");

    let creds = decode_request(&fixture_frame("setProxyCredentials_request")).unwrap();
    assert_eq!(creds.credentials["proxy-A"].username, "user");
    assert_eq!(creds.credentials["proxy-A"].password, "pass");

    let test_proxy = decode_request(&fixture_frame("testProxy_request")).unwrap();
    assert_eq!(test_proxy.listen, "127.0.0.1:0");
    assert_eq!(test_proxy.op_id, "testproxy-op-1");

    let test_fault = decode_request(&fixture_frame("testFault_request")).unwrap();
    assert_eq!(test_fault.fault, Some(json!({ "kind": "crash" })));

    let test_line = decode_request(&fixture_frame("testProxyLine_request")).unwrap();
    let proxy_test = test_line.proxy_test.unwrap();
    assert_eq!(proxy_test.line.protocol, "socks5");
    assert_eq!(proxy_test.line.server, "127.0.0.1:1080");
    assert_eq!(proxy_test.line.carrier, "local");
    assert_eq!(proxy_test.username, "user");
    assert_eq!(proxy_test.password, "pass");
    assert_eq!(proxy_test.target, "example.com:443");

    for method in ["renew", "version", "status"] {
        let request = decode_request(&fixture_frame(&format!("{method}_request"))).unwrap();
        assert_eq!(request.method, method);
        assert_eq!(request.engine_instance_id, "inst-1");
        assert_eq!(request.epoch, 1);
    }

    let flows = decode_request(&fixture_frame("flows_request")).unwrap();
    assert_eq!(flows.cursor, "cursor-1");
    assert!(!flows.all);

    let flows_all = decode_request(&fixture_frame("flows_all_request")).unwrap();
    assert_eq!(flows_all.cursor, "cursor-2");
    assert!(flows_all.all);

    let totals = decode_request(&fixture_frame("totals_request")).unwrap();
    assert_eq!(totals.cursor, "totals-1");

    let stats = decode_request(&fixture_frame("stats_request")).unwrap();
    assert_eq!(stats.method, "stats");

    let predict = decode_request(&fixture_frame("predict_request")).unwrap();
    assert_eq!(predict.app, "c:\\apps\\game.exe");

    let probe = decode_request(&fixture_frame("probe_request")).unwrap();
    assert_eq!(probe.line, "A");
    assert_eq!(probe.operator, "download");
    assert_eq!(probe.target, "1.1.1.1:443");
    assert!(probe.quick);
    assert!(probe.custom);
}

#[test]
fn every_reply_fixture_decodes_and_encodes_canonically() {
    let all = fixtures();
    let replies: Vec<&Value> = all.iter().filter(|item| item["kind"] == "reply").collect();
    assert!(replies.len() >= 20);
    for item in &replies {
        let name = item["name"].as_str().unwrap();
        let frame = item["frame"].as_str().unwrap().as_bytes();
        let reply = decode_reply(frame).unwrap_or_else(|err| panic!("{name}: {err}"));
        assert!(!reply.id.is_empty(), "{name}");
        let encoded = encode_reply(&reply).unwrap();
        assert_eq!(encoded.last(), Some(&b'\n'), "{name}");
        let expected: Value = serde_json::from_str(item["frame"].as_str().unwrap()).unwrap();
        let actual: Value = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(actual, expected, "{name}");
    }

    let error = decode_reply(&fixture_frame("closeFlows_error_reply")).unwrap();
    assert_eq!(error.id, "close-1");
    assert_eq!(error.error, "opId required");
    assert!(error.result.is_null());
    let attach_error = decode_reply(&fixture_frame("attach_error_reply")).unwrap();
    assert_eq!(attach_error.error, "attach refused");

    let stop = decode_reply(&fixture_frame("stop_reply")).unwrap();
    assert_eq!(stop.result, json!(true));

    let status = decode_reply(&fixture_frame("status_reply")).unwrap();
    assert_eq!(status.result["status"], "on");
    assert_eq!(status.result["appliedRevision"]["n"], 7);

    let totals = decode_reply(&fixture_frame("totals_reply")).unwrap();
    assert_eq!(totals.result["engineInstanceId"], "inst-1");
    assert_eq!(totals.result["receipt"], "receipt-1");

    let large = decode_reply(&fixture_frame("large_flows_reply")).unwrap();
    assert_eq!(large.result["flows"].as_array().unwrap().len(), 250);
    assert_eq!(large.result["cursor"], "next-large");
    let large_bytes = encode_reply(&large).unwrap();
    assert!(large_bytes.len() > 50_000);
    assert!(large_bytes.len() <= MESSAGE_LIMIT);
}

#[test]
fn oversized_frames_are_rejected() {
    let huge = vec![b' '; MESSAGE_LIMIT + 1];
    assert!(
        matches!(decode_request(&huge), Err(ProtocolError(message)) if message.contains("1 MiB"))
    );
    assert!(
        matches!(decode_reply(&huge), Err(ProtocolError(message)) if message.contains("1 MiB"))
    );

    let request = Request {
        id: "big".to_string(),
        method: "flows".to_string(),
        app: "x".repeat(600),
        ..Default::default()
    };
    assert!(
        matches!(encode_request(&request), Err(ProtocolError(message)) if message.contains("invalid request fields"))
    );

    let large_reply = Reply {
        id: "big".to_string(),
        result: json!({ "data": "x".repeat(MESSAGE_LIMIT) }),
        error: String::new(),
    };
    assert!(
        matches!(encode_reply(&large_reply), Err(ProtocolError(message)) if message.contains("reply exceeds 1 MiB"))
    );
}

#[test]
fn malformed_and_invalid_requests_are_rejected() {
    assert!(decode_request(b"{not json\n").is_err());
    assert!(decode_request(b"{\"id\":\"1\",\"method\":\"renew\"}{\"extra\":true}\n").is_err());
    assert!(decode_request(b"{\"id\":\"1\",\"method\":\"renew\",\"unknown\":1}\n").is_err());
    assert!(decode_request(b"{\"method\":\"renew\"}\n").is_err());
    let long_id = format!("{{\"id\":\"{}\",\"method\":\"renew\"}}\n", "a".repeat(129));
    assert!(
        matches!(decode_request(long_id.as_bytes()), Err(ProtocolError(message)) if message == "invalid request fields")
    );
    let long_cursor = format!(
        "{{\"id\":\"1\",\"method\":\"flows\",\"cursor\":\"{}\"}}\n",
        "a".repeat(129)
    );
    assert!(decode_request(long_cursor.as_bytes()).is_err());
    assert!(decode_request(b"{\"id\":\"1\",\"method\":\"setProxyCredentials\",\"credentials\":{\"\":{\"username\":\"u\"}}}\n").is_err());
    assert!(decode_request(b"{\"id\":\"1\",\"method\":\"setProxyCredentials\",\"credentials\":{\"ref\":{\"username\":\"u\",\"password\":\"p\"}}}\n").is_ok());
    assert!(decode_request(b"{\"id\":\"1\",\"method\":\"setProxyCredentials\",\"credentials\":{\"ref\":{\"username\":\"u\",\"pass\":\"p\"}}}\n").is_err());
}

#[test]
fn large_reply_reassembles_when_delivered_in_chunks() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = Vec::new();
        reader.read_until(b'\n', &mut line).unwrap();
        let request = decode_request(&line).unwrap();
        assert_eq!(request.method, "flows");
        assert_eq!(request.cursor, "cursor-1");
        let mut value: Value =
            serde_json::from_str(fixture("large_flows_reply")["frame"].as_str().unwrap()).unwrap();
        value["id"] = json!(request.id);
        let mut frame = serde_json::to_vec(&value).unwrap();
        frame.push(b'\n');
        let mut writer = stream;
        for chunk in frame.chunks(113) {
            writer.write_all(chunk).unwrap();
            writer.flush().unwrap();
        }
    });
    let stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let client = RpcClient::from_tcp(stream, None).unwrap();
    let mut request = Request {
        method: "flows".to_string(),
        engine_instance_id: "inst-1".to_string(),
        epoch: 1,
        cursor: "cursor-1".to_string(),
        ..Default::default()
    };
    let reply = client.call(&mut request).unwrap();
    assert_eq!(reply.result["flows"].as_array().unwrap().len(), 250);
    assert_eq!(reply.result["cursor"], "next-large");
    server.join().unwrap();
}

#[test]
fn server_error_reply_becomes_ipc_error_and_id_less_events_are_skipped() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let handler_events = events.clone();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut writer = stream;
        let mut line = Vec::new();
        reader.read_until(b'\n', &mut line).unwrap();
        let request = decode_request(&line).unwrap();
        // An id-less event record comes first and must not resolve the call.
        writer
            .write_all(b"{\"at\":1,\"kind\":\"log\",\"text\":\"hello\"}\n")
            .unwrap();
        let mut error = json!({ "id": request.id, "error": "opId required" });
        let mut bytes = serde_json::to_vec(&error).unwrap();
        bytes.push(b'\n');
        writer.write_all(&bytes).unwrap();
        error["id"] = json!("");
        let _ = error;
    });
    let stream = TcpStream::connect(address).unwrap();
    let client = RpcClient::from_tcp(
        stream,
        Some(Arc::new(move |frame: &[u8]| {
            handler_events.lock().unwrap().push(frame.to_vec());
        })),
    )
    .unwrap();
    let mut request = Request {
        method: "closeFlows".to_string(),
        op_id: "closure-1".to_string(),
        ..Default::default()
    };
    let err = client.call(&mut request).unwrap_err();
    assert!(err.to_string().starts_with("IPC: "));
    assert!(err.to_string().contains("opId required"));
    server.join().unwrap();
}
