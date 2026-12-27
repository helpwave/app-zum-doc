mod manager;

use std::collections::HashMap;

use openmls::prelude::tls_codec::{Deserialize as TlsDeserialize, Serialize as TlsSerialize};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::{MemoryStorage, RustCrypto};
use openmls_traits::OpenMlsProvider;
use serde::{Deserialize, Serialize};
use serde_bytes::ByteBuf;

const CIPHERSUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_CHACHA20POLY1305_SHA256_Ed25519;

struct Provider {
    crypto: RustCrypto,
    storage: MemoryStorage,
}

impl OpenMlsProvider for Provider {
    type CryptoProvider = RustCrypto;
    type RandProvider = RustCrypto;
    type StorageProvider = MemoryStorage;

    fn storage(&self) -> &Self::StorageProvider {
        &self.storage
    }

    fn crypto(&self) -> &Self::CryptoProvider {
        &self.crypto
    }

    fn rand(&self) -> &Self::RandProvider {
        &self.crypto
    }
}

impl Provider {
    fn new() -> Self {
        Self {
            crypto: RustCrypto::default(),
            storage: MemoryStorage::default(),
        }
    }

    fn export_storage(&self) -> Vec<(Vec<u8>, Vec<u8>)> {
        self.storage
            .values
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }

    fn import_storage(&self, entries: Vec<(Vec<u8>, Vec<u8>)>) {
        let mut values = self.storage.values.write().unwrap_or_else(|err| err.into_inner());
        *values = entries.into_iter().collect::<HashMap<_, _>>();
    }
}

#[derive(Serialize, Deserialize)]
struct PatientCredential {
    role: String,
    #[serde(with = "serde_bytes")]
    member: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    device: Vec<u8>,
    member: Vec<u8>,
    key_package: Vec<u8>,
    #[serde(default)]
    group: Vec<u8>,
    #[serde(default)]
    groups: Vec<Vec<u8>>,
    signer: Vec<u8>,
    storage: Vec<(Vec<u8>, Vec<u8>)>,
}

pub(crate) struct Engine {
    provider: Provider,
    signer: SignatureKeyPair,
    device: Vec<u8>,
    member: Vec<u8>,
    key_package: Vec<u8>,
    groups: Vec<Vec<u8>>,
}

#[derive(Deserialize)]
struct Request {
    op: String,
    #[serde(default)]
    device: Option<ByteBuf>,
    #[serde(default)]
    member: Option<ByteBuf>,
    #[serde(default)]
    snapshot: Option<ByteBuf>,
    #[serde(default)]
    welcome: Option<ByteBuf>,
    #[serde(default)]
    group: Option<ByteBuf>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    payload: Option<String>,
    #[serde(default)]
    message: Option<ByteBuf>,
}

#[derive(Serialize)]
struct Response {
    #[serde(with = "serde_bytes")]
    snapshot: Vec<u8>,
    #[serde(with = "serde_bytes")]
    key_package: Vec<u8>,
    #[serde(with = "serde_bytes")]
    group: Vec<u8>,
    epoch: u64,
    #[serde(with = "serde_bytes")]
    message: Vec<u8>,
    text: String,
    error: String,
}

pub fn call(bytes: &[u8]) -> Vec<u8> {
    let request: Request = match serde_json::from_slice(bytes) {
        Ok(request) => request,
        Err(err) => return encode_error(&err.to_string()),
    };
    let result = match request.op.as_str() {
        "create" => create(bytes_of(request.device), bytes_of(request.member)),
        "createKeyPackage" => create_key_package(bytes_of(request.snapshot)),
        "join" => join(bytes_of(request.snapshot), bytes_of(request.welcome)),
        "encrypt" => encrypt(bytes_of(request.snapshot), bytes_of(request.group), request.text.unwrap_or_default()),
        "encryptPayload" => encrypt_payload(
            bytes_of(request.snapshot),
            bytes_of(request.group),
            request.payload.unwrap_or_default(),
        ),
        "decrypt" => decrypt(bytes_of(request.snapshot), bytes_of(request.group), bytes_of(request.message)),
        "isJoined" => is_joined(bytes_of(request.snapshot), bytes_of(request.group)),
        "manager" => return manager::call(bytes),
        _ => Err("unknown mls operation".to_string()),
    };
    match result {
        Ok(response) => encode_response(response),
        Err(err) => encode_error(&err),
    }
}

fn create(device: Vec<u8>, member: Vec<u8>) -> Result<Response, String> {
    if device.len() != 16 || member.len() != 16 {
        return Err("device and member ids must be 16 bytes".to_string());
    }
    let engine = Engine::create(device, member)?;
    let key_package = engine.key_package.clone();
    let snapshot = engine.snapshot()?;
    Ok(response(snapshot, key_package, Vec::new(), 0, Vec::new(), String::new()))
}

fn create_key_package(snapshot: Vec<u8>) -> Result<Response, String> {
    let mut engine = Engine::open(&snapshot)?;
    let key_package = engine.create_key_package()?;
    let snapshot = engine.snapshot()?;
    Ok(response(snapshot, key_package, Vec::new(), 0, Vec::new(), String::new()))
}

fn join(snapshot: Vec<u8>, welcome: Vec<u8>) -> Result<Response, String> {
    let mut engine = Engine::open(&snapshot)?;
    let (group, epoch) = engine.join(&welcome)?;
    let key_package = engine.key_package.clone();
    let snapshot = engine.snapshot()?;
    Ok(response(snapshot, key_package, group, epoch, Vec::new(), String::new()))
}

fn is_joined(snapshot: Vec<u8>, group: Vec<u8>) -> Result<Response, String> {
    let engine = Engine::open(&snapshot)?;
    let joined = engine.is_joined(&group);
    let key_package = engine.key_package.clone();
    let snapshot = engine.snapshot()?;
    Ok(response(
        snapshot,
        key_package,
        group,
        0,
        Vec::new(),
        if joined { "1".to_string() } else { "0".to_string() },
    ))
}

fn encrypt(snapshot: Vec<u8>, group: Vec<u8>, text: String) -> Result<Response, String> {
    let mut engine = Engine::open(&snapshot)?;
    let (epoch, message) = engine.encrypt(&group, &text)?;
    let key_package = engine.key_package.clone();
    let snapshot = engine.snapshot()?;
    Ok(response(snapshot, key_package, group, epoch, message, String::new()))
}

fn encrypt_payload(snapshot: Vec<u8>, group: Vec<u8>, payload: String) -> Result<Response, String> {
    let mut engine = Engine::open(&snapshot)?;
    let (epoch, message) = engine.encrypt_payload(&group, payload.as_bytes())?;
    let key_package = engine.key_package.clone();
    let snapshot = engine.snapshot()?;
    Ok(response(snapshot, key_package, group, epoch, message, String::new()))
}

fn decrypt(snapshot: Vec<u8>, group: Vec<u8>, message: Vec<u8>) -> Result<Response, String> {
    let mut engine = Engine::open(&snapshot)?;
    let text = engine.decrypt(&group, &message)?;
    let key_package = engine.key_package.clone();
    let epoch = 0;
    let snapshot = engine.snapshot()?;
    Ok(response(snapshot, key_package, group, epoch, Vec::new(), text))
}

fn response(
    snapshot: Vec<u8>,
    key_package: Vec<u8>,
    group: Vec<u8>,
    epoch: u64,
    message: Vec<u8>,
    text: String,
) -> Response {
    Response {
        snapshot,
        key_package,
        group,
        epoch,
        message,
        text,
        error: String::new(),
    }
}

fn encode_response(response: Response) -> Vec<u8> {
    serde_json::to_vec(&response).unwrap_or_default()
}

fn encode_error(error: &str) -> Vec<u8> {
    encode_response(Response {
        snapshot: Vec::new(),
        key_package: Vec::new(),
        group: Vec::new(),
        epoch: 0,
        message: Vec::new(),
        text: String::new(),
        error: error.to_string(),
    })
}

fn bytes_of(value: Option<ByteBuf>) -> Vec<u8> {
    value.map(|value| value.into_vec()).unwrap_or_default()
}

impl Engine {
    pub(crate) fn create(device: Vec<u8>, member: Vec<u8>) -> Result<Self, String> {
        let provider = Provider::new();
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm()).map_err(show)?;
        signer.store(provider.storage()).map_err(show)?;
        let credential = serde_json::to_vec(&PatientCredential {
            role: "patient".to_string(),
            member: member.clone(),
        })
        .map_err(show)?;
        let credential = CredentialWithKey {
            credential: BasicCredential::new(credential).into(),
            signature_key: signer.public().into(),
        };
        let bundle = KeyPackage::builder()
            .build(CIPHERSUITE, &provider, &signer, credential)
            .map_err(show)?;
        let key_package = bundle.key_package().tls_serialize_detached().map_err(show)?;
        Ok(Self {
            provider,
            signer,
            device,
            member,
            key_package,
            groups: Vec::new(),
        })
    }

    pub(crate) fn create_key_package(&mut self) -> Result<Vec<u8>, String> {
        let credential = serde_json::to_vec(&PatientCredential {
            role: "patient".to_string(),
            member: self.member.clone(),
        })
        .map_err(show)?;
        let credential = CredentialWithKey {
            credential: BasicCredential::new(credential).into(),
            signature_key: self.signer.public().into(),
        };
        let bundle = KeyPackage::builder()
            .build(CIPHERSUITE, &self.provider, &self.signer, credential)
            .map_err(show)?;
        let key_package = bundle.key_package().tls_serialize_detached().map_err(show)?;
        self.key_package = key_package.clone();
        Ok(key_package)
    }

    pub(crate) fn open(bytes: &[u8]) -> Result<Self, String> {
        let snapshot: Snapshot = serde_json::from_slice(bytes).map_err(show)?;
        let provider = Provider::new();
        provider.import_storage(snapshot.storage);
        let signer: SignatureKeyPair = serde_json::from_slice(&snapshot.signer).map_err(show)?;
        signer.store(provider.storage()).map_err(show)?;
        let mut groups = snapshot.groups;
        if groups.is_empty() && snapshot.group.len() == 16 {
            groups.push(snapshot.group);
        }
        Ok(Self {
            provider,
            signer,
            device: snapshot.device,
            member: snapshot.member,
            key_package: snapshot.key_package,
            groups,
        })
    }

    pub(crate) fn snapshot(&self) -> Result<Vec<u8>, String> {
        let snapshot = Snapshot {
            device: self.device.clone(),
            member: self.member.clone(),
            key_package: self.key_package.clone(),
            group: self.groups.last().cloned().unwrap_or_default(),
            groups: self.groups.clone(),
            signer: serde_json::to_vec(&self.signer).map_err(show)?,
            storage: self.provider.export_storage(),
        };
        serde_json::to_vec(&snapshot).map_err(show)
    }

    pub(crate) fn join(&mut self, welcome: &[u8]) -> Result<(Vec<u8>, u64), String> {
        let incoming = MlsMessageIn::tls_deserialize_exact(welcome).map_err(show)?;
        let MlsMessageBodyIn::Welcome(welcome) = incoming.extract() else {
            return Err("welcome is invalid".to_string());
        };
        let config = MlsGroupJoinConfig::builder().build();
        let staged = StagedWelcome::new_from_welcome(&self.provider, &config, welcome, None).map_err(show)?;
        let group = staged.into_group(&self.provider).map_err(show)?;
        let group_id = group.group_id().as_slice().to_vec();
        let epoch = group.epoch().as_u64();
        if !self.groups.iter().any(|item| item == &group_id) {
            self.groups.push(group_id.clone());
        }
        Ok((group_id, epoch))
    }

    pub(crate) fn is_joined(&self, group_id: &[u8]) -> bool {
        self.groups.iter().any(|item| item.as_slice() == group_id)
            && MlsGroup::load(self.provider.storage(), &GroupId::from_slice(group_id))
                .ok()
                .flatten()
                .is_some()
    }

    pub(crate) fn encrypt(&mut self, group_id: &[u8], text: &str) -> Result<(u64, Vec<u8>), String> {
        let plain = ee2e_message_relay::encode_note(text)?;
        self.encrypt_payload(group_id, &plain)
    }

    pub(crate) fn encrypt_payload(&mut self, group_id: &[u8], plain: &[u8]) -> Result<(u64, Vec<u8>), String> {
        let mut group = MlsGroup::load(self.provider.storage(), &GroupId::from_slice(group_id))
            .map_err(show)?
            .ok_or_else(|| "unknown group".to_string())?;
        let epoch = group.epoch().as_u64();
        let message = group
            .create_message(&self.provider, &self.signer, plain)
            .map_err(show)?
            .to_bytes()
            .map_err(show)?;
        Ok((epoch, message))
    }

    pub(crate) fn device(&self) -> &[u8] {
        &self.device
    }

    pub(crate) fn member(&self) -> &[u8] {
        &self.member
    }

    pub(crate) fn key_package_bytes(&self) -> &[u8] {
        &self.key_package
    }

    pub(crate) fn decrypt(&mut self, group_id: &[u8], message: &[u8]) -> Result<String, String> {
        let mut group = MlsGroup::load(self.provider.storage(), &GroupId::from_slice(group_id))
            .map_err(show)?
            .ok_or_else(|| "unknown group".to_string())?;
        let incoming = MlsMessageIn::tls_deserialize_exact(message).map_err(show)?;
        let protocol = incoming.try_into_protocol_message().map_err(show)?;
        let processed = group.process_message(&self.provider, protocol).map_err(show)?;
        let plain = match processed.into_content() {
            ProcessedMessageContent::ApplicationMessage(application) => application.into_bytes(),
            _ => return Err("expected an application message".to_string()),
        };
        let decoded = ee2e_message_relay::decode_application(&plain)?;
        serde_json::to_string(&decoded).map_err(|err| err.to_string())
    }
}

fn show(err: impl std::fmt::Debug) -> String {
    format!("{err:?}")
}

#[cfg(target_arch = "wasm32")]
mod wasm_api {
    use std::alloc::{alloc, Layout};
    use std::sync::Mutex;

    static POOL: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    fn custom_random_02(dest: &mut [u8]) -> Result<(), getrandom_02::Error> {
        fill_pool(dest).map_err(|_| getrandom_02::Error::UNSUPPORTED)
    }

    fn fill_pool(dest: &mut [u8]) -> Result<(), ()> {
        let mut pool = POOL.lock().unwrap_or_else(|err| err.into_inner());
        if pool.len() < dest.len() {
            return Err(());
        }
        dest.copy_from_slice(&pool[..dest.len()]);
        pool.drain(..dest.len());
        Ok(())
    }

    getrandom_02::register_custom_getrandom!(custom_random_02);

    #[no_mangle]
    pub extern "C" fn mls_alloc(len: i32) -> *mut u8 {
        if len <= 0 {
            return std::ptr::null_mut();
        }
        let layout = Layout::from_size_align(len as usize, 1).unwrap_or(Layout::new::<u8>());
        unsafe { alloc(layout) }
    }

    #[no_mangle]
    pub extern "C" fn mls_entropy(ptr: *const u8, len: i32) {
        if ptr.is_null() || len <= 0 {
            return;
        }
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
        POOL.lock().unwrap_or_else(|err| err.into_inner()).extend_from_slice(bytes);
    }

    #[no_mangle]
    pub extern "C" fn mls_call(ptr: *const u8, len: i32) -> i64 {
        if ptr.is_null() || len < 0 {
            return 0;
        }
        let input = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
        let output = super::call(input);
        let out_len = output.len();
        let out_ptr = mls_alloc(out_len as i32);
        if out_ptr.is_null() {
            return 0;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(output.as_ptr(), out_ptr, out_len);
        }
        ((out_len as i64) << 32) | (out_ptr as i64)
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;
    use openmls_rust_crypto::OpenMlsRustCrypto;

    pub struct PracticeChat {
        pub group: Vec<u8>,
        pub welcome: Vec<u8>,
        provider: OpenMlsRustCrypto,
        signer: SignatureKeyPair,
    }

    impl PracticeChat {
        pub fn encrypt_note(&self, text: &str) -> Vec<u8> {
            let mut group = MlsGroup::load(self.provider.storage(), &GroupId::from_slice(&self.group))
                .unwrap()
                .unwrap();
            let plain = ee2e_message_relay::encode_note(text).unwrap();
            group.create_message(&self.provider, &self.signer, &plain).unwrap().to_bytes().unwrap()
        }
    }

    pub fn practice_welcome(key_package: &[u8], group_id: [u8; 16]) -> PracticeChat {
        let practice = OpenMlsRustCrypto::default();
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm()).unwrap();
        signer.store(practice.storage()).unwrap();
        let credential = CredentialWithKey {
            credential: BasicCredential::new(b"practice".to_vec()).into(),
            signature_key: signer.public().into(),
        };
        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(CIPHERSUITE)
            .use_ratchet_tree_extension(true)
            .build();
        let mut practice_group = MlsGroup::new_with_group_id(
            &practice,
            &signer,
            &config,
            GroupId::from_slice(&group_id),
            credential,
        )
        .unwrap();
        let incoming = KeyPackageIn::tls_deserialize_exact(key_package).unwrap();
        let package = incoming.validate(practice.crypto(), ProtocolVersion::Mls10).unwrap();
        let (_commit, welcome, _info) = practice_group.add_members(&practice, &signer, &[package]).unwrap();
        practice_group.merge_pending_commit(&practice).unwrap();
        PracticeChat {
            group: group_id.to_vec(),
            welcome: welcome.to_bytes().unwrap(),
            provider: practice,
            signer,
        }
    }
}

#[cfg(test)]
mod tests {
    use openmls_rust_crypto::OpenMlsRustCrypto;
    use super::*;

    #[test]
    fn patient_joins_and_exchanges_notes() {
        let device = [7u8; 16];
        let member = [9u8; 16];
        let created = create(device.to_vec(), member.to_vec()).unwrap();
        assert!(created.error.is_empty());
        assert!(!created.key_package.is_empty());

        let practice = OpenMlsRustCrypto::default();
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm()).unwrap();
        signer.store(practice.storage()).unwrap();
        let credential = CredentialWithKey {
            credential: BasicCredential::new(b"practice".to_vec()).into(),
            signature_key: signer.public().into(),
        };
        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(CIPHERSUITE)
            .use_ratchet_tree_extension(true)
            .build();
        let mut group_id = [3u8; 16];
        group_id[0] = 4;
        let mut practice_group = MlsGroup::new_with_group_id(
            &practice,
            &signer,
            &config,
            GroupId::from_slice(&group_id),
            credential,
        )
        .unwrap();
        let incoming = KeyPackageIn::tls_deserialize_exact(&created.key_package).unwrap();
        let package = incoming.validate(practice.crypto(), ProtocolVersion::Mls10).unwrap();
        let (_commit, welcome, _info) = practice_group.add_members(&practice, &signer, &[package]).unwrap();
        practice_group.merge_pending_commit(&practice).unwrap();
        let welcome_bytes = welcome.to_bytes().unwrap();
        let joined = join(created.snapshot.clone(), welcome_bytes).unwrap();
        assert!(joined.error.is_empty());
        assert_eq!(joined.group, group_id.to_vec());

        let plain = ee2e_message_relay::encode_note("hello from the practice").unwrap();
        let outgoing = practice_group.create_message(&practice, &signer, &plain).unwrap().to_bytes().unwrap();
        let opened = decrypt(joined.snapshot.clone(), joined.group.clone(), outgoing).unwrap();
        let decoded: serde_json::Value = serde_json::from_str(&opened.text).unwrap();
        assert_eq!(decoded["type"], "text");
        assert_eq!(decoded["text"], "hello from the practice");

        let sealed = encrypt(opened.snapshot, joined.group.clone(), "hello from the patient".to_string()).unwrap();
        let incoming = MlsMessageIn::tls_deserialize_exact(&sealed.message).unwrap();
        let protocol = incoming.try_into_protocol_message().unwrap();
        let processed = practice_group.process_message(&practice, protocol).unwrap();
        match processed.into_content() {
            ProcessedMessageContent::ApplicationMessage(application) => {
                assert_eq!(
                    ee2e_message_relay::decode_note(&application.into_bytes()).unwrap(),
                    "hello from the patient"
                );
            }
            _ => panic!("expected an application message"),
        }
    }

    #[test]
    fn session_keeps_two_groups_and_creates_key_package() {
        let created = create(vec![7u8; 16], vec![9u8; 16]).unwrap();
        let first = practice_welcome(&created.key_package, [3u8; 16]);
        let joined_first = join(created.snapshot.clone(), first.welcome.clone()).unwrap();
        let second_package = create_key_package(joined_first.snapshot.clone()).unwrap();
        assert_ne!(second_package.key_package, created.key_package);
        let second = practice_welcome(&second_package.key_package, [5u8; 16]);
        let joined_second = join(second_package.snapshot.clone(), second.welcome.clone()).unwrap();
        assert!(is_joined(joined_second.snapshot.clone(), first.group.clone()).unwrap().text == "1");
        assert!(is_joined(joined_second.snapshot.clone(), second.group.clone()).unwrap().text == "1");

        let opened_first = decrypt(
            joined_second.snapshot.clone(),
            first.group.clone(),
            first.encrypt("one"),
        )
        .unwrap();
        let opened_second = decrypt(
            opened_first.snapshot.clone(),
            second.group.clone(),
            second.encrypt("two"),
        )
        .unwrap();
        let first_text: serde_json::Value = serde_json::from_str(&opened_first.text).unwrap();
        let second_text: serde_json::Value = serde_json::from_str(&opened_second.text).unwrap();
        assert_eq!(first_text["text"], "one");
        assert_eq!(second_text["text"], "two");

        let restored = Engine::open(&opened_second.snapshot).unwrap();
        assert!(restored.is_joined(&first.group));
        assert!(restored.is_joined(&second.group));
        let sealed = encrypt(opened_second.snapshot, first.group.clone(), "again".to_string()).unwrap();
        first.decrypt(&sealed.message);
    }

    struct PracticeChat {
        group: Vec<u8>,
        welcome: Vec<u8>,
        provider: OpenMlsRustCrypto,
        signer: SignatureKeyPair,
    }

    impl PracticeChat {
        fn encrypt(&self, text: &str) -> Vec<u8> {
            let mut group = MlsGroup::load(self.provider.storage(), &GroupId::from_slice(&self.group))
                .unwrap()
                .unwrap();
            let plain = ee2e_message_relay::encode_note(text).unwrap();
            group.create_message(&self.provider, &self.signer, &plain).unwrap().to_bytes().unwrap()
        }

        fn decrypt(&self, message: &[u8]) {
            let mut group = MlsGroup::load(self.provider.storage(), &GroupId::from_slice(&self.group))
                .unwrap()
                .unwrap();
            let incoming = MlsMessageIn::tls_deserialize_exact(message).unwrap();
            let protocol = incoming.try_into_protocol_message().unwrap();
            group.process_message(&self.provider, protocol).unwrap();
        }
    }

    fn practice_welcome(key_package: &[u8], group_id: [u8; 16]) -> PracticeChat {
        let practice = OpenMlsRustCrypto::default();
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm()).unwrap();
        signer.store(practice.storage()).unwrap();
        let credential = CredentialWithKey {
            credential: BasicCredential::new(b"practice".to_vec()).into(),
            signature_key: signer.public().into(),
        };
        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(CIPHERSUITE)
            .use_ratchet_tree_extension(true)
            .build();
        let mut practice_group = MlsGroup::new_with_group_id(
            &practice,
            &signer,
            &config,
            GroupId::from_slice(&group_id),
            credential,
        )
        .unwrap();
        let incoming = KeyPackageIn::tls_deserialize_exact(key_package).unwrap();
        let package = incoming.validate(practice.crypto(), ProtocolVersion::Mls10).unwrap();
        let (_commit, welcome, _info) = practice_group.add_members(&practice, &signer, &[package]).unwrap();
        practice_group.merge_pending_commit(&practice).unwrap();
        PracticeChat {
            group: group_id.to_vec(),
            welcome: welcome.to_bytes().unwrap(),
            provider: practice,
            signer,
        }
    }
}
