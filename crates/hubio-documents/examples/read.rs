//! `cargo run -p hubio-documents --example read -- file.pdf`: the words of a
//! document, read apart as the programs of Hubio do.

fn main() -> anyhow::Result<()> {
    if hubio_documents::apart::work_if_asked() {
        return Ok(());
    }
    for path in std::env::args().skip(1) {
        let kind =
            hubio_documents::kind(&path).ok_or_else(|| anyhow::anyhow!("{path}: what is it?"))?;
        let bytes = std::fs::read(&path)?;
        println!(
            "{}",
            hubio_documents::text(kind, bytes, hubio_documents::MAX_TEXT)?
        );
    }
    Ok(())
}
