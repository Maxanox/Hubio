//! Le registre de bout en bout : publier, vérifier, refuser ce qui est faux.

use std::path::Path;

use hubio_registry::metadata;
use hubio_registry::publish::{Repo, now_s};
use hubio_registry::{DirFetcher, PackageInfo, Trusted, archive};

fn component(dir: &Path, id: &str, version: &str) {
    std::fs::create_dir_all(dir.join("ui")).unwrap();
    std::fs::write(
        dir.join("hubio.toml"),
        format!("id = \"{id}\"\nname = \"Démo\"\nversion = \"{version}\"\nkind = \"app\"\nentry = \"ui/index.html\"\n"),
    )
    .unwrap();
    std::fs::write(dir.join("ui/index.html"), "<p>bonjour</p>").unwrap();
}

fn info(id: &str, version: &str) -> PackageInfo {
    PackageInfo {
        id: id.into(),
        version: version.into(),
        kind: "app".into(),
        name: "Démo".into(),
        summary: String::new(),
    }
}

struct Fixture {
    _tmp: tempfile::TempDir,
    repo: Repo,
    trusted: Trusted,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let repo = Repo::open(tmp.path().join("reg"), tmp.path().join("keys"));
    repo.init("Hubio").unwrap();
    let root = std::fs::read(repo.dir.join("1.root.json")).unwrap();
    let trusted = Trusted::from_root(&root).unwrap();
    Fixture {
        _tmp: tmp,
        repo,
        trusted,
    }
}

fn fetcher(repo: &Repo) -> DirFetcher {
    DirFetcher(repo.dir.clone())
}

#[test]
fn publier_puis_lire_le_catalogue() {
    let f = fixture();
    let src = f._tmp.path().join("app");
    component(&src, "org.example.demo", "1.0.0");
    f.repo
        .publish(&src, info("org.example.demo", "1.0.0"), None)
        .unwrap();
    let t = f
        .trusted
        .update(&mut fetcher(&f.repo), Some(now_s()))
        .unwrap();
    let cat = t.catalog();
    assert_eq!(cat.len(), 1);
    assert_eq!(cat[0].publisher, "Hubio");
    assert_eq!(cat[0].path, "packages/org.example.demo/1.0.0.hubio");
    // L'archive annoncée se dépaquette, à l'identique.
    let bytes = std::fs::read(f.repo.dir.join(&cat[0].path)).unwrap();
    assert_eq!(metadata::sha256_hex(&bytes), cat[0].target.sha256);
    let out = f._tmp.path().join("out");
    archive::unpack(&bytes, &out).unwrap();
    assert_eq!(
        std::fs::read_to_string(out.join("ui/index.html")).unwrap(),
        "<p>bonjour</p>"
    );
    assert_eq!(archive::pack(&src).unwrap(), bytes, "archive reproductible");
    // Une nouvelle version remplace l'ancienne dans le catalogue.
    component(&src, "org.example.demo", "1.1.0");
    f.repo
        .publish(&src, info("org.example.demo", "1.1.0"), None)
        .unwrap();
    let t2 = t.update(&mut fetcher(&f.repo), Some(now_s())).unwrap();
    assert_eq!(t2.catalog()[0].target.custom.version, "1.1.0");
    // Relire un cache donne le même état.
    let cache = f._tmp.path().join("cache");
    for (name, bytes) in t2.files() {
        let p = cache.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
    let again = f.trusted.update(&mut DirFetcher(cache), None).unwrap();
    assert_eq!(again.catalog(), t2.catalog());
}

#[test]
fn signature_fausse_ou_paquet_change_refuses() {
    let f = fixture();
    let src = f._tmp.path().join("app");
    component(&src, "org.example.demo", "1.0.0");
    f.repo
        .publish(&src, info("org.example.demo", "1.0.0"), None)
        .unwrap();
    // targets.json modifié à la main : son empreinte ne colle plus.
    let p = f.repo.dir.join("targets.json");
    let text = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, text.replace("Démo", "Démon")).unwrap();
    let e = f
        .trusted
        .update(&mut fetcher(&f.repo), Some(now_s()))
        .unwrap_err();
    assert!(
        e.to_string().contains("SHA-256") || e.to_string().contains("octets"),
        "{e}"
    );
    // Re-signé par snapshot/timestamp mais pas par la clé targets.
    f.repo.resign().unwrap();
    let e = f
        .trusted
        .update(&mut fetcher(&f.repo), Some(now_s()))
        .unwrap_err();
    assert!(e.to_string().contains("signature"), "{e}");
}

#[test]
fn retour_en_arriere_et_expiration_refuses() {
    let f = fixture();
    let old_ts = std::fs::read(f.repo.dir.join("timestamp.json")).unwrap();
    let old_snap = std::fs::read(f.repo.dir.join("snapshot.json")).unwrap();
    let src = f._tmp.path().join("app");
    component(&src, "org.example.demo", "1.0.0");
    f.repo
        .publish(&src, info("org.example.demo", "1.0.0"), None)
        .unwrap();
    let t = f
        .trusted
        .update(&mut fetcher(&f.repo), Some(now_s()))
        .unwrap();
    // Un miroir rend l'ancien timestamp : refusé.
    std::fs::write(f.repo.dir.join("timestamp.json"), &old_ts).unwrap();
    std::fs::write(f.repo.dir.join("snapshot.json"), &old_snap).unwrap();
    let e = t.update(&mut fetcher(&f.repo), Some(now_s())).unwrap_err();
    assert!(e.to_string().contains("retour en arrière"), "{e}");
    // Gel : métadonnées expirées.
    f.repo.resign().unwrap();
    let later = now_s() + 8 * 24 * 3600;
    let e = f
        .trusted
        .update(&mut fetcher(&f.repo), Some(later))
        .unwrap_err();
    assert!(e.to_string().contains("expiré"), "{e}");
    // Sans horloge (relecture du cache) : accepté.
    f.trusted.update(&mut fetcher(&f.repo), None).unwrap();
}

#[test]
fn rotation_de_cles() {
    let f = fixture();
    let t = f
        .trusted
        .update(&mut fetcher(&f.repo), Some(now_s()))
        .unwrap();
    f.repo.rotate("timestamp").unwrap();
    f.repo.rotate("root").unwrap();
    f.repo.rotate("targets").unwrap();
    let t2 = t.update(&mut fetcher(&f.repo), Some(now_s())).unwrap();
    assert_eq!(t2.root().version, 4);
    // Depuis la seule racine de l'image aussi.
    let t3 = f
        .trusted
        .update(&mut fetcher(&f.repo), Some(now_s()))
        .unwrap();
    assert_eq!(t3.root().version, 4);
    // Une racine signée par la seule nouvelle clé : refusée.
    let five = f.repo.dir.join("5.root.json");
    let four = std::fs::read_to_string(f.repo.dir.join("4.root.json")).unwrap();
    let env: metadata::Envelope = serde_json::from_str(&four).unwrap();
    let mut root: metadata::Root = serde_json::from_str(&env.signed).unwrap();
    root.version = 5;
    let k = metadata::generate_key().unwrap();
    let (id, public) = metadata::public(&k).unwrap();
    root.keys.insert(id.clone(), public);
    root.roles.insert(
        "root".into(),
        metadata::RoleKeys {
            keyids: vec![id],
            threshold: 1,
        },
    );
    std::fs::write(&five, metadata::sign(&root, &[&k]).unwrap()).unwrap();
    let e = t2.update(&mut fetcher(&f.repo), Some(now_s())).unwrap_err();
    assert!(format!("{e:#}").contains("5.root.json"), "{e:#}");
}

#[test]
fn un_editeur_reste_dans_son_prefixe() {
    let f = fixture();
    f.repo
        .delegate("atelier", "Atelier Marmite", "com.marmite")
        .unwrap();
    let src = f._tmp.path().join("app");
    component(&src, "com.marmite.cuisine", "1.0.0");
    f.repo
        .publish(&src, info("com.marmite.cuisine", "1.0.0"), Some("atelier"))
        .unwrap();
    let t = f
        .trusted
        .update(&mut fetcher(&f.repo), Some(now_s()))
        .unwrap();
    let cat = t.catalog();
    assert_eq!(cat.len(), 1);
    assert_eq!(cat[0].publisher, "Atelier Marmite");
    assert_eq!(cat[0].role, "atelier");
    // Un paquet hors de son préfixe : tout le fichier est refusé.
    let other = f._tmp.path().join("other");
    component(&other, "org.hubio.notes", "9.0.0");
    f.repo
        .publish(&other, info("org.hubio.notes", "9.0.0"), Some("atelier"))
        .unwrap();
    // L'éditeur est écarté (ses paquets sortent du catalogue), le registre
    // continue.
    let t2 = t.update(&mut fetcher(&f.repo), Some(now_s())).unwrap();
    assert!(t2.catalog().is_empty());
    assert!(
        t2.warnings()[0].contains("sort de com.marmite"),
        "{:?}",
        t2.warnings()
    );
    assert!(metadata::prefix_covers("com.marmite", "com.marmite.x"));
    assert!(!metadata::prefix_covers("com.marmite", "com.marmitex"));
}

#[test]
fn archive_hostile_refusee() {
    let tmp = tempfile::tempdir().unwrap();
    let mut b = tar::Builder::new(Vec::new());
    let mut h = tar::Header::new_gnu();
    h.set_size(1);
    h.set_mode(0o644);
    h.set_entry_type(tar::EntryType::Regular);
    // `append_data` refuse `..` : on écrit le nom à la main.
    h.as_gnu_mut().unwrap().name[..9].copy_from_slice(b"../evil.t");
    h.set_cksum();
    b.append(&h, &b"x"[..]).unwrap();
    let bytes = zstd::encode_all(b.into_inner().unwrap().as_slice(), 3).unwrap();
    let e = archive::unpack(&bytes, &tmp.path().join("o")).unwrap_err();
    assert!(e.to_string().contains("refusé"), "{e}");
    assert!(!tmp.path().join("o").exists());
    assert!(!tmp.path().join("evil.t").exists());

    let mut b = tar::Builder::new(Vec::new());
    let mut h = tar::Header::new_gnu();
    h.set_entry_type(tar::EntryType::Symlink);
    h.set_size(0);
    b.append_link(&mut h, "hubio.toml", "/etc/passwd").unwrap();
    let bytes = zstd::encode_all(b.into_inner().unwrap().as_slice(), 3).unwrap();
    assert!(archive::unpack(&bytes, &tmp.path().join("o2")).is_err());
}

#[test]
fn un_editeur_expire_ne_bloque_pas_le_registre() {
    let f = fixture();
    f.repo
        .delegate("atelier", "Atelier", "com.marmite")
        .unwrap();
    let src = f._tmp.path().join("app");
    component(&src, "com.marmite.cuisine", "1.0.0");
    f.repo
        .publish(&src, info("com.marmite.cuisine", "1.0.0"), Some("atelier"))
        .unwrap();
    let off = f._tmp.path().join("off");
    component(&off, "org.hubio.demo", "1.0.0");
    f.repo
        .publish(&off, info("org.hubio.demo", "1.0.0"), None)
        .unwrap();
    let t = f
        .trusted
        .update(&mut fetcher(&f.repo), Some(now_s()))
        .unwrap();
    assert_eq!(t.catalog().len(), 2);
    // L'éditeur publie, mais son fichier manque au miroir : seul l'éditeur
    // est écarté.
    component(&src, "com.marmite.cuisine", "1.1.0");
    f.repo
        .publish(&src, info("com.marmite.cuisine", "1.1.0"), Some("atelier"))
        .unwrap();
    std::fs::rename(
        f.repo.dir.join("delegated/atelier.json"),
        f._tmp.path().join("a.json"),
    )
    .unwrap();
    let t2 = t.update(&mut fetcher(&f.repo), Some(now_s())).unwrap();
    let cat = t2.catalog();
    assert_eq!(cat.len(), 1);
    assert!(cat[0].official);
    assert!(t2.entry_expires(&cat[0]).unwrap() > now_s());
    // Il revient : sa version ne peut pas reculer (mémoire gardée).
    std::fs::rename(
        f._tmp.path().join("a.json"),
        f.repo.dir.join("delegated/atelier.json"),
    )
    .unwrap();
    let t3 = t2.update(&mut fetcher(&f.repo), Some(now_s())).unwrap();
    assert_eq!(t3.catalog().len(), 2);
    // Un éditeur nommé comme le registre est refusé.
    assert!(metadata::check_role_name("targets").is_err());
}

#[test]
fn resign_renouvelle_les_expirations() {
    let f = fixture();
    f.repo.resign().unwrap();
    let t = f
        .trusted
        .update(&mut fetcher(&f.repo), Some(now_s()))
        .unwrap();
    // Dans 300 jours, la racine et targets (365 jours) expireraient bientôt :
    // resign les renouvelle (on ne peut pas avancer l'horloge du signataire,
    // on vérifie seulement qu'un resign de plus reste accepté).
    f.repo.resign().unwrap();
    t.update(&mut fetcher(&f.repo), Some(now_s())).unwrap();
}
