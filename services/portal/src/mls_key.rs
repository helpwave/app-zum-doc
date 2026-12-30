use std::fs;
use std::path::Path;

use openmls::prelude::Ciphersuite;
use openmls_basic_credential::SignatureKeyPair;

use crate::inbox_key::ConfigError;

const CIPHERSUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_CHACHA20POLY1305_SHA256_Ed25519;
const FILE_NAME: &str = "mls-signer.json";

pub struct MlsIdentity {
    pub signer: SignatureKeyPair,
}

pub fn load_or_create_mls_identity(directory: &Path) -> Result<MlsIdentity, ConfigError> {
    fs::create_dir_all(directory).map_err(|err| ConfigError::new(format!("mls key store: {err}")))?;
    let path = directory.join(FILE_NAME);
    let signer = if path.exists() {
        let bytes = fs::read(&path).map_err(|err| ConfigError::new(format!("mls key store: {err}")))?;
        serde_json::from_slice(&bytes).map_err(|err| ConfigError::new(format!("mls key store: {err}")))?
    } else {
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm())
            .map_err(|err| ConfigError::new(format!("mls key store: {err:?}")))?;
        let bytes = serde_json::to_vec(&signer).map_err(|err| ConfigError::new(format!("mls key store: {err}")))?;
        fs::write(&path, bytes).map_err(|err| ConfigError::new(format!("mls key store: {err}")))?;
        set_private(&path)?;
        signer
    };
    Ok(MlsIdentity { signer })
}

fn set_private(path: &Path) -> Result<(), ConfigError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|err| ConfigError::new(format!("mls key store: {err}")))?;
    }
    let _ = path;
    Ok(())
}
