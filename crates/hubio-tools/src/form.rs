//! Filling the forms of Web pages with the user's profile (docs/web.md):
//! which profile field an input of a page asks for, and how to write the
//! value there. Pure: the shell lists the inputs (`FORM_SCAN` of
//! `hubio-shell`), the core holds the values and the settings
//! (`profile/forms.rs` of `hubio-core`), the user decides.
//!
//! What a page says of its inputs is data from the site: at worst a value
//! goes in the wrong box of the same page, and the user sees the list first.
//! Never recognized: passwords, one-time codes, cards, user names, and what
//! is about someone else (an emergency contact, a recipient).
//!
//! Hubio's only tool here, `web_form_offer`, fills nothing: it shows the
//! list under its reply, and the user fills.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::profile::Field;
use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const OFFER_TOOL: &str = "web_form_offer";
pub const TOOLS: &[&str] = &[OFFER_TOOL];

/// Inputs looked at in a page, at most.
pub const MAX_INPUTS: usize = 80;

/// An input of a page, as its script describes it.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Input {
    /// Its rank among the page's inputs, and what identifies it there.
    pub i: u32,
    pub key: String,
    /// The rank of its `<form>`; -1 outside any.
    pub form: i32,
    /// `input`, `select` or `textarea`.
    pub tag: String,
    pub r#type: String,
    pub autocomplete: String,
    pub name: String,
    pub id: String,
    pub label: String,
    pub placeholder: String,
    /// The titles of the groups it is in (`<legend>`): "Emergency contact".
    pub group: String,
    /// `maxlength`, 0 when there is none.
    pub max: u32,
    /// Something is already written there: left alone.
    pub filled: bool,
}

/// What an input asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    First,
    Last,
    FullName,
    /// "Name" alone: the last name next to a first name, else the full name.
    Name,
    Nickname,
    Pronouns,
    Email,
    Phone,
    /// The country code on its own (`+33`).
    PhoneCode,
    /// The number without its country code.
    PhoneNational,
    BirthDate,
    BirthDay,
    BirthMonth,
    BirthYear,
    Street,
    PostalCode,
    City,
    Country,
    Language,
    Occupation,
    Organization,
}

/// Words of a text: accents removed, lower case, `firstName` cut in two,
/// one space around each.
fn words(text: &str) -> String {
    let mut out = String::from(" ");
    let mut lower = false;
    for c in text.chars().take(200) {
        if c.is_uppercase() && lower {
            out.push(' ');
        }
        lower = c.is_lowercase();
        let c = c.to_lowercase().next().unwrap_or(c);
        match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' => out.push('i'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => out.push('o'),
            'ú' | 'ù' | 'û' | 'ü' => out.push('u'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            'œ' => out.push_str("oe"),
            'ß' => out.push_str("ss"),
            // Combining accents: the letter alone.
            '\u{300}'..='\u{36f}' => {}
            c if c.is_alphanumeric() => out.push(c),
            _ if out.ends_with(' ') => {}
            _ => out.push(' '),
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

fn has(text: &str, any: &[&str]) -> bool {
    any.iter().any(|w| text.contains(&format!(" {w} ")))
}

/// Never filled, whatever else the input says.
const LEFT_ALONE: &[&str] = &[
    // Secrets, payments, searches.
    "password",
    "passwd",
    "pwd",
    "mot de passe",
    "passwort",
    "contrasena",
    "otp",
    "pin",
    "captcha",
    "verification code",
    "code de verification",
    "security code",
    "search",
    "recherche",
    "rechercher",
    "coupon",
    "promo",
    "voucher",
    "card",
    "carte",
    "cvv",
    "cvc",
    "iban",
    "bic",
    "ssn",
    "siret",
    "vat",
    "tva",
    "tax",
    "fax",
    "extension",
    "confirmation code",
    "digit code",
    "social security",
    "securite sociale",
    "wallet",
    // An account's name.
    "username",
    "user name",
    "userid",
    "login",
    "identifiant",
    "pseudo",
    "pseudonyme",
    // Something close, but else.
    "maiden",
    "birth name",
    "nom de naissance",
    "nom de jeune fille",
    "middle name",
    "middle initial",
    "place of birth",
    "birthplace",
    "lieu de naissance",
    "city of birth",
    "ville de naissance",
    "country of birth",
    "pays de naissance",
    "ip address",
    "website",
    "site web",
    "url",
    "subject",
    "objet",
    "sujet",
    "domain",
    "file name",
    "web address",
    "adresse web",
];

/// Someone else: left alone even when the page's `autocomplete` or the
/// input's type says what it wants.
const SOMEONE_ELSE: &[&str] = &[
    "emergency",
    "urgence",
    "recipient",
    "destinataire",
    "gift",
    "friend",
    "ami",
    "parent",
    "mother",
    "father",
    "mere",
    "pere",
    "spouse",
    "conjoint",
    "partner",
    "child",
    "enfant",
    "guest",
    "referrer",
    "parrain",
    "manager",
    "supervisor",
    "prevenir",
    "beneficiary",
    "beneficiaire",
    "colleague",
    "collegue",
    "invite",
    "inviter",
];

const FIRST: &[&str] = &[
    "first name",
    "firstname",
    "fname",
    "first",
    "given name",
    "givenname",
    "forename",
    "prenom",
    "vorname",
    "nome proprio",
];
const LAST: &[&str] = &[
    "last name",
    "lastname",
    "lname",
    "last",
    "surname",
    "family name",
    "familyname",
    "nom de famille",
    "nachname",
    "apellido",
    "apellidos",
    "cognome",
    "sobrenome",
];

fn from_words(t: &str) -> Option<Part> {
    use Part::*;
    let (first, last) = (has(t, FIRST), has(t, LAST));
    if has(t, &["email", "e mail", "mail", "courriel", "correo"]) {
        return Some(Email);
    }
    if has(
        t,
        &[
            "birth",
            "birthday",
            "birthdate",
            "dob",
            "naissance",
            "geburtsdatum",
            "nacimiento",
        ],
    ) {
        return Some(
            match (
                has(t, &["day", "jour", "dd", "jj"]),
                has(t, &["month", "mois", "mm"]),
                has(t, &["year", "annee", "yyyy", "aaaa"]),
            ) {
                (true, false, false) => BirthDay,
                (false, true, false) => BirthMonth,
                (false, false, true) => BirthYear,
                // None, or how to write the whole date: "(dd/mm/yyyy)".
                _ => BirthDate,
            },
        );
    }
    if has(
        t,
        &[
            "phone",
            "telephone",
            "tel",
            "mobile",
            "portable",
            "cell",
            "cellphone",
            "phonenumber",
            "telefon",
            "telefono",
            "handy",
            "landline",
            "land line",
        ],
    ) {
        let code = has(
            t,
            &[
                "country code",
                "code pays",
                "dial code",
                "indicatif",
                "prefix",
            ],
        );
        return Some(if code { PhoneCode } else { Phone });
    }
    if has(
        t,
        &[
            "postal code",
            "postalcode",
            "postcode",
            "post code",
            "zip",
            "zipcode",
            "code postal",
            "codepostal",
            "cp",
            "plz",
            "postleitzahl",
            "codigo postal",
            "cap",
        ],
    ) {
        return Some(PostalCode);
    }
    if has(
        t,
        &[
            "company",
            "organization",
            "organisation",
            "entreprise",
            "societe",
            "employer",
            "employeur",
            "school",
            "ecole",
            "university",
            "universite",
            "etablissement",
            "firma",
            "empresa",
        ],
    ) {
        return Some(Organization);
    }
    if has(
        t,
        &[
            "job title",
            "jobtitle",
            "occupation",
            "profession",
            "metier",
            "beruf",
        ],
    ) {
        return Some(Occupation);
    }
    if has(
        t,
        &[
            "city", "town", "ville", "commune", "localite", "stadt", "ciudad", "citta",
        ],
    ) {
        return Some(City);
    }
    if has(t, &["country", "pays", "land", "pais", "paese"]) {
        // "Country code" says neither which code nor of what.
        return (!has(t, &["code"])).then_some(Country);
    }
    if has(
        t,
        &[
            "street",
            "address",
            "adresse",
            "addr",
            "address1",
            "address line 1",
            "rue",
            "strasse",
            "direccion",
            "indirizzo",
        ],
    ) {
        // The second line: a floor, a building; nothing the profile holds.
        let second = has(
            t,
            &[
                "2",
                "3",
                "address2",
                "line2",
                "complement",
                "apartment",
                "apt",
                "suite",
                "batiment",
                "etage",
                "optional",
            ],
        );
        // The house number in a box of its own.
        let number = has(t, &["number", "numero", "no"]) && !has(t, &["and", "et", "name", "nom"]);
        return (!second && !number).then_some(Street);
    }
    if has(t, &["pronouns", "pronoms"]) {
        return Some(Pronouns);
    }
    if has(t, &["nickname", "preferred name", "surnom"]) {
        return Some(Nickname);
    }
    if has(
        t,
        &["full name", "fullname", "nom complet", "nombre completo"],
    ) || (first && last)
        || (has(t, &["prenom", "vorname"]) && has(t, &["nom", "name"]))
    {
        return Some(FullName);
    }
    if first {
        return Some(First);
    }
    if last {
        return Some(Last);
    }
    // "Name", "Your name", "Nom *": nothing else said.
    let mut rest = t.split_whitespace().peekable();
    let named = has(t, &["name", "nom", "nombre", "nome"]);
    let alone = rest.all(|w| {
        matches!(
            w,
            "name"
                | "nom"
                | "nombre"
                | "nome"
                | "your"
                | "votre"
                | "ton"
                | "tu"
                | "the"
                | "contact"
                | "customer"
                | "client"
                | "required"
                | "obligatoire"
                | "input"
                | "field"
                | "form"
        )
    });
    (named && alone).then_some(Name)
}

/// The meaning of `autocomplete` (HTML standard): `Ok(None)` when it says
/// nothing usable, `Err` when the input must be left alone.
fn from_autocomplete(value: &str) -> Result<Option<Part>, ()> {
    use Part::*;
    let value = value.to_ascii_lowercase();
    if value.split_whitespace().any(|t| t == "fax" || t == "pager") {
        return Err(());
    }
    let mut tokens = value.split_whitespace().rev();
    let token = match tokens.next() {
        Some("webauthn") => tokens.next(),
        t => t,
    };
    Ok(Some(match token.unwrap_or("") {
        "given-name" => First,
        "family-name" => Last,
        "name" => FullName,
        "nickname" => Nickname,
        "email" => Email,
        "tel" => Phone,
        "tel-country-code" => PhoneCode,
        "tel-national" => PhoneNational,
        "bday" => BirthDate,
        "bday-day" => BirthDay,
        "bday-month" => BirthMonth,
        "bday-year" => BirthYear,
        "street-address" | "address-line1" => Street,
        "postal-code" => PostalCode,
        "address-level2" => City,
        "country" | "country-name" => Country,
        "language" => Language,
        "organization-title" => Occupation,
        "organization" => Organization,
        "username" | "new-password" | "current-password" | "one-time-code" => return Err(()),
        "additional-name" | "honorific-prefix" | "honorific-suffix" | "address-line2"
        | "address-line3" | "address-level1" | "address-level3" | "address-level4" | "url"
        | "photo" | "impp" | "sex" => return Err(()),
        t if t.starts_with("cc-") || t.starts_with("transaction-") || t.starts_with("tel-") => {
            return Err(());
        }
        _ => return Ok(None),
    }))
}

/// What this input asks for, if the profile can answer.
pub fn classify(input: &Input) -> Option<Part> {
    let kind = input.r#type.to_ascii_lowercase();
    let text = match input.tag.as_str() {
        "select" => true,
        "textarea" => true,
        "input" => matches!(
            kind.as_str(),
            "" | "text" | "email" | "tel" | "date" | "number"
        ),
        _ => false,
    };
    if !text {
        return None;
    }
    let sources = [&input.label, &input.name, &input.id, &input.placeholder].map(|s| words(s));
    if has(&words(&input.group), SOMEONE_ELSE) || sources.iter().any(|t| has(t, SOMEONE_ELSE)) {
        return None;
    }
    let part = match from_autocomplete(&input.autocomplete) {
        Err(()) => return None,
        Ok(Some(p)) => p,
        Ok(None) => {
            if sources.iter().any(|t| has(t, LEFT_ALONE)) {
                return None;
            }
            let said = from_words(&sources[0]);
            // "Project name" is not a person's, even in `name="name"`.
            let found = said.or_else(|| {
                let other = sources[1..].iter().find_map(|t| from_words(t));
                other.filter(|p| *p != Part::Name || input.label.trim().is_empty())
            });
            match kind.as_str() {
                "email" => Part::Email,
                // Any keypad is typed `tel` (a postal code, an amount): the
                // phone only when nothing says otherwise.
                "tel" => match found {
                    Some(p) if p != Part::Name => p,
                    _ if sources.iter().all(|t| only_a_number(t)) => Part::Phone,
                    _ => return None,
                },
                _ => found?,
            }
        }
    };
    let fits = match (input.tag.as_str(), kind.as_str()) {
        ("textarea", _) => part == Part::Street,
        ("select", _) => matches!(
            part,
            Part::Country
                | Part::Language
                | Part::Pronouns
                | Part::PhoneCode
                | Part::BirthDay
                | Part::BirthMonth
                | Part::BirthYear
        ),
        (_, "date") => part == Part::BirthDate,
        (_, "email") => part == Part::Email,
        (_, "number") => matches!(
            part,
            Part::BirthDay | Part::BirthMonth | Part::BirthYear | Part::PostalCode
        ),
        _ => true,
    };
    fits.then_some(part)
}

/// "Your number", "06 12 34 56 78", or nothing.
fn only_a_number(t: &str) -> bool {
    t.split_whitespace().all(|w| {
        matches!(
            w,
            "number" | "numero" | "your" | "votre" | "contact" | "required" | "obligatoire"
        ) || w.chars().all(|c| c.is_ascii_digit())
    })
}

/// The inputs of the form of the page the profile fits best (the most
/// inputs recognized, the first one on a tie), with what each asks for.
pub fn best_form(inputs: &[Input]) -> Vec<(&Input, Part)> {
    let mut best: Vec<(&Input, Part)> = Vec::new();
    let mut seen = Vec::new();
    for form in inputs.iter().map(|i| i.form) {
        if seen.contains(&form) {
            continue;
        }
        seen.push(form);
        let found: Vec<(&Input, Part)> = inputs
            .iter()
            .filter(|i| i.form == form)
            .filter_map(|i| classify(i).map(|p| (i, p)))
            .collect();
        let found = first_person(found);
        if found.len() > best.len() {
            best = found;
        }
    }
    let any = |p: Part| best.iter().any(|(_, x)| *x == p);
    let (first, last) = (any(Part::First), any(Part::Last));
    // "Phone (with country code)" alone wants the whole number.
    let number = any(Part::Phone) || any(Part::PhoneNational);
    let only_code = |i: &Input| {
        number || i.tag == "select" || (1..=5).contains(&i.max) || !i.autocomplete.is_empty()
    };
    let code = best
        .iter()
        .any(|(i, p)| *p == Part::PhoneCode && only_code(i));
    best.retain_mut(|(i, p)| {
        match p {
            Part::PhoneCode if !only_code(i) => *p = Part::Phone,
            Part::Name if first && last => return false,
            Part::Name if first => *p = Part::Last,
            Part::Name => *p = Part::FullName,
            Part::Phone if code => *p = Part::PhoneNational,
            _ => {}
        }
        true
    });
    // A country or a language alone is the site's own switch.
    if best
        .iter()
        .all(|(_, p)| matches!(p, Part::Country | Part::Language))
    {
        best.clear();
    }
    best
}

/// A form that asks for a second person (another passenger) or a second
/// address: only the first is the user.
fn first_person(found: Vec<(&Input, Part)>) -> Vec<(&Input, Part)> {
    use Part::*;
    let mut kept: Vec<(&Input, Part)> = Vec::new();
    for (input, part) in found {
        let again = kept.iter().any(|(_, p)| *p == part);
        match part {
            First | Last | FullName | Name if again => break,
            // Typed twice to confirm.
            Email | Phone | PhoneNational | PhoneCode => {}
            _ if again => continue,
            _ => {}
        }
        kept.push((input, part));
    }
    kept
}

/// `+33612345678` in two: the country code, then the number.
fn split_phone(phone: &str) -> Option<(&str, &str)> {
    let digits = phone.strip_prefix('+')?;
    let two = digits.get(..2)?;
    let len = match two {
        _ if digits.starts_with(['1', '7']) => 1,
        "20" | "27" | "28" | "30" | "31" | "32" | "33" | "34" | "36" | "39" | "40" | "41"
        | "43" | "44" | "45" | "46" | "47" | "48" | "49" | "51" | "52" | "53" | "54" | "55"
        | "56" | "57" | "58" | "60" | "61" | "62" | "63" | "64" | "65" | "66" | "81" | "82"
        | "84" | "86" | "90" | "91" | "92" | "93" | "94" | "95" | "98" => 2,
        _ => 3,
    };
    Some((digits.get(..len)?, digits.get(len..)?))
}

/// The number as one dials it inside its country: `0612345678`.
fn national(phone: &str) -> Option<String> {
    let (code, number) = split_phone(phone)?;
    let trunk = matches!(
        code,
        "20" | "27"
            | "31"
            | "32"
            | "33"
            | "40"
            | "41"
            | "43"
            | "44"
            | "46"
            | "49"
            | "60"
            | "61"
            | "62"
            | "63"
            | "64"
            | "66"
            | "81"
            | "82"
            | "84"
            | "90"
            | "91"
            | "92"
            | "93"
            | "94"
            | "98"
            | "212"
            | "213"
            | "233"
            | "234"
            | "254"
            | "353"
            | "358"
            | "380"
            | "381"
            | "385"
            | "386"
            | "961"
            | "962"
            | "966"
            | "971"
            | "972"
    );
    Some(if trunk {
        format!("0{number}")
    } else {
        number.to_owned()
    })
}

const MONTHS: [[&str; 2]; 12] = [
    ["January", "Janvier"],
    ["February", "Février"],
    ["March", "Mars"],
    ["April", "Avril"],
    ["May", "Mai"],
    ["June", "Juin"],
    ["July", "Juillet"],
    ["August", "Août"],
    ["September", "Septembre"],
    ["October", "Octobre"],
    ["November", "Novembre"],
    ["December", "Décembre"],
];

/// The date as a text input wants it, when it says how (`dd/mm/yyyy`, or
/// the usage of the page's language). None: better leave it to the user.
fn written_date(input: &Input, lang: &str, date: &str) -> Option<String> {
    if input.r#type.eq_ignore_ascii_case("date") {
        return Some(date.to_owned());
    }
    let (y, m, d) = (date.get(..4)?, date.get(5..7)?, date.get(8..)?);
    let hint = format!("{} {}", input.placeholder, input.label).to_lowercase();
    if ["jjmmaaaa", "ddmmyyyy"].iter().any(|w| hint.contains(w)) {
        return Some(format!("{d}{m}{y}"));
    }
    // Whole words: "address" has "dd" in it.
    let at = |any: &[&str]| {
        any.iter()
            .flat_map(|w| hint.match_indices(w))
            .filter(|(p, w)| {
                !hint[..*p].ends_with(char::is_alphanumeric)
                    && !hint[p + w.len()..].starts_with(char::is_alphanumeric)
            })
            .map(|(p, _)| p)
            .min()
    };
    let year = at(&["yyyy", "aaaa", "jjjj"]);
    let month = at(&["mm"]);
    let day = at(&["dd", "jj", "tt"]);
    let sep = ['/', '-', '.']
        .into_iter()
        .find(|s| {
            year.or(month)
                .is_some_and(|p| hint[p..].contains(*s) || hint[..p].ends_with(*s))
        })
        .unwrap_or('/');
    let s = sep.to_string();
    if let (Some(yp), Some(mp), Some(dp)) = (year, month, day) {
        return Some(if yp < mp {
            [y, m, d].join(&s)
        } else if mp < dp {
            [m, d, y].join(&s)
        } else {
            [d, m, y].join(&s)
        });
    }
    let lang = lang.to_ascii_lowercase();
    if lang == "en-gb" || matches!(lang.get(..2), Some("fr" | "es" | "it" | "pt")) {
        return Some([d, m, y].join("/"));
    }
    None
}

/// What goes in an input: the profile fields it uses, and the ways to write
/// the value, the best first (a `<select>` takes the first it offers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub fields: Vec<Field>,
    pub values: Vec<String>,
}

/// The fields a part needs.
pub fn fields_of(part: Part) -> &'static [Field] {
    use Field as F;
    match part {
        Part::First => &[F::FirstName],
        Part::Last => &[F::LastName],
        Part::FullName | Part::Name => &[F::FirstName, F::LastName],
        Part::Nickname => &[F::Nickname],
        Part::Pronouns => &[F::Pronouns],
        Part::Email => &[F::Email],
        Part::Phone | Part::PhoneCode | Part::PhoneNational => &[F::Phone],
        Part::BirthDate | Part::BirthDay | Part::BirthMonth | Part::BirthYear => &[F::BirthDate],
        Part::Street => &[F::Street],
        Part::PostalCode => &[F::PostalCode],
        Part::City => &[F::City],
        Part::Country => &[F::Country],
        Part::Language => &[F::Language],
        Part::Occupation => &[F::Occupation],
        Part::Organization => &[F::Organization],
    }
}

/// How to write `part` in `input`. `value`: a field of the profile, None
/// when it is empty or kept out of forms. `whole_address`: nothing else in
/// the form asks for the postal code or the city.
pub fn write(
    input: &Input,
    part: Part,
    lang: &str,
    whole_address: bool,
    value: &dyn Fn(Field) -> Option<String>,
) -> Option<Written> {
    let mut fields = fields_of(part).to_vec();
    let get = |f: Field| value(f);
    let values = match part {
        Part::FullName | Part::Name => {
            vec![format!(
                "{} {}",
                get(Field::FirstName)?,
                get(Field::LastName)?
            )]
        }
        Part::Phone => {
            let phone = get(Field::Phone)?;
            // Too short for the international form: the national one.
            if input.max > 0 && phone.len() > input.max as usize {
                vec![national(&phone)?]
            } else {
                vec![phone]
            }
        }
        Part::PhoneNational => vec![national(&get(Field::Phone)?)?],
        Part::PhoneCode => {
            let phone = get(Field::Phone)?;
            let code = split_phone(&phone)?.0;
            vec![format!("+{code}"), code.to_owned(), format!("00{code}")]
        }
        Part::BirthDate => vec![written_date(input, lang, &get(Field::BirthDate)?)?],
        Part::BirthYear => vec![get(Field::BirthDate)?.get(..4)?.to_owned()],
        Part::BirthDay => {
            let day = get(Field::BirthDate)?.get(8..)?.to_owned();
            let short = day.trim_start_matches('0').to_owned();
            vec![day, short]
        }
        Part::BirthMonth => {
            let month = get(Field::BirthDate)?.get(5..7)?.to_owned();
            let n: usize = month.parse().ok()?;
            let names = MONTHS.get(n.checked_sub(1)?)?;
            let short = n.to_string();
            // In a list by names, its values are often counted from 0: the
            // names go first.
            let mut all: Vec<String> = Vec::new();
            if input.tag == "select" {
                all.extend(names.iter().map(|m| (*m).to_owned()));
                for name in names {
                    for len in [3, 4] {
                        let short: String = name.chars().take(len).collect();
                        // June or July, in French.
                        if short != "Jui" {
                            all.extend([format!("{short}."), short]);
                        }
                    }
                }
            }
            all.extend([month, short]);
            all
        }
        Part::Street => {
            let street = get(Field::Street)?;
            match (whole_address, get(Field::PostalCode), get(Field::City)) {
                (true, Some(code), Some(city)) => {
                    fields.extend([Field::PostalCode, Field::City]);
                    let sep = if input.tag == "textarea" { "\n" } else { ", " };
                    vec![format!("{street}{sep}{code} {city}")]
                }
                _ => vec![street],
            }
        }
        _ => vec![get(fields[0])?],
    };
    // Cut, a value would be wrong.
    let values: Vec<String> = values
        .into_iter()
        .filter(|v| input.max == 0 || v.chars().count() <= input.max as usize)
        .collect();
    (!values.is_empty()).then_some(Written { fields, values })
}

/// The arguments of `web_form_offer`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OfferArgs {
    /// The page, as the request gives it: "page:p3".
    pub page: String,
}

pub(crate) struct WebFormOffer;

impl Tool for WebFormOffer {
    fn name(&self) -> &'static str {
        OFFER_TOOL
    }
    fn description(&self) -> &'static str {
        "Shows the user, under your reply, what their profile (name, email, phone, address…) can fill in the form of a Web page they have open, with a button to fill it. Call it when they ask you to fill or complete a form on the page they opened you over. You neither see the values nor fill anything yourself: the user checks the list and fills, and sends the form themselves. Say that the list is ready, never that the form is filled."
    }
    fn input_schema(&self) -> Value {
        schema_of::<OfferArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Read
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("pages", &["read"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let _: OfferArgs = parse(args)?;
        Ok(vec![
            Capability::new("pages", "form", "read").expect("valid capability"),
        ])
    }
    fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let _: OfferArgs = parse(args)?;
        Ok(ToolRun {
            output: String::new(),
            labels: Labels::default(),
            undo: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(label: &str, name: &str) -> Input {
        Input {
            tag: "input".into(),
            r#type: "text".into(),
            label: label.into(),
            name: name.into(),
            ..Input::default()
        }
    }

    fn profile(f: Field) -> Option<String> {
        Some(
            match f {
                Field::FirstName => "Ada",
                Field::LastName => "Martin",
                Field::Phone => "+33612345678",
                Field::BirthDate => "1998-04-03",
                Field::Street => "12 rue des Lilas",
                Field::PostalCode => "69003",
                Field::City => "Lyon",
                Field::Country => "FR",
                _ => return None,
            }
            .to_owned(),
        )
    }

    #[test]
    fn inputs_are_recognized_in_english_and_french() {
        use Part::*;
        for (label, name, want) in [
            ("First name *", "", Some(First)),
            ("", "firstName", Some(First)),
            ("Prénom", "x1", Some(First)),
            ("Nom de famille", "", Some(Last)),
            ("Nom", "", Some(Name)),
            ("Your name", "", Some(Name)),
            ("Nom et prénom", "", Some(FullName)),
            ("First and last name", "", Some(FullName)),
            ("Adresse e-mail", "", Some(Email)),
            ("Email address", "", Some(Email)),
            ("Téléphone portable", "", Some(Phone)),
            ("", "billing_postcode", Some(PostalCode)),
            ("Code postal", "", Some(PostalCode)),
            ("Ville", "", Some(City)),
            ("Address line 1", "", Some(Street)),
            ("Address line 2", "", None),
            ("Complément d'adresse", "", None),
            ("Date de naissance", "", Some(BirthDate)),
            ("", "dob_month", Some(BirthMonth)),
            ("Company name", "", Some(Organization)),
            ("Lieu de naissance", "", None),
            ("Emergency contact name", "", None),
            ("Recipient's first name", "", None),
            ("Password", "", None),
            ("Search by city", "", None),
            ("Card holder name", "", None),
            ("Username", "", None),
            ("Project name", "", None),
            ("Message", "", None),
            ("Country code", "", None),
            ("Date de naissance (jj/mm/aaaa)", "", Some(BirthDate)),
            ("Date of birth (MM/DD/YYYY)", "", Some(BirthDate)),
            ("Project name", "name", None),
            ("Nom du projet", "name", None),
            ("", "name", Some(Name)),
            ("Numéro de rue", "", None),
            ("Numéro et rue", "", Some(Street)),
            ("Web address", "", None),
            ("Personne à prévenir", "name", None),
        ] {
            assert_eq!(classify(&input(label, name)), want, "{label:?} {name:?}");
        }
    }

    #[test]
    fn autocomplete_and_type_come_first() {
        let with = |auto: &str, kind: &str, label: &str| {
            classify(&Input {
                autocomplete: auto.into(),
                r#type: kind.into(),
                ..input(label, "")
            })
        };
        assert_eq!(
            with("section-a shipping given-name", "text", "X"),
            Some(Part::First)
        );
        assert_eq!(with("address-line2", "text", "Address"), None);
        assert_eq!(with("cc-name", "text", "Name"), None);
        assert_eq!(with("username", "email", "Email"), None);
        assert_eq!(with("off", "text", "City"), Some(Part::City));
        assert_eq!(with("", "tel", "Your number"), Some(Part::Phone));
        assert_eq!(with("", "tel", "Code postal"), Some(Part::PostalCode));
        for label in ["Code", "Enter the 6-digit code", "Numéro client", "Montant"] {
            assert_eq!(with("", "tel", label), None, "{label}");
        }
        assert_eq!(with("email", "email", "Recipient's email"), None);
        assert_eq!(with("fax tel", "tel", ""), None);
        let mut grouped = input("Name", "");
        grouped.group = "Contact d'urgence".into();
        assert_eq!(classify(&grouped), None);
        for kind in ["password", "hidden", "checkbox", "file", "search"] {
            assert_eq!(with("email", kind, "Email"), None, "{kind}");
        }
    }

    #[test]
    fn the_form_with_the_most_matches_is_chosen() {
        let mut all = vec![input("Email", ""), input("Prénom", ""), input("Nom", "")];
        all[1].form = 1;
        all[2].form = 1;
        let best = best_form(&all);
        let parts: Vec<Part> = best.iter().map(|(_, p)| *p).collect();
        // Next to a first name, "Nom" is the last name.
        assert_eq!(parts, [Part::First, Part::Last]);
        assert_eq!(best_form(&[input("Nom", "")])[0].1, Part::FullName);
        // A second passenger is not the user.
        let two = [
            "First name",
            "Last name",
            "Email",
            "First name",
            "Last name",
            "Phone",
        ];
        let two = two.map(|l| input(l, ""));
        assert_eq!(best_form(&two).len(), 3);
        let phone = [input("Phone (with country code)", ""), input("City", "")];
        assert_eq!(best_form(&phone)[0].1, Part::Phone);
        let mut code = phone.to_vec();
        code[0].max = 4;
        code.push(input("Phone number", ""));
        assert_eq!(best_form(&code)[0].1, Part::PhoneCode);
        assert_eq!(best_form(&code)[2].1, Part::PhoneNational);
        // The site's own country switch.
        let mut country = input("Country", "");
        country.tag = "select".into();
        assert!(best_form(&[country]).is_empty());
    }

    #[test]
    fn values_are_written_as_the_input_wants_them() {
        let one = |i: &Input, p: Part, whole: bool| {
            write(i, p, "", whole, &profile).map(|w| w.values[0].clone())
        };
        let mut phone = input("Phone", "");
        assert_eq!(one(&phone, Part::Phone, false).unwrap(), "+33612345678");
        phone.max = 10;
        assert_eq!(one(&phone, Part::Phone, false).unwrap(), "0612345678");
        assert_eq!(one(&input("", ""), Part::PhoneCode, false).unwrap(), "+33");
        assert_eq!(split_phone("+14155550123"), Some(("1", "4155550123")));
        assert_eq!(split_phone("+351912345678"), Some(("351", "912345678")));

        let street = input("Address", "");
        assert_eq!(
            one(&street, Part::Street, false).unwrap(),
            "12 rue des Lilas"
        );
        let whole = write(&street, Part::Street, "", true, &profile).unwrap();
        assert_eq!(whole.values, ["12 rue des Lilas, 69003 Lyon"]);
        assert_eq!(whole.fields.len(), 3);

        let date = |hint: &str, lang: &str| {
            let i = Input {
                placeholder: hint.into(),
                ..input("Date of birth", "")
            };
            write(&i, Part::BirthDate, lang, false, &profile).map(|w| w.values[0].clone())
        };
        assert_eq!(date("DD/MM/YYYY", "en").unwrap(), "03/04/1998");
        assert_eq!(date("mm-dd-yyyy", "").unwrap(), "04-03-1998");
        assert_eq!(date("jj/mm/aaaa", "").unwrap(), "03/04/1998");
        assert_eq!(date("yyyy-mm-dd", "").unwrap(), "1998-04-03");
        assert_eq!(date("", "fr-FR").unwrap(), "03/04/1998");
        assert_eq!(date("", "en"), None, "day or month first? unknown");

        let mut month = input("", "");
        month.tag = "select".into();
        let m = write(&month, Part::BirthMonth, "", false, &profile).unwrap();
        assert_eq!(m.values[..2], ["April", "Avril"]);
        assert!(m.values.contains(&"Avr.".to_owned()));
        assert!(m.values.ends_with(&["04".to_owned(), "4".to_owned()]));
        // Empty in the profile, or too long for the input: nothing.
        assert_eq!(one(&input("", ""), Part::Email, false), None);
        let mut short = input("", "");
        short.max = 3;
        assert_eq!(one(&short, Part::City, false), None);
    }
}
