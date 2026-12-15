//! Lire et écrire du CSV (RFC 4180) : virgules, guillemets doublés, retours
//! à la ligne dans une cellule entre guillemets. Pour les classeurs qui
//! s'ouvrent depuis un .csv ([`crate::sheet`]).

/// Les enregistrements d'un texte CSV (fins de ligne `\n`), chacun avec sa
/// fin de ligne ; une ligne vide n'en est pas un.
pub(crate) fn records(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    // Comme `fields` : un guillemet n'ouvre qu'au début d'un champ ; dedans,
    // `""` est un guillemet. Ailleurs (`5" nail`), c'est un caractère.
    let mut quoted = false;
    let mut start = true;
    let mut closed = false;
    for c in text.chars() {
        cur.push(c);
        let was_closed = std::mem::take(&mut closed);
        if quoted {
            if c == '"' {
                quoted = false;
                closed = true;
            }
            continue;
        }
        if c == '"' && (start || was_closed) {
            quoted = true;
            start = false;
            continue;
        }
        start = c == ',' || c == '\n';
        if c == '\n' {
            // Une ligne blanche reste une ligne (vide) : les numéros des
            // lignes suivent le fichier, et il se réécrit tel quel.
            if cur.trim().is_empty() {
                cur.clear();
                cur.push('\n');
            }
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.trim().is_empty() {
        cur.push('\n');
        out.push(cur);
    }
    out
}

/// Les champs d'un enregistrement.
pub(crate) fn fields(record: &str) -> Vec<String> {
    let rec = record.strip_suffix('\n').unwrap_or(record);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = rec.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted => {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            }
            '"' if cur.is_empty() => quoted = true,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Un enregistrement CSV, avec sa fin de ligne.
pub(crate) fn record(cells: &[String]) -> String {
    let mut out = String::new();
    for (i, c) in cells.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        // Une ligne d'une seule cellule vide s'écrit `""` : une ligne blanche
        // ne serait pas relue comme une ligne.
        let needs = c.contains([',', '"', '\n', '\r'])
            || c.trim() != c
            || (cells.len() == 1 && c.is_empty());
        if needs {
            out.push('"');
            out.push_str(&c.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(c);
        }
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_keeps_stray_quotes() {
        let text = "Name,Note\n\"Smith, Jo\",\"said \"\"hi\"\"\nthen left\"\n";
        let recs = records(text);
        assert_eq!(recs.len(), 2);
        assert_eq!(
            fields(&recs[1]),
            vec!["Smith, Jo", "said \"hi\"\nthen left"]
        );
        assert_eq!(record(&fields(&recs[1])), recs[1]);
        let inch = records("Item,N\n5\" nail,3\nbolt,4\n");
        assert_eq!(inch.len(), 3);
        assert_eq!(fields(&inch[1]), vec!["5\" nail", "3"]);
        assert_eq!(record(&["\t".to_owned()]), "\"\t\"\n");
        assert_eq!(record(&[String::new()]), "\"\"\n");
    }
}
