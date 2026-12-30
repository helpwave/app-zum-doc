use ed25519_dalek::{Signature, Verifier, VerifyingKey};

pub use crate::wire::signed_message_bytes;

pub fn verify_signature(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let Ok(key_bytes) = <[u8; 32]>::try_from(public_key) else {
        return false;
    };
    let Ok(signature_bytes) = <[u8; 64]>::try_from(signature) else {
        return false;
    };
    let Ok(key) = VerifyingKey::from_bytes(&key_bytes) else {
        return false;
    };
    key.verify(message, &Signature::from_bytes(&signature_bytes)).is_ok()
}

pub fn valid_public_key(public_key: &[u8]) -> bool {
    let Ok(key_bytes) = <[u8; 32]>::try_from(public_key) else {
        return false;
    };
    VerifyingKey::from_bytes(&key_bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn signed_bytes_include_the_canonical_fields() {
        let bytes = signed_message_bytes(&[1u8; 16], 7, &[2u8; 16], &[3u8; 16], b"cipher");
        assert!(bytes.starts_with(crate::wire::SIGNED_MESSAGE_PREFIX));
        assert_eq!(
            &bytes[crate::wire::SIGNED_MESSAGE_PREFIX.len()..crate::wire::SIGNED_MESSAGE_PREFIX.len() + 16],
            &[1u8; 16]
        );
        assert_eq!(
            &bytes[crate::wire::SIGNED_MESSAGE_PREFIX.len() + 16..crate::wire::SIGNED_MESSAGE_PREFIX.len() + 24],
            &7u64.to_be_bytes()
        );
    }

    #[test]
    fn signatures_verify_with_the_matching_key() {
        let signing = SigningKey::from_bytes(&[9u8; 32]);
        let message = signed_message_bytes(&[1u8; 16], 1, &[2u8; 16], &[3u8; 16], b"cipher");
        let signature = signing.sign(&message);
        assert!(verify_signature(signing.verifying_key().as_bytes(), &message, &signature.to_bytes()));
        assert!(!verify_signature(signing.verifying_key().as_bytes(), b"other", &signature.to_bytes()));
    }
}
