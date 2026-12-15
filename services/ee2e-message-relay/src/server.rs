use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Mutex};

use crate::store::{RelayStore, StoredGroup};
use crate::wire::{read_frame, write_frame, Frame, Role};

struct Hub {
    portals: HashMap<Vec<u8>, mpsc::Sender<Frame>>,
    devices: HashMap<Vec<u8>, mpsc::Sender<Frame>>,
    groups: HashMap<Vec<u8>, GroupRoute>,
}

struct GroupRoute {
    epoch: u64,
    owner: Vec<u8>,
    members: Vec<Vec<u8>>,
}

pub async fn serve(listener: TcpListener, store: RelayStore) -> io::Result<()> {
    let groups = store.load_groups().map_err(|err| io::Error::other(err))?;
    let mut hub = Hub {
        portals: HashMap::new(),
        devices: HashMap::new(),
        groups: HashMap::new(),
    };
    for group in groups {
        remember_group(&mut hub, group);
    }
    let hub = Arc::new(Mutex::new(hub));
    let store = Arc::new(store);
    loop {
        let (socket, _) = listener.accept().await?;
        socket.set_nodelay(true)?;
        let hub = hub.clone();
        let store = store.clone();
        tokio::spawn(async move {
            if let Err(err) = handle(socket, hub, store).await {
                if err.kind() != io::ErrorKind::UnexpectedEof {
                    eprintln!("relay connection: {err}");
                }
            }
        });
    }
}

fn remember_group(hub: &mut Hub, group: StoredGroup) {
    hub.groups.insert(
        group.group_id,
        GroupRoute {
            epoch: group.epoch,
            owner: group.owner,
            members: group.members,
        },
    );
}

async fn handle(socket: TcpStream, hub: Arc<Mutex<Hub>>, store: Arc<RelayStore>) -> io::Result<()> {
    let (mut read, mut write) = socket.into_split();
    let (write_tx, mut write_rx) = mpsc::channel::<Frame>(64);
    tokio::spawn(async move {
        while let Some(frame) = write_rx.recv().await {
            if write_frame(&mut write, &frame).await.is_err() {
                break;
            }
        }
    });
    let hello = read_frame(&mut read).await?;
    let (role, id) = match hello {
        Frame::Hello { role, id } if id.len() == 16 => (role, id),
        _ => {
            let _ = write_tx
                .send(Frame::Err {
                    code: "malformed".to_string(),
                })
                .await;
            return Ok(());
        }
    };
    {
        let mut hub = hub.lock().await;
        match role {
            Role::Portal => {
                hub.portals.insert(id.clone(), write_tx.clone());
            }
            Role::Device => {
                hub.devices.insert(id.clone(), write_tx.clone());
            }
        }
    }
    write_tx
        .send(Frame::Ack)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "writer closed"))?;

    loop {
        let frame = read_frame(&mut read).await?;
        let reply = match frame {
            Frame::Group { group, epoch, members } if role == Role::Portal && group.len() == 16 => {
                let members: Vec<Vec<u8>> = members.into_iter().map(|member| member.into_vec()).collect();
                if members.is_empty() || members.iter().any(|member| member.len() != 16) {
                    Frame::Err {
                        code: "malformed".to_string(),
                    }
                } else {
                    let saved = {
                        let store = store.clone();
                        let group_id = group.clone();
                        let owner = id.clone();
                        let members = members.clone();
                        tokio::task::spawn_blocking(move || store.save_group(&group_id, epoch, &owner, &members)).await
                    };
                    match saved {
                        Ok(Ok(())) => {
                            hub.lock().await.groups.insert(
                                group,
                                GroupRoute {
                                    epoch,
                                    owner: id.clone(),
                                    members,
                                },
                            );
                            Frame::Ack
                        }
                        _ => Frame::Err {
                            code: "unavailable".to_string(),
                        },
                    }
                }
            }
            Frame::Grant { device, group, epoch, welcome }
                if role == Role::Portal && device.len() == 16 && group.len() == 16 && !welcome.is_empty() =>
            {
                let target = hub.lock().await.devices.get(&device).cloned();
                match target {
                    Some(target) => {
                        let delivered = target
                            .send(Frame::Grant {
                                device,
                                group,
                                epoch,
                                welcome,
                            })
                            .await
                            .is_ok();
                        if delivered {
                            Frame::Ack
                        } else {
                            Frame::Err {
                                code: "not_found".to_string(),
                            }
                        }
                    }
                    None => Frame::Err {
                        code: "not_found".to_string(),
                    },
                }
            }
            Frame::Message { group, epoch, msg } => forward(&hub, &store, &id, &group, epoch, msg).await,
            _ => Frame::Err {
                code: "malformed".to_string(),
            },
        };
        if write_tx.send(reply).await.is_err() {
            break;
        }
    }
    Ok(())
}

async fn forward(hub: &Mutex<Hub>, store: &RelayStore, sender: &[u8], group_id: &[u8], epoch: u64, msg: Vec<u8>) -> Frame {
    if msg.is_empty() || msg.len() > 262_144 {
        return Frame::Err {
            code: "malformed".to_string(),
        };
    }
    let targets = {
        let hub = hub.lock().await;
        let Some(group) = hub.groups.get(group_id) else {
            return Frame::Err {
                code: "not_found".to_string(),
            };
        };
        if group.epoch != epoch {
            return Frame::Err {
                code: "stale_epoch".to_string(),
            };
        }
        let is_owner = sender == group.owner.as_slice();
        let is_member = group.members.iter().any(|member| member.as_slice() == sender);
        if !is_owner && !is_member {
            return Frame::Err {
                code: "not_member".to_string(),
            };
        }
        let mut targets = Vec::new();
        if !is_owner {
            if let Some(portal) = hub.portals.get(&group.owner) {
                targets.push(portal.clone());
            }
        }
        for member in &group.members {
            if member.as_slice() != sender {
                if let Some(device) = hub.devices.get(member) {
                    targets.push(device.clone());
                }
            }
        }
        targets
    };
    let saved = {
        let store = store.clone();
        let group_id = group_id.to_vec();
        let sender = sender.to_vec();
        let msg = msg.clone();
        tokio::task::spawn_blocking(move || store.save_message(&group_id, epoch, &sender, &msg)).await
    };
    if !matches!(saved, Ok(Ok(()))) {
        return Frame::Err {
            code: "unavailable".to_string(),
        };
    }
    for target in targets {
        let _ = target
            .send(Frame::Item {
                group: group_id.to_vec(),
                msg: msg.clone(),
            })
            .await;
    }
    Frame::Ack
}
