use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::auth::Password;
use crate::hood::hex;

pub const MAX_JSON: usize = 4 * 1024 * 1024;
pub const MAX_JSON_BEFORE_HELLO: usize = 64 * 1024;
pub const MAX_DATA: usize = 256 * 1024;

// Frame: u32 LE length of what follows, u8 kind, body. A data body starts with a u32 LE file id.
const KIND_JSON: u8 = 1;
const KIND_DATA: u8 = 2;

#[derive(Debug)]
pub enum Frame {
    Json(Vec<u8>),
    Data { id: u32, payload: Vec<u8> },
}

#[derive(Debug)]
pub enum ProtocolError {
    TooLarge,
    UnknownKind(u8),
    BadJson,
    BadHello,
}

pub struct FrameDecoder {
    buffer: Vec<u8>,
    max_json: usize,
}

impl Default for FrameDecoder {
    fn default() -> Self {
        Self {
            buffer: Vec::new(),
            max_json: MAX_JSON,
        }
    }
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Largest JSON body accepted from now on, at most `MAX_JSON`.
    pub fn set_max_json(&mut self, max: usize) {
        self.max_json = max.min(MAX_JSON);
    }

    /// After an error the decoder is unusable: close the connection.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<Frame>, ProtocolError> {
        self.buffer.extend_from_slice(bytes);
        let mut frames = Vec::new();
        let mut at = 0;
        while let Some((length, rest)) = self.buffer[at..].split_first_chunk::<4>() {
            let length = u32::from_le_bytes(*length) as usize;
            if length == 0 {
                return Err(ProtocolError::BadJson);
            }
            let Some(&kind) = rest.first() else { break };
            match kind {
                KIND_JSON if length - 1 > self.max_json => return Err(ProtocolError::TooLarge),
                KIND_DATA if length < 5 => return Err(ProtocolError::BadJson),
                KIND_DATA if length - 5 > MAX_DATA => return Err(ProtocolError::TooLarge),
                KIND_JSON | KIND_DATA => {}
                other => return Err(ProtocolError::UnknownKind(other)),
            }
            let Some(body) = rest.get(1..length) else {
                break;
            };
            frames.push(match body.split_first_chunk::<4>() {
                Some((id, payload)) if kind == KIND_DATA => Frame::Data {
                    id: u32::from_le_bytes(*id),
                    payload: payload.to_vec(),
                },
                _ => Frame::Json(body.to_vec()),
            });
            at += 4 + length;
        }
        self.buffer.drain(..at);
        Ok(frames)
    }
}

pub fn encode_json(value: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(value).expect("a JSON value always serializes");
    let mut frame = Vec::with_capacity(5 + body.len());
    frame.extend_from_slice(&(1 + body.len() as u32).to_le_bytes());
    frame.push(KIND_JSON);
    frame.extend_from_slice(&body);
    frame
}

/// Header of a data frame; the `len` file bytes (at most `MAX_DATA`) follow it on the wire.
pub fn encode_data_header(id: u32, len: usize) -> [u8; 9] {
    let mut header = [0; 9];
    header[..4].copy_from_slice(&(5 + len as u32).to_le_bytes());
    header[4] = KIND_DATA;
    header[5..].copy_from_slice(&id.to_le_bytes());
    header
}

#[derive(Debug, Deserialize)]
pub struct Hello {
    pub protocol: i64,
    pub nickname: String,
    pub mod_version: String,
    pub mod_sha256: String,
    pub game_version: String,
    pub packs: Vec<i64>,
    #[serde(default)]
    pub launcher_version: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub password: Password,
}

#[derive(Debug, Deserialize)]
pub struct GetItem {
    pub id: u32,
    pub path: String,
}

#[derive(Debug)]
pub enum ClientMessage {
    Hello(Hello),
    Proof(String),
    Get(Vec<GetItem>),
    Ready,
    Ping,
    Pong,
    Bye,
    Unknown(String),
}

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
}

#[derive(Deserialize)]
struct Get {
    files: Vec<GetItem>,
}

#[derive(Deserialize)]
struct Proof {
    signature: String,
}

pub fn parse_client(json: &[u8]) -> Result<ClientMessage, ProtocolError> {
    if json.trim_ascii_start().first() != Some(&b'{') {
        return Err(ProtocolError::BadJson);
    }
    let envelope: Envelope = serde_json::from_slice(json).map_err(|_| ProtocolError::BadJson)?;
    Ok(match envelope.kind.as_ref() {
        "hello" => {
            ClientMessage::Hello(serde_json::from_slice(json).map_err(|_| ProtocolError::BadHello)?)
        }
        "get" => {
            let get: Get = serde_json::from_slice(json).map_err(|_| ProtocolError::BadJson)?;
            ClientMessage::Get(get.files)
        }
        "proof" => {
            let proof: Proof = serde_json::from_slice(json).map_err(|_| ProtocolError::BadJson)?;
            ClientMessage::Proof(proof.signature)
        }
        "ready" => ClientMessage::Ready,
        "ping" => ClientMessage::Ping,
        "pong" => ClientMessage::Pong,
        "bye" => ClientMessage::Bye,
        other => ClientMessage::Unknown(other.to_owned()),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct ManifestEntry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

pub fn msg_challenge(nonce: &[u8; 32]) -> Vec<u8> {
    encode_json(&json!({"type": "challenge", "nonce": hex(nonce)}))
}

pub fn msg_welcome(name: &str) -> Value {
    json!({"type": "welcome", "server_name": name})
}

pub fn msg_kick(reason: &str, text: Option<&str>) -> Value {
    let mut msg = json!({"type": "kick", "reason": reason});
    if let Some(text) = text {
        msg["text"] = text.into();
    }
    msg
}

pub fn msg_manifest(files: &[ManifestEntry]) -> Value {
    json!({"type": "manifest", "files": files})
}

pub fn msg_file_error(id: u32, reason: &str) -> Value {
    json!({"type": "file_error", "id": id, "reason": reason})
}

pub fn msg_pong() -> Value {
    json!({"type": "pong"})
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn header(length: u32, kind: u8) -> Vec<u8> {
        let mut b = length.to_le_bytes().to_vec();
        b.push(kind);
        b
    }

    #[test]
    fn json_frame_roundtrip_split_in_two() {
        let bytes = encode_json(&msg_pong());
        let mut d = FrameDecoder::new();
        assert!(d.feed(&bytes[..3]).unwrap().is_empty());
        let frames = d.feed(&bytes[3..]).unwrap();
        assert!(matches!(&frames[..], [Frame::Json(j)] if j == br#"{"type":"pong"}"#));
    }

    #[test]
    fn several_frames_and_a_data_frame_across_feeds() {
        let mut bytes = encode_json(&msg_pong());
        bytes.extend_from_slice(&encode_data_header(7, 3));
        bytes.extend_from_slice(b"abc");
        bytes.extend(encode_json(&msg_pong()));
        let mut d = FrameDecoder::new();
        let mut frames = Vec::new();
        for byte in bytes {
            frames.extend(d.feed(&[byte]).unwrap());
        }
        assert!(matches!(
            &frames[..],
            [Frame::Json(_), Frame::Data { id: 7, payload }, Frame::Json(_)] if payload == b"abc"
        ));
    }

    #[test]
    fn length_counts_kind_byte() {
        let b = encode_json(&msg_pong());
        assert_eq!(
            u32::from_le_bytes(b[..4].try_into().unwrap()) as usize,
            b.len() - 4
        );
        assert_eq!(b[4], 1);
        let h = encode_data_header(7, 10);
        assert_eq!(
            (
                u32::from_le_bytes(h[..4].try_into().unwrap()),
                h[4],
                u32::from_le_bytes(h[5..9].try_into().unwrap())
            ),
            (15, 2, 7)
        );
    }

    #[test]
    fn oversized_and_unknown_kind_rejected() {
        let feed = |b: Vec<u8>| FrameDecoder::new().feed(&b);
        assert!(matches!(
            feed(header((MAX_JSON + 2) as u32, 1)),
            Err(ProtocolError::TooLarge)
        ));
        assert!(matches!(
            feed(header((MAX_DATA + 6) as u32, 2)),
            Err(ProtocolError::TooLarge)
        ));
        assert!(matches!(
            feed(header(1, 9)),
            Err(ProtocolError::UnknownKind(9))
        ));
        assert!(matches!(
            feed(header(u32::MAX, 9)),
            Err(ProtocolError::UnknownKind(9))
        ));
    }

    #[test]
    fn largest_allowed_headers_accepted() {
        let feed = |b: Vec<u8>| FrameDecoder::new().feed(&b);
        assert!(feed(header((MAX_JSON + 1) as u32, 1)).unwrap().is_empty());
        assert!(feed(header((MAX_DATA + 5) as u32, 2)).unwrap().is_empty());
    }

    #[test]
    fn lowered_json_limit_checks_the_header() {
        let mut d = FrameDecoder::new();
        d.set_max_json(MAX_JSON_BEFORE_HELLO);
        assert!(
            d.feed(&header((MAX_JSON_BEFORE_HELLO + 1) as u32, 1))
                .unwrap()
                .is_empty()
        );
        let mut d = FrameDecoder::new();
        d.set_max_json(MAX_JSON_BEFORE_HELLO);
        assert!(matches!(
            d.feed(&header((MAX_JSON_BEFORE_HELLO + 2) as u32, 1)),
            Err(ProtocolError::TooLarge)
        ));
        d = FrameDecoder::new();
        d.set_max_json(usize::MAX);
        assert!(matches!(
            d.feed(&header((MAX_JSON + 2) as u32, 1)),
            Err(ProtocolError::TooLarge)
        ));
    }

    #[test]
    fn too_short_frames_rejected() {
        let feed = |b: &[u8]| FrameDecoder::new().feed(b);
        assert!(matches!(
            feed(&0u32.to_le_bytes()),
            Err(ProtocolError::BadJson)
        ));
        assert!(matches!(feed(&header(4, 2)), Err(ProtocolError::BadJson)));
    }

    #[test]
    fn parse_hello_and_get() {
        let h = r#"{"type":"hello","protocol":1,"nickname":"Élodie","mod_version":"0.0.3","mod_sha256":"ab","game_version":"1.10.7","packs":[1,17],"launcher_version":"0.0.2","extra":5}"#;
        assert!(matches!(
            parse_client(h.as_bytes()).unwrap(),
            ClientMessage::Hello(x) if x.nickname == "Élodie" && x.packs == vec![1, 17]
        ));
        let g = br#"{"type":"get","files":[{"id":3,"path":"N001/a.package"}]}"#;
        assert!(matches!(
            parse_client(g).unwrap(),
            ClientMessage::Get(v) if v[0].id == 3 && v[0].path == "N001/a.package"
        ));
    }

    #[test]
    fn hello_v2_fields_parse() {
        let v2 = br#"{"type":"hello","protocol":2,"nickname":"Bob","mod_version":"0.1.0","mod_sha256":"ab","game_version":"1.10.7","packs":[1],"key":"0f","password":"a b#="}"#;
        assert!(matches!(
            parse_client(v2).unwrap(),
            ClientMessage::Hello(x) if x.key == "0f" && x.password == "a b#="
        ));
        let shown = format!("{:?}", parse_client(v2).unwrap());
        assert!(!shown.contains("a b#="), "{shown}");
        let v1 = br#"{"type":"hello","protocol":1,"nickname":"Bob","mod_version":"0.0.3","mod_sha256":"ab","game_version":"1.10.7","packs":[1]}"#;
        assert!(matches!(
            parse_client(v1).unwrap(),
            ClientMessage::Hello(x) if x.key.is_empty() && x.password.is_empty()
        ));
    }

    #[test]
    fn proof_message_parses() {
        assert!(matches!(
            parse_client(br#"{"type":"proof","signature":"ab"}"#).unwrap(),
            ClientMessage::Proof(s) if s == "ab"
        ));
        assert!(matches!(
            parse_client(br#"{"type":"proof"}"#),
            Err(ProtocolError::BadJson)
        ));
    }

    #[test]
    fn challenge_encodes_64_hex() {
        let mut nonce = [0; 32];
        nonce[0] = 0xab;
        nonce[31] = 0x01;
        let frames = FrameDecoder::new().feed(&msg_challenge(&nonce)).unwrap();
        let [Frame::Json(body)] = &frames[..] else {
            panic!("{frames:?}");
        };
        let expected = format!("ab{}01", "00".repeat(30));
        assert_eq!(
            serde_json::from_slice::<Value>(body).unwrap(),
            json!({"type":"challenge","nonce":expected})
        );
    }

    #[test]
    fn parse_simple_messages() {
        let parse = |s: &str| parse_client(s.as_bytes()).unwrap();
        assert!(matches!(
            parse(r#"{"type":"ready","extra":1}"#),
            ClientMessage::Ready
        ));
        assert!(matches!(
            parse(r#"{"type":"ping","extra":1}"#),
            ClientMessage::Ping
        ));
        assert!(matches!(
            parse(r#"{"type":"pong","extra":1}"#),
            ClientMessage::Pong
        ));
        assert!(matches!(
            parse(r#"{"type":"bye","extra":1}"#),
            ClientMessage::Bye
        ));
        assert!(matches!(
            parse(r#" {"extra":{"a":[1,"x"]},"type":"p\u0069ng"}"#),
            ClientMessage::Ping
        ));
    }

    #[test]
    fn unknown_type_and_bad_hello() {
        assert!(matches!(
            parse_client(br#"{"type":"chat"}"#).unwrap(),
            ClientMessage::Unknown(t) if t == "chat"
        ));
        assert!(matches!(
            parse_client(br#"{"type":"hello","protocol":1}"#),
            Err(ProtocolError::BadHello)
        ));
        assert!(matches!(
            parse_client(b"not json"),
            Err(ProtocolError::BadJson)
        ));
    }

    #[test]
    fn missing_type_and_bad_get_are_bad_json() {
        for bad in [
            "{}",
            "[]",
            r#"["ping"]"#,
            r#"{"type":1}"#,
            r#"{"type":"ping","type":"ping"}"#,
            r#"{"type":"get"}"#,
            r#"{"type":"get","files":{}}"#,
            r#"{"type":"get","files":[{"id":-1,"path":"a"}]}"#,
        ] {
            assert!(
                matches!(parse_client(bad.as_bytes()), Err(ProtocolError::BadJson)),
                "{bad}"
            );
        }
    }

    #[test]
    fn kick_text_is_optional() {
        assert_eq!(
            msg_kick("admin", None),
            json!({"type":"kick","reason":"admin"})
        );
        assert_eq!(msg_kick("admin", Some("bye"))["text"], "bye");
    }

    #[test]
    fn server_messages_use_contract_keys() {
        assert_eq!(
            msg_welcome("Home"),
            json!({"type":"welcome","server_name":"Home"})
        );
        let files = [ManifestEntry {
            path: "N001/a.package".into(),
            size: 5,
            sha256: "ab".into(),
        }];
        assert_eq!(
            msg_manifest(&files),
            json!({"type":"manifest","files":[{"path":"N001/a.package","size":5,"sha256":"ab"}]})
        );
        assert_eq!(
            msg_file_error(3, "not_found"),
            json!({"type":"file_error","id":3,"reason":"not_found"})
        );
        assert_eq!(msg_pong(), json!({"type":"pong"}));
    }
}
