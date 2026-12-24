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
    /// The hosts whose page about a bad certificate is shown, and the
    /// certificate it is about: the only ones the user can accept.
    shown: HashMap<String, CertificateDer<'static>>,
}

impl Proofs {
    fn went_on(&self, host: &str) -> bool {
        self.accepted.iter().any(|(accepted, _)| accepted == host)
    }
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
    let proofs = proofs.get_or_insert_default();
    let host = key(&name.to_str());
    let went_on = proofs.went_on(&host);
    // What the user went on with may still be on screen: a good answer since
    // then doesn't make it proven.
    if bad.is_none() && went_on {
        return;
    }
    if proofs.hosts.len() >= MOST {
        let accepted = &proofs.accepted;
        proofs
            .hosts
            .retain(|known, _| accepted.iter().any(|(host, _)| host == known));
    }
    proofs.hosts.insert(host, bad);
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

/// What a page of this host came to: the page about its certificate, or not.
pub(crate) fn page(host: &str, bad: Option<&[u8]>) {
    let mut proofs = PROOFS.lock();
    let shown = &mut proofs.get_or_insert_default().shown;
    match bad {
        Some(bad) => {
            if shown.len() >= MOST {
                shown.clear();
            }
            shown.insert(key(host), CertificateDer::from(bad.to_vec()));
        },
        None => {
            shown.remove(&key(host));
        },
    }
}

/// The user goes on without a proof: this host, with the certificate that the
/// page on screen is about, until the end of the process. Nothing happens when
/// there is no such page: any page can ask for this.
pub fn accept(host: &str) {
    let mut proofs = PROOFS.lock();
    let Some(proofs) = proofs.as_mut() else {
        return;
    };
    if let Some(certificate) = proofs.shown.remove(&key(host)) {
        proofs.accepted.insert((key(host), certificate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_page_about_a_certificate_can_be_gone_on_with() {
        let name = ServerName::try_from("one.test").unwrap();
        let certificate = CertificateDer::from(vec![1, 2]);
        assert_eq!(proven("one.test"), None);
        assert!(!not_valid(&name, &certificate));
        // A script asks, on a page that is not about it.
        accept("one.test");
        assert!(!not_valid(&name, &certificate));
        page("one.test", Some(&[1, 2]));
        accept("ONE.test");
        assert!(not_valid(&name, &certificate));
        assert!(!not_valid(&name, &CertificateDer::from(vec![3])));
        // A good answer since then: what is on screen is not proven for it.
        valid(&name);
        assert_eq!(proven("one.test"), Some(false));
    }
}
