#[cfg(feature = "net")]
mod broker;
mod credentials;
#[cfg(feature = "server")]
mod http;
#[cfg(feature = "server")]
mod identity;
#[cfg(feature = "server")]
mod issuer;
#[cfg(feature = "server")]
mod schema;
#[cfg(feature = "server")]
mod server;
#[cfg(feature = "server")]
mod store;
#[cfg(feature = "server")]
mod websocket;
mod wire;

#[cfg(feature = "net")]
pub use broker::{Incoming, RelayClient, Welcome};
pub use credentials::{
    credential_request_bytes, decode_x509_credential, encode_x509_credential, grant_bytes, pem_to_der,
    verify_credential, verify_ed25519, IssuedCredential, CREDENTIAL_PREFIX, GRANT_PREFIX, ROLE_PATIENT,
    ROLE_PRACTICE,
};
#[cfg(feature = "server")]
pub use issuer::CredentialIssuer;
#[cfg(feature = "server")]
pub use server::serve;
#[cfg(feature = "server")]
pub use store::RelayStore;
pub use wire::*;
