use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use rand::RngCore;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Mutex};

use crate::store::{RelayStore, StoredGroup};
use crate::wire::{read_frame, write_frame, Frame, Role};

pub(crate) struct Runtime {
    hub: Arc<Mutex<Hub>>,
    store: Arc<RelayStore>,
}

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

pub async fn serve(listener: TcpListener, http: TcpListener, store: RelayStore) -> io::Result<()> {
    let runtime = Runtime::open(store)?;
    let http_runtime = runtime.clone();
    tokio::spawn(async move {
        if let Err(err) = crate::http::serve(http, http_runtime).await {
            eprintln!("relay http: {err}");
        }
    });
    runtime.serve_tcp(listener).await
}

impl Runtime {
    fn open(store: RelayStore) -> io::Result<Self> {
        let groups = store.load_groups().map_err(|err| io::Error::other(err))?;
        let mut hub = Hub {
            portals: HashMap::new(),
            devices: HashMap::new(),
            groups: HashMap::new(),
        };
        for group in groups {
            remember_group(&mut hub, group);
        }
        Ok(Self {
            hub: Arc::new(Mutex::new(hub)),
            store: Arc::new(store),
        })
    }

    async fn serve_tcp(self, listener: TcpListener) -> io::Result<()> {
        loop {
            let (socket, _) = listener.accept().await?;
            socket.set_nodelay(true)?;
            let hub = self.hub.clone();
            let store = self.store.clone();
            tokio::spawn(async move {
                if let Err(err) = handle(socket, hub, store).await {
                    if err.kind() != io::ErrorKind::UnexpectedEof {
                        eprintln!("relay connection: {err}");
                    }
                }
            });
        }
    }
}

impl Clone for Runtime {
    fn clone(&self) -> Self {
        Self {
            hub: self.hub.clone(),
            store: self.store.clone(),
        }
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
            Frame::Message { group, epoch, msg } => forward(&hub, &store, &id, &group, epoch, msg, true).await,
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

async fn forward(
    hub: &Mutex<Hub>,
    store: &RelayStore,
    sender: &[u8],
    group_id: &[u8],
    epoch: u64,
    msg: Vec<u8>,
    check_member: bool,
) -> Frame {
    match forward_saved(hub, store, sender, group_id, epoch, msg, check_member).await {
        Ok(_) => Frame::Ack,
        Err(code) => Frame::Err {
            code: code.to_string(),
        },
    }
}

async fn forward_saved(
    hub: &Mutex<Hub>,
    store: &RelayStore,
    sender: &[u8],
    group_id: &[u8],
    epoch: u64,
    msg: Vec<u8>,
    check_member: bool,
) -> Result<crate::store::StoredMessage, &'static str> {
    if msg.is_empty() || msg.len() > 262_144 {
        return Err("malformed");
    }
    let targets = {
        let hub = hub.lock().await;
        let Some(group) = hub.groups.get(group_id) else {
            return Err("not_found");
        };
        if group.epoch != epoch {
            return Err("stale_epoch");
        }
        let is_owner = sender == group.owner.as_slice();
        let is_member = group.members.iter().any(|member| member.as_slice() == sender);
        if check_member && !is_owner && !is_member {
            return Err("not_member");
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
    let Ok(Ok(stored)) = saved else {
        return Err("unavailable");
    };
    for target in targets {
        let _ = target
            .send(Frame::Item {
                group: group_id.to_vec(),
                msg: msg.clone(),
                epoch: stored.epoch,
                sequence_number: stored.sequence_number,
                sender: stored.sender.clone(),
                server_received_at: stored.server_received_at,
            })
            .await;
    }
    Ok(stored)
}

impl Runtime {
    pub(crate) async fn create_group(&self, epoch: u64, owner: Vec<u8>) -> Result<Vec<u8>, &'static str> {
        if owner.len() != 16 {
            return Err("malformed");
        }
        let mut group = vec![0u8; 16];
        rand::rngs::OsRng.fill_bytes(&mut group);
        let saved = {
            let store = self.store.clone();
            let group_id = group.clone();
            let owner = owner.clone();
            tokio::task::spawn_blocking(move || store.save_group(&group_id, epoch, &owner, &[])).await
        };
        if !matches!(saved, Ok(Ok(()))) {
            return Err("unavailable");
        }
        self.hub.lock().await.groups.insert(
            group.clone(),
            GroupRoute {
                epoch,
                owner,
                members: Vec::new(),
            },
        );
        Ok(group)
    }

    pub(crate) async fn add_member(&self, group: Vec<u8>, member: Vec<u8>, epoch: Option<u64>) -> Result<(), &'static str> {
        if group.len() != 16 || member.len() != 16 {
            return Err("malformed");
        }
        {
            let hub = self.hub.lock().await;
            if !hub.groups.contains_key(&group) {
                return Err("not_found");
            }
        }
        let saved = {
            let store = self.store.clone();
            let group_id = group.clone();
            let member_id = member.clone();
            tokio::task::spawn_blocking(move || store.add_member(&group_id, &member_id, epoch)).await
        };
        if !matches!(saved, Ok(Ok(()))) {
            return Err("unavailable");
        }
        let mut hub = self.hub.lock().await;
        let Some(route) = hub.groups.get_mut(&group) else {
            return Err("not_found");
        };
        if let Some(epoch) = epoch {
            route.epoch = epoch;
        }
        if !route.members.iter().any(|current| current == &member) {
            route.members.push(member);
        }
        Ok(())
    }

    pub(crate) async fn remove_member(&self, group: Vec<u8>, member: Vec<u8>) -> Result<(), &'static str> {
        if group.len() != 16 || member.len() != 16 {
            return Err("malformed");
        }
        {
            let hub = self.hub.lock().await;
            if !hub.groups.contains_key(&group) {
                return Err("not_found");
            }
        }
        let saved = {
            let store = self.store.clone();
            let group_id = group.clone();
            let member_id = member.clone();
            tokio::task::spawn_blocking(move || store.remove_member(&group_id, &member_id)).await
        };
        if !matches!(saved, Ok(Ok(()))) {
            return Err("unavailable");
        }
        let mut hub = self.hub.lock().await;
        let Some(route) = hub.groups.get_mut(&group) else {
            return Err("not_found");
        };
        route.members.retain(|current| current != &member);
        Ok(())
    }

    pub(crate) async fn submit_welcome(
        &self,
        device: Vec<u8>,
        group: Vec<u8>,
        epoch: u64,
        welcome: Vec<u8>,
    ) -> Result<(), &'static str> {
        if device.len() != 16 || group.len() != 16 || welcome.is_empty() {
            return Err("malformed");
        }
        let known = self.hub.lock().await.groups.contains_key(&group);
        if !known {
            return Err("not_found");
        }
        let saved = {
            let store = self.store.clone();
            let device = device.clone();
            let group = group.clone();
            let welcome = welcome.clone();
            tokio::task::spawn_blocking(move || store.save_welcome(&device, &group, epoch, &welcome)).await
        };
        if !matches!(saved, Ok(Ok(()))) {
            return Err("unavailable");
        }
        let target = self.hub.lock().await.devices.get(&device).cloned();
        if let Some(target) = target {
            let _ = target
                .send(Frame::Grant {
                    device,
                    group,
                    epoch,
                    welcome,
                })
                .await;
        }
        Ok(())
    }

    pub(crate) async fn post_message(
        &self,
        sender: Vec<u8>,
        group: Vec<u8>,
        epoch: u64,
        message: Vec<u8>,
    ) -> Result<crate::store::StoredMessage, &'static str> {
        if sender.len() != 16 {
            return Err("malformed");
        }
        match forward_saved(&self.hub, &self.store, &sender, &group, epoch, message, false).await {
            Ok(stored) => Ok(stored),
            Err(code) => Err(code),
        }
    }

    pub(crate) async fn welcomes(&self, device: Vec<u8>) -> Result<Vec<crate::store::StoredWelcome>, &'static str> {
        if device.len() != 16 {
            return Err("malformed");
        }
        let store = self.store.clone();
        let loaded = tokio::task::spawn_blocking(move || store.welcomes_for_device(&device)).await;
        match loaded {
            Ok(Ok(welcomes)) => Ok(welcomes),
            _ => Err("unavailable"),
        }
    }

    pub(crate) async fn delete_welcome(&self, device: Vec<u8>, group: Vec<u8>) -> Result<(), &'static str> {
        if device.len() != 16 || group.len() != 16 {
            return Err("malformed");
        }
        let store = self.store.clone();
        let deleted = tokio::task::spawn_blocking(move || store.delete_welcome(&device, &group)).await;
        if matches!(deleted, Ok(Ok(()))) {
            Ok(())
        } else {
            Err("unavailable")
        }
    }

    pub(crate) async fn messages(&self, device: Vec<u8>, after: i64) -> Result<Vec<crate::store::StoredMessage>, &'static str> {
        if device.len() != 16 {
            return Err("malformed");
        }
        let store = self.store.clone();
        let loaded = tokio::task::spawn_blocking(move || store.messages_for_device(&device, after)).await;
        match loaded {
            Ok(Ok(messages)) => Ok(messages),
            _ => Err("unavailable"),
        }
    }

    pub(crate) async fn subscribe<S>(&self, socket: S, device: Vec<u8>) -> io::Result<()>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        if device.len() != 16 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "malformed"));
        }
        let (mut read, mut write) = tokio::io::split(socket);
        let (write_tx, mut write_rx) = mpsc::channel::<Frame>(64);
        tokio::spawn(async move {
            while let Some(frame) = write_rx.recv().await {
                if write_frame(&mut write, &frame).await.is_err() {
                    break;
                }
            }
        });
        self.hub.lock().await.devices.insert(device.clone(), write_tx.clone());
        let pending = {
            let store = self.store.clone();
            let device = device.clone();
            tokio::task::spawn_blocking(move || store.welcomes_for_device(&device)).await
        };
        if let Ok(Ok(welcomes)) = pending {
            for welcome in welcomes {
                let sent = write_tx
                    .send(Frame::Grant {
                        device: welcome.device,
                        group: welcome.group_id,
                        epoch: welcome.epoch,
                        welcome: welcome.welcome,
                    })
                    .await
                    .is_ok();
                if !sent {
                    break;
                }
            }
        }
        let hub = self.hub.clone();
        let store = self.store.clone();
        let sender = device.clone();
        let result = async {
            loop {
                let frame = read_frame(&mut read).await?;
                let reply = match frame {
                    Frame::Message { group, epoch, msg } => forward(&hub, &store, &sender, &group, epoch, msg, true).await,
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
        .await;
        let mut hub = self.hub.lock().await;
        if hub.devices.get(&device).is_some_and(|current| current.same_channel(&write_tx)) {
            hub.devices.remove(&device);
        }
        result
    }
}

