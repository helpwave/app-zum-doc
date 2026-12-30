use std::io;

use serde_bytes::ByteBuf;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Mutex};

use crate::wire::{read_frame, write_frame, Frame, Role};

pub struct Incoming {
    pub group: Vec<u8>,
    pub message: Vec<u8>,
    pub epoch: u64,
    pub sequence_number: i64,
    pub sender: Vec<u8>,
    pub server_received_at: i64,
}

pub struct Welcome {
    pub group: Vec<u8>,
    pub epoch: u64,
    pub welcome: Vec<u8>,
}

enum Reply {
    Ack,
    Err(String),
}

pub struct RelayClient {
    writer: mpsc::Sender<Frame>,
    request_lock: Mutex<()>,
    acks: Mutex<mpsc::Receiver<Reply>>,
}

impl RelayClient {
    pub async fn connect(
        addr: &str,
        role: Role,
        id: Vec<u8>,
    ) -> io::Result<(Self, mpsc::Receiver<Incoming>, mpsc::Receiver<Welcome>)> {
        let stream = TcpStream::connect(addr).await?;
        stream.set_nodelay(true)?;
        let (mut read, write) = stream.into_split();
        let (write_tx, mut write_rx) = mpsc::channel(32);
        tokio::spawn(async move {
            let mut write = write;
            while let Some(frame) = write_rx.recv().await {
                if write_frame(&mut write, &frame).await.is_err() {
                    break;
                }
            }
        });
        let (ack_tx, ack_rx) = mpsc::channel(4);
        let (item_tx, item_rx) = mpsc::channel(32);
        let (welcome_tx, welcome_rx) = mpsc::channel(8);
        tokio::spawn(async move {
            loop {
                let frame = match read_frame(&mut read).await {
                    Ok(frame) => frame,
                    Err(_) => break,
                };
                match frame {
                    Frame::Item {
                        group,
                        msg,
                        epoch,
                        sequence_number,
                        sender,
                        server_received_at,
                    } => {
                        if item_tx
                            .send(Incoming {
                                group,
                                message: msg,
                                epoch,
                                sequence_number,
                                sender,
                                server_received_at,
                            })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Frame::Grant { group, epoch, welcome, .. } => {
                        let _ = welcome_tx
                            .send(Welcome {
                                group,
                                epoch,
                                welcome,
                            })
                            .await;
                    }
                    Frame::Ack => {
                        if ack_tx.send(Reply::Ack).await.is_err() {
                            break;
                        }
                    }
                    Frame::Err { code } => {
                        if ack_tx.send(Reply::Err(code)).await.is_err() {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        });
        let client = Self {
            writer: write_tx,
            request_lock: Mutex::new(()),
            acks: Mutex::new(ack_rx),
        };
        client.request(Frame::Hello { role, id }).await?;
        Ok((client, item_rx, welcome_rx))
    }

    pub async fn grant(&self, device: Vec<u8>, group: Vec<u8>, epoch: u64, welcome: Vec<u8>) -> io::Result<()> {
        self.request(Frame::Grant {
            device,
            group,
            epoch,
            welcome,
        })
        .await
    }

    pub async fn register_group(&self, group: Vec<u8>, epoch: u64, members: Vec<Vec<u8>>) -> io::Result<()> {
        self.request(Frame::Group {
            group,
            epoch,
            members: members.into_iter().map(ByteBuf::from).collect(),
        })
        .await
    }

    pub async fn send_message(
        &self,
        group: Vec<u8>,
        epoch: u64,
        user_id: Vec<u8>,
        device_id: Vec<u8>,
        user_signature: Vec<u8>,
        device_signature: Vec<u8>,
        msg: Vec<u8>,
    ) -> io::Result<()> {
        self.request(Frame::Message {
            group,
            epoch,
            user_id,
            device_id,
            user_signature,
            device_signature,
            msg,
        })
        .await
    }

    async fn request(&self, frame: Frame) -> io::Result<()> {
        match self.roundtrip(frame).await? {
            Reply::Ack => Ok(()),
            Reply::Err(code) => Err(io::Error::other(code)),
        }
    }

    async fn roundtrip(&self, frame: Frame) -> io::Result<Reply> {
        let _guard = self.request_lock.lock().await;
        self.writer
            .send(frame)
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "relay writer closed"))?;
        let mut acks = self.acks.lock().await;
        match acks.recv().await {
            Some(reply) => Ok(reply),
            None => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "relay closed")),
        }
    }
}
