use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use rand::RngCore;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Mutex};

use crate::credentials::{credential_request_bytes, verify_ed25519};
use crate::identity::{signed_message_bytes, verify_signature};
use crate::issuer::CredentialIssuer;
use crate::store::{RelayStore, StoredGroup};
use crate::wire::{read_frame, write_frame, Frame, Role};

pub(crate) struct Runtime {
    hub: Arc<Mutex<Hub>>,
    store: Arc<RelayStore>,
    issuer: Arc<CredentialIssuer>,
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
        let cert_path = std::env::var("RELAY_CA_CERT_PATH").unwrap_or_else(|_| "examples/certificates/relay-ca/ca.crt".to_string());
        let key_path = std::env::var("RELAY_CA_KEY_PATH").unwrap_or_else(|_| "examples/certificates/relay-ca/ca.key".to_string());
        let issuer = CredentialIssuer::load(std::path::Path::new(&cert_path), std::path::Path::new(&key_path))
            .map_err(io::Error::other)?;
        Ok(Self {
            hub: Arc::new(Mutex::new(hub)),
            store: Arc::new(store),
            issuer: Arc::new(issuer),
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
            issuer: self.issuer.clone(),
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
                        Ok(Err(err)) => Frame::Err {
                            code: store_code(&err).to_string(),
                        },
                        Err(_) => Frame::Err {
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
            Frame::Message {
                group,
                epoch,
                user_id,
                device_id,
                user_signature,
                device_signature,
                msg,
            } => {
                accept_signed_message(
                    &hub,
                    &store,
                    &user_id,
                    &device_id,
                    &user_signature,
                    &device_signature,
                    &group,
                    epoch,
                    msg,
                )
                .await
            }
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

async fn accept_signed_message(
    hub: &Mutex<Hub>,
    store: &RelayStore,
    user_id: &[u8],
    device_id: &[u8],
    user_signature: &[u8],
    device_signature: &[u8],
    group_id: &[u8],
    epoch: u64,
    msg: Vec<u8>,
) -> Frame {
    match save_signed_message(
        hub,
        store,
        user_id,
        device_id,
        user_signature,
        device_signature,
        group_id,
        epoch,
        msg,
    )
    .await
    {
        Ok(_) => Frame::Ack,
        Err(code) => Frame::Err {
            code: code.to_string(),
        },
    }
}

async fn save_signed_message(
    hub: &Mutex<Hub>,
    store: &RelayStore,
    user_id: &[u8],
    device_id: &[u8],
    user_signature: &[u8],
    device_signature: &[u8],
    group_id: &[u8],
    epoch: u64,
    msg: Vec<u8>,
) -> Result<crate::store::StoredMessage, &'static str> {
    if user_id.len() != 16
        || device_id.len() != 16
        || user_signature.len() != 64
        || device_signature.len() != 64
        || msg.is_empty()
        || msg.len() > 262_144
    {
        return Err("malformed");
    }
    let device = {
        let store = store.clone();
        let device_id = device_id.to_vec();
        tokio::task::spawn_blocking(move || store.device(&device_id)).await
    };
    let Ok(Ok(Some(device))) = device else {
        return Err("not_found");
    };
    let in_group = {
        let hub = hub.lock().await;
        let Some(group) = hub.groups.get(group_id) else {
            return Err("not_found");
        };
        if group.epoch != epoch {
            return Err("stale_epoch");
        }
        let is_owner = user_id == group.owner.as_slice();
        let is_member = group.members.iter().any(|member| member.as_slice() == user_id);
        is_owner || is_member
    };
    if let Some(code) = send_rejection(device.user_id == user_id, in_group, true, true) {
        return Err(code);
    }
    let user_public = {
        let store = store.clone();
        let user_id = user_id.to_vec();
        tokio::task::spawn_blocking(move || store.user_public_key(&user_id)).await
    };
    let Ok(Ok(Some(user_public))) = user_public else {
        return Err("not_found");
    };
    let signed = signed_message_bytes(group_id, epoch, user_id, device_id, &msg);
    if let Some(code) = send_rejection(
        true,
        true,
        verify_signature(&device.public_key, &signed, device_signature),
        verify_signature(&user_public, &signed, user_signature),
    ) {
        return Err(code);
    }
    let targets = connected_targets(hub, store, group_id, user_id, device_id).await?;
    let saved = {
        let store = store.clone();
        let group_id = group_id.to_vec();
        let sender = user_id.to_vec();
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

async fn connected_targets(
    hub: &Mutex<Hub>,
    store: &RelayStore,
    group_id: &[u8],
    sender_user: &[u8],
    sender_device: &[u8],
) -> Result<Vec<mpsc::Sender<Frame>>, &'static str> {
    let (owner, members) = {
        let hub = hub.lock().await;
        let Some(group) = hub.groups.get(group_id) else {
            return Err("not_found");
        };
        (group.owner.clone(), group.members.clone())
    };
    let mut users = members;
    users.push(owner.clone());
    let mut device_ids = Vec::new();
    for user in users {
        let store = store.clone();
        let loaded = tokio::task::spawn_blocking(move || store.devices_for_user(&user)).await;
        let Ok(Ok(ids)) = loaded else {
            return Err("unavailable");
        };
        device_ids.extend(ids);
    }
    let hub = hub.lock().await;
    let mut targets = Vec::new();
    if sender_user != owner.as_slice() {
        if let Some(portal) = hub.portals.get(&owner) {
            targets.push(portal.clone());
        }
    }
    for device_id in device_ids {
        if device_id.as_slice() == sender_device {
            continue;
        }
        if let Some(device) = hub.devices.get(&device_id) {
            targets.push(device.clone());
        }
    }
    Ok(targets)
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
        match saved {
            Ok(Ok(())) => {}
            Ok(Err(err)) => return Err(store_code(&err)),
            Err(_) => return Err("unavailable"),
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

    pub(crate) async fn register_user(
        &self,
        user_public_key: Vec<u8>,
        device_public_key: Vec<u8>,
        grant: Option<(Vec<u8>, u64, Vec<u8>)>,
    ) -> Result<crate::store::RegisteredIdentity, &'static str> {
        let store = self.store.clone();
        let ca_der = self.issuer.ca_cert_der().to_vec();
        let registered = tokio::task::spawn_blocking(move || {
            let grant_ref = grant.as_ref().map(|(id, expires, signature)| (id.as_slice(), *expires, signature.as_slice()));
            store.register_user(&user_public_key, &device_public_key, grant_ref, &ca_der)
        })
        .await;
        match registered {
            Ok(Ok(identity)) => Ok(identity),
            Ok(Err(err)) => Err(store_code(&err)),
            Err(_) => Err("unavailable"),
        }
    }

    pub(crate) async fn issue_credential(
        &self,
        user_id: Vec<u8>,
        mls_public_key: Vec<u8>,
        user_signature: Vec<u8>,
    ) -> Result<(Vec<u8>, Vec<u8>), &'static str> {
        if user_id.len() != 16 || mls_public_key.len() != 32 {
            return Err("malformed");
        }
        let store = self.store.clone();
        let lookup_id = user_id.clone();
        let user = tokio::task::spawn_blocking(move || {
            let public_key = store.user_public_key(&lookup_id)?;
            let role = store.user_role(&lookup_id)?;
            Ok::<_, crate::store::StoreError>((public_key, role))
        })
        .await
        .map_err(|_| "unavailable")?
        .map_err(|err| store_code(&err))?;
        let (Some(public_key), Some(role)) = user else {
            return Err("not_found");
        };
        if !verify_ed25519(&public_key, &credential_request_bytes(&user_id, &mls_public_key), &user_signature) {
            return Err("invalid_signature");
        }
        let leaf = self
            .issuer
            .issue(&role, &user_id, &mls_public_key)
            .map_err(|_| "unavailable")?;
        Ok((leaf, self.issuer.ca_cert_der().to_vec()))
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
        match saved {
            Ok(Ok(())) => {}
            Ok(Err(err)) => return Err(store_code(&err)),
            Err(_) => return Err("unavailable"),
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
        match saved {
            Ok(Ok(())) => {}
            Ok(Err(err)) => return Err(store_code(&err)),
            Err(_) => return Err("unavailable"),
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
        user_id: Vec<u8>,
        device_id: Vec<u8>,
        user_signature: Vec<u8>,
        device_signature: Vec<u8>,
        group: Vec<u8>,
        epoch: u64,
        message: Vec<u8>,
    ) -> Result<crate::store::StoredMessage, &'static str> {
        save_signed_message(
            &self.hub,
            &self.store,
            &user_id,
            &device_id,
            &user_signature,
            &device_signature,
            &group,
            epoch,
            message,
        )
        .await
    }

    pub(crate) async fn welcomes(&self, device: Vec<u8>) -> Result<Vec<crate::store::StoredWelcome>, &'static str> {
        if device.len() != 16 {
            return Err("malformed");
        }
        let store = self.store.clone();
        let loaded = tokio::task::spawn_blocking(move || store.welcomes_for_device(&device)).await;
        match loaded {
            Ok(Ok(welcomes)) => Ok(welcomes),
            Ok(Err(err)) => Err(store_code(&err)),
            Err(_) => Err("unavailable"),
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
            Ok(Err(err)) => Err(store_code(&err)),
            Err(_) => Err("unavailable"),
        }
    }

    pub(crate) async fn subscribe<S>(&self, socket: S, device: Vec<u8>) -> io::Result<()>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        if device.len() != 16 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "malformed"));
        }
        let known = {
            let store = self.store.clone();
            let device = device.clone();
            tokio::task::spawn_blocking(move || store.device(&device)).await
        };
        if !matches!(known, Ok(Ok(Some(_)))) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not_found"));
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
                    Frame::Message {
                        group,
                        epoch,
                        user_id,
                        device_id,
                        user_signature,
                        device_signature,
                        msg,
                    } if device_id == sender => {
                        accept_signed_message(
                            &hub,
                            &store,
                            &user_id,
                            &device_id,
                            &user_signature,
                            &device_signature,
                            &group,
                            epoch,
                            msg,
                        )
                        .await
                    }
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

fn store_code(error: &crate::store::StoreError) -> &'static str {
    match error.code() {
        "malformed" => "malformed",
        "not_found" => "not_found",
        "conflict" => "conflict",
        "not_member" => "not_member",
        "stale_epoch" => "stale_epoch",
        "invalid_signature" => "invalid_signature",
        _ => "unavailable",
    }
}

fn send_rejection(device_belongs: bool, in_group: bool, device_signature_ok: bool, user_signature_ok: bool) -> Option<&'static str> {
    if !device_belongs || !in_group {
        return Some("not_member");
    }
    if !device_signature_ok || !user_signature_ok {
        return Some("invalid_signature");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::send_rejection;

    #[test]
    fn membership_is_checked_before_signatures() {
        assert_eq!(send_rejection(true, false, false, false), Some("not_member"));
        assert_eq!(send_rejection(false, true, false, false), Some("not_member"));
        assert_eq!(send_rejection(true, true, false, true), Some("invalid_signature"));
        assert_eq!(send_rejection(true, true, true, true), None);
    }
}

