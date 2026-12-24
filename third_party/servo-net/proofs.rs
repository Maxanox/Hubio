/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Hubio (see HUBIO.md): whether a host proved who it is, for the embedder to
//! say, and the certificates its user went on without. Servo keeps the first
//! for itself, and its own way to accept a certificate needs one process.

use std::collections::{HashMap, HashSet};

use parking_lot::Mutex;
use rustls_pki_types::{CertificateDer, ServerName};

#[derive(Default)]
struct Proofs {
    /// What the last handshake with each host said: the certificate, when it
    /// is not valid.
    hosts: HashMap<String, Option<CertificateDer<'static>>>,
    /// The user went on, on this host with this certificate.
    accepted: HashSet<(String, CertificateDer<'static>)>,
}

static PROOFS: Mutex<Option<Proofs>> = Mutex::new(None);
/// Past this many hosts, they are forgotten (an unknown host is not proven).
const MOST: usize = 10_000;

fn key(host: &str) -> String {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase()
}

fn note(name: &ServerName<'_>, bad: Option<CertificateDer<'static>>) {
    let mut proofs = PROOFS.lock();
    let hosts = &mut proofs.get_or_insert_default().hosts;
    if hosts.len() >= MOST {
        hosts.clear();
    }
    hosts.insert(key(&name.to_str()), bad);
}

pub(crate) fn valid(name: &ServerName<'_>) {
    note(name, None);
}

/// Whether to go on all the same: the user said so.
pub(crate) fn not_valid(name: &ServerName<'_>, certificate: &CertificateDer<'_>) -> bool {
    let certificate = certificate.clone().into_owned();
    note(name, Some(certificate.clone()));
    PROOFS
        .lock()
        .as_ref()
        .is_some_and(|p| p.accepted.contains(&(key(&name.to_str()), certificate)))
}

/// `Some(true)`: its certificate is valid. `Some(false)`: it is not, whether
/// or not the user went on. `None`: no answer from it yet.
pub fn proven(host: &str) -> Option<bool> {
    let proofs = PROOFS.lock();
    Some(proofs.as_ref()?.hosts.get(&key(host))?.is_none())
}

/// The user goes on without a proof: this host, with the certificate it just
/// showed, until the end of the process.
pub fn accept(host: &str) {
    let mut proofs = PROOFS.lock();
    let Some(proofs) = proofs.as_mut() else {
        return;
    };
    if let Some(Some(certificate)) = proofs.hosts.get(&key(host)) {
        proofs.accepted.insert((key(host), certificate.clone()));
    }
}
