//! The smallest RCON client that can drive a server: authenticate, send one command, read one answer.
//!
//! RCON is a length-prefixed protocol with a four-byte request id and a four-byte type. Every command
//! gets exactly one response packet unless the answer is longer than 4096 bytes, which none of the
//! answers this harness reads are, so a request and a reply stay in step.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

/// A connection to a server's remote console.
#[derive(Debug)]
pub struct Rcon {
    stream: TcpStream,
    request_id: i32,
}

impl Rcon {
    /// Connect and authenticate.
    pub fn connect(port: u16, password: &str) -> Result<Self, String> {
        let stream = TcpStream::connect(("127.0.0.1", port))
            .map_err(|e| format!("connecting to rcon on port {port}: {e}"))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .map_err(|e| format!("setting the rcon read timeout: {e}"))?;
        let mut client = Self {
            stream,
            request_id: 1,
        };
        client.send(3, password)?;
        let (id, _kind, _body) = client.receive()?;
        if id == -1 {
            return Err("rcon authentication was refused".to_owned());
        }
        Ok(client)
    }

    /// Send one command and return its answer.
    pub fn command(&mut self, command: &str) -> Result<String, String> {
        self.request_id += 1;
        self.send(2, command)?;
        let (_id, _kind, body) = self.receive()?;
        Ok(body)
    }

    fn send(&mut self, kind: i32, body: &str) -> Result<(), String> {
        let mut payload = Vec::with_capacity(body.len() + 10);
        payload.extend_from_slice(&self.request_id.to_le_bytes());
        payload.extend_from_slice(&kind.to_le_bytes());
        payload.extend_from_slice(body.as_bytes());
        payload.extend_from_slice(&[0, 0]);
        let mut framed = Vec::with_capacity(payload.len() + 4);
        framed.extend_from_slice(&(payload.len() as i32).to_le_bytes());
        framed.extend_from_slice(&payload);
        self.stream
            .write_all(&framed)
            .map_err(|e| format!("writing to rcon: {e}"))?;
        Ok(())
    }

    fn receive(&mut self) -> Result<(i32, i32, String), String> {
        let mut length = [0u8; 4];
        self.stream
            .read_exact(&mut length)
            .map_err(|e| format!("reading the rcon length: {e}"))?;
        let length = i32::from_le_bytes(length);
        if !(10..=1_048_576).contains(&length) {
            return Err(format!("rcon sent an implausible packet length {length}"));
        }
        let mut data = vec![0u8; length as usize];
        self.stream
            .read_exact(&mut data)
            .map_err(|e| format!("reading the rcon packet: {e}"))?;
        let id = i32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        let kind = i32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        let body = String::from_utf8_lossy(&data[8..data.len() - 2]).into_owned();
        Ok((id, kind, body))
    }
}
