// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Chain8:SDK
// SPDX-License-Identifier: Apache-2.0

//! Chain8 signed wire contracts. See DESIGN.md.
pub mod journal;
use ml_dsa::{MlDsa65, Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

/// Settlement action with opaque account and evidence references.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Action {
    Admit {
        holder: u64,
        entity: u64,
        residency: u64,
        evidence: u64,
    },
    Freeze {
        holder: u64,
        frozen: bool,
        reason: u64,
    },
    Suspend(bool),
    Snapshot {
        version: u64,
        through: u64,
        value: u64,
        evidence: u64,
        reconciled: Vec<(u64, u64)>,
    },
    Mint {
        holder: u64,
        units: u64,
        source: u64,
        reference: u64,
        snapshot: u64,
    },
    Transfer {
        recipient: u64,
        units: u64,
    },
    Redeem {
        claim: u64,
        units: u64,
        fee: u64,
        payout: u64,
        deadline: u64,
    },
    Deny {
        holder: u64,
        reason: u64,
    },
    Close {
        holder: u64,
    },
    DayClose {
        day: u32,
        cutoff: u64,
    },
    Valuation {
        day: u32,
        cutoff: u64,
        height: u64,
        version: u64,
        through: u64,
        value: u64,
        evidence: u64,
        reconciled: Vec<(u64, u64)>,
    },
}

/// Operation submitted to the signing boundary.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Command {
    pub chain: u64,
    pub environment: u64,
    pub asset: u64,
    pub rules: u64,
    pub actor: u64,
    pub sequence: u64,
    pub expiry: u64,
    pub action: Action,
}

/// An authenticated notification, not a quorum certificate.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Event {
    pub id: u64,
    pub height: u64,
    pub root: [u8; 32],
    pub command: Command,
}

/// The caller supplies independently resolved routing context.
#[derive(Clone, Copy)]
pub struct Scope {
    pub chain: u64,
    pub environment: u64,
    pub asset: u64,
}

/// Encode and authenticate exact canonical payloads.
pub trait Wire: Serialize + serde::de::DeserializeOwned {
    const DOMAIN: &'static str;
    fn command(&self) -> &Command;

    fn bytes(&self) -> Result<Vec<u8>, postcard::Error> {
        postcard::to_allocvec(&(Self::DOMAIN, self))
    }

    fn verified(
        bytes: &[u8],
        signature: &[u8],
        key: &VerifyingKey<MlDsa65>,
        scope: Scope,
    ) -> Option<Self> {
        if bytes.len() > 1_048_576 {
            return None;
        }
        let signature = Signature::<MlDsa65>::try_from(signature).ok()?;
        key.verify(bytes, &signature).ok()?;
        let (domain, message): (&str, Self) = postcard::from_bytes(bytes).ok()?;
        let command = message.command();
        if domain != Self::DOMAIN
            || message.bytes().ok()? != bytes
            || command.chain != scope.chain
            || command.environment != scope.environment
            || command.asset != scope.asset
        {
            return None;
        }
        Some(message)
    }
}

impl Wire for Command {
    const DOMAIN: &'static str = "chain8:operation:v1";
    fn command(&self) -> &Command {
        self
    }
}

impl Wire for Event {
    const DOMAIN: &'static str = "chain8:event:v1";
    fn command(&self) -> &Command {
        &self.command
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ml_dsa::{Generate, Keypair, Signer, SigningKey};

    #[test]
    fn wire_contract() {
        let signer = SigningKey::<MlDsa65>::generate();
        let key = signer.verifying_key();
        let scope = Scope {
            chain: 1,
            environment: 2,
            asset: 10,
        };
        let command = Command {
            chain: 1,
            environment: 2,
            asset: 10,
            rules: 1,
            actor: 3,
            sequence: 1,
            expiry: 100,
            action: Action::Transfer {
                recipient: 4,
                units: 40,
            },
        };
        let bytes = command.bytes().unwrap();
        assert_eq!(
            bytes,
            b"\x13chain8:operation:v1\x01\x02\x0a\x01\x03\x01\x64\x05\x04\x28"
        );
        let signature = signer.sign(&bytes).encode();
        assert_eq!(
            Command::verified(&bytes, &signature, &key, scope),
            Some(command.clone())
        );
        assert!(
            Command::verified(
                &bytes,
                &signature,
                &key,
                Scope {
                    environment: 3,
                    ..scope
                }
            )
            .is_none()
        );
        for index in 0..bytes.len() {
            let mut altered = bytes.clone();
            altered[index] ^= 1;
            assert!(Command::verified(&altered, &signature, &key, scope).is_none());
        }
        let event = Event {
            id: 8,
            height: 9,
            root: [7; 32],
            command,
        };
        let mut encoded = event.bytes().unwrap();
        assert_eq!(
            Event::verified(&encoded, &signer.sign(&encoded).encode(), &key, scope),
            Some(event)
        );
        encoded.push(0);
        assert!(Event::verified(&encoded, &signer.sign(&encoded).encode(), &key, scope).is_none());
    }
}
