use std::io;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};
use tokio::net::TcpStream;

const MAX_PAYLOAD: usize = 1_048_580;
const GUIDE: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

pub async fn accept(mut socket: TcpStream, key: &str) -> io::Result<DuplexStream> {
    let accept = accept_key(key);
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    socket.write_all(response.as_bytes()).await?;
    socket.flush().await?;
    let (pipe, local) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        if let Err(err) = bridge(socket, local).await {
            if err.kind() != io::ErrorKind::UnexpectedEof && err.kind() != io::ErrorKind::ConnectionReset {
                eprintln!("relay websocket: {err}");
            }
        }
    });
    Ok(pipe)
}

async fn bridge(socket: TcpStream, pipe: DuplexStream) -> io::Result<()> {
    let (mut tcp_read, mut tcp_write) = socket.into_split();
    let (mut pipe_read, mut pipe_write) = tokio::io::split(pipe);
    let mut buffer = vec![0u8; 16 * 1024];
    loop {
        tokio::select! {
            frame = read_client_frame(&mut tcp_read) => {
                match frame? {
                    ClientFrame::Data(bytes) => {
                        pipe_write.write_all(&bytes).await?;
                    }
                    ClientFrame::Ping(bytes) => {
                        write_server_frame(&mut tcp_write, 0xA, &bytes).await?;
                    }
                    ClientFrame::Pong => {}
                    ClientFrame::Close => {
                        let _ = write_server_frame(&mut tcp_write, 0x8, &[]).await;
                        break;
                    }
                }
            }
            read = pipe_read.read(&mut buffer) => {
                let count = read?;
                if count == 0 {
                    let _ = write_server_frame(&mut tcp_write, 0x8, &[]).await;
                    break;
                }
                write_server_frame(&mut tcp_write, 0x2, &buffer[..count]).await?;
            }
        }
    }
    Ok(())
}

enum ClientFrame {
    Data(Vec<u8>),
    Ping(Vec<u8>),
    Pong,
    Close,
}

async fn read_client_frame<R>(read: &mut R) -> io::Result<ClientFrame>
where
    R: AsyncRead + Unpin,
{
    let mut assembled = Vec::new();
    let mut data_opcode = None;
    loop {
        let (fin, opcode, payload) = read_client_part(read).await?;
        match opcode {
            0x1 | 0x2 => {
                if data_opcode.is_some() {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "nested websocket fragment"));
                }
                data_opcode = Some(opcode);
                assembled = payload;
                if fin {
                    return Ok(ClientFrame::Data(assembled));
                }
            }
            0x0 => {
                if data_opcode.is_none() {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "unexpected websocket continuation"));
                }
                if assembled.len().saturating_add(payload.len()) > MAX_PAYLOAD {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "websocket frame too large"));
                }
                assembled.extend_from_slice(&payload);
                if fin {
                    return Ok(ClientFrame::Data(assembled));
                }
            }
            0x8 => return Ok(ClientFrame::Close),
            0x9 => return Ok(ClientFrame::Ping(payload)),
            0xA => return Ok(ClientFrame::Pong),
            _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported websocket opcode")),
        }
    }
}

async fn read_client_part<R>(read: &mut R) -> io::Result<(bool, u8, Vec<u8>)>
where
    R: AsyncRead + Unpin,
{
    let mut header = [0u8; 2];
    read.read_exact(&mut header).await?;
    let fin = header[0] & 0x80 != 0;
    let opcode = header[0] & 0x0f;
    let masked = header[1] & 0x80 != 0;
    if !masked {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unmasked websocket frame"));
    }
    let mut length = usize::from(header[1] & 0x7f);
    if length == 126 {
        let mut extended = [0u8; 2];
        read.read_exact(&mut extended).await?;
        length = usize::from(u16::from_be_bytes(extended));
    } else if length == 127 {
        let mut extended = [0u8; 8];
        read.read_exact(&mut extended).await?;
        let wide = u64::from_be_bytes(extended);
        length = usize::try_from(wide).unwrap_or(usize::MAX);
    }
    if length > MAX_PAYLOAD {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "websocket frame too large"));
    }
    let mut mask = [0u8; 4];
    read.read_exact(&mut mask).await?;
    let mut payload = vec![0u8; length];
    if length > 0 {
        read.read_exact(&mut payload).await?;
    }
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[index % 4];
    }
    Ok((fin, opcode, payload))
}

async fn write_server_frame<W>(write: &mut W, opcode: u8, payload: &[u8]) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    let mut header = Vec::with_capacity(10);
    header.push(0x80 | opcode);
    if payload.len() < 126 {
        header.push(payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        header.push(126);
        header.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        header.push(127);
        header.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    write.write_all(&header).await?;
    write.write_all(payload).await?;
    write.flush().await?;
    Ok(())
}

fn accept_key(key: &str) -> String {
    let mut material = String::with_capacity(key.len() + GUIDE.len());
    material.push_str(key.trim());
    material.push_str(GUIDE);
    STANDARD.encode(sha1(material.as_bytes()))
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    let bit_len = (data.len() as u64).saturating_mul(8);
    let mut bytes = data.to_vec();
    bytes.push(0x80);
    while bytes.len() % 64 != 56 {
        bytes.push(0);
    }
    bytes.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in bytes.chunks_exact(64) {
        let mut words = [0u32; 80];
        for index in 0..16 {
            let start = index * 4;
            words[index] = u32::from_be_bytes([
                chunk[start],
                chunk[start + 1],
                chunk[start + 2],
                chunk[start + 3],
            ]);
        }
        for index in 16..80 {
            words[index] = (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16]).rotate_left(1);
        }
        let mut a = state[0];
        let mut b = state[1];
        let mut c = state[2];
        let mut d = state[3];
        let mut e = state[4];
        for (index, word) in words.iter().enumerate() {
            let (f, k) = if index < 20 {
                ((b & c) | ((!b) & d), 0x5a827999)
            } else if index < 40 {
                (b ^ c ^ d, 0x6ed9eba1)
            } else if index < 60 {
                ((b & c) | (b & d) | (c & d), 0x8f1bbcdc)
            } else {
                (b ^ c ^ d, 0xca62c1d6)
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = next;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (index, word) in state.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{accept_key, sha1};

    #[test]
    fn sha1_matches_the_known_digest() {
        assert_eq!(
            sha1(b"abc"),
            [
                0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e, 0x25, 0x71, 0x78, 0x50,
                0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d
            ]
        );
    }

    #[test]
    fn accept_key_matches_the_websocket_example() {
        assert_eq!(accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }
}
