//! The user's profile: what Hubio, the OS and the allowed apps know about
//! the user in typed fields, each empty until someone fills it. It belongs to
//! Hubio's memory (same database, same settings, `memory.rs` of
//! `hubio-core`), but where a memory is a sentence, a field has a name and a
//! format that code can rely on: the Home says "Hello, Maxence", an app reads
//! the email it was allowed to read. See docs/profil.md.
//!
//! This module holds the list of fields, their formats, and the two tools of
//! Hubio, `profile_set` and `profile_read`; the core runs them.

use hubio_manifest::Capability;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::{Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of};

pub const SET_TOOL: &str = "profile_set";
pub const READ_TOOL: &str = "profile_read";
/// The tool an app calls (`hubio://api/profile_get`), not an agent.
pub const APP_TOOL: &str = "profile_get";

pub const TOOLS: &[&str] = &[SET_TOOL, READ_TOOL];

/// The longest value of a field, in characters.
pub const MAX_VALUE: usize = 200;

/// How a field is written, checked by [`Field::normalize`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// One line of text.
    Text,
    /// `name@domain.tld`.
    Email,
    /// International, digits only: `+33612345678`.
    Phone,
    /// `YYYY-MM-DD`.
    Date,
    /// ISO 3166-1, two capital letters: `FR`.
    Country,
    /// BCP 47: `fr`, `en-GB`.
    Language,
}

/// What Hubio gets of a field, chosen by the user for each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Given to Hubio at the start of each request.
    Always,
    /// Hubio knows it is filled, and reads it when a request needs it.
    WhenNeeded,
    /// Hubio neither reads nor changes it.
    Never,
}

macro_rules! fields {
    ($($variant:ident $id:literal $label:literal $format:ident $access:ident $help:literal;)*) => {
        /// A field of the profile.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum Field {
            $(#[serde(rename = $id)] $variant,)*
        }

        impl Field {
            /// Every field, in the order they are shown.
            pub const ALL: &'static [Field] = &[$(Field::$variant),*];

            /// Its identifier, stable: apps and rights name it.
            pub fn id(self) -> &'static str {
                match self { $(Field::$variant => $id,)* }
            }
            pub fn label(self) -> &'static str {
                match self { $(Field::$variant => $label,)* }
            }
            pub fn format(self) -> Format {
                match self { $(Field::$variant => Format::$format,)* }
            }
            /// What Hubio gets of it until the user chooses otherwise: how
            /// to reach the user, where they live and when they were born
            /// only leave when a request needs them.
            pub fn default_access(self) -> Access {
                match self { $(Field::$variant => Access::$access,)* }
            }
            /// An example or what it is for, shown in the empty field.
            pub fn help(self) -> &'static str {
                match self { $(Field::$variant => $help,)* }
            }
        }
    };
}

fields! {
    FirstName "first_name" "First name" Text Always "Maxence";
    LastName "last_name" "Last name" Text Always "Martin";
    Nickname "nickname" "Preferred name" Text Always "What Hubio calls you, if not your first name";
    Pronouns "pronouns" "Pronouns" Text Always "they/them";
    BirthDate "birth_date" "Date of birth" Date WhenNeeded "YYYY-MM-DD";
    Email "email" "Email" Email WhenNeeded "name@example.com";
    Phone "phone" "Phone" Phone WhenNeeded "+33 6 12 34 56 78";
    Street "street" "Street address" Text WhenNeeded "12 rue des Lilas";
    PostalCode "postal_code" "Postal code" Text WhenNeeded "69003";
    City "city" "City" Text Always "Lyon";
    Country "country" "Country" Country Always "FR";
    Language "language" "Language" Language Always "fr: what Hubio writes your briefs in";
    Occupation "occupation" "Occupation" Text Always "Student, engineer, nurse…";
    Organization "organization" "School or company" Text Always "Where you study or work";
}

/// ISO 3166-1 alpha-2, the assigned codes.
pub const COUNTRIES: &str = "AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH BI BJ BL BM BN BO BQ BR BS BT BV BW BY BZ CA CC CD CF CG CH CI CK CL CM CN CO CR CU CV CW CX CY CZ DE DJ DK DM DO DZ EC EE EG EH ER ES ET FI FJ FK FM FO FR GA GB GD GE GF GG GH GI GL GM GN GP GQ GR GS GT GU GW GY HK HM HN HR HT HU ID IE IL IM IN IO IQ IR IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MF MG MH MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NF NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PM PN PR PS PT PW PY QA RE RO RS RU RW SA SB SC SD SE SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TC TD TF TG TH TJ TK TL TM TN TO TR TT TV TW TZ UA UG UM US UY UZ VA VC VE VG VI VN VU WF WS YE YT ZA ZM ZW";

fn is_leap(y: u32) -> bool {
    y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400))
}

fn check_date(v: &str) -> Option<()> {
    let b = v.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let number = |s: &str| {
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse::<u32>().ok())
            .flatten()
    };
    let (y, m, d) = (
        number(v.get(..4)?)?,
        number(v.get(5..7)?)?,
        number(v.get(8..)?)?,
    );
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        2 => 28,
        _ => return None,
    };
    (y >= 1900 && (1..=days).contains(&d)).then_some(())
}

fn normalize_language(v: &str) -> Option<String> {
    let mut out = Vec::new();
    for (i, part) in v.split(['-', '_']).enumerate() {
        let alpha = part.bytes().all(|b| b.is_ascii_alphabetic());
        let ok = if i == 0 {
            alpha && (2..=3).contains(&part.len())
        } else {
            (2..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric())
        };
        if !ok {
            return None;
        }
        out.push(if i > 0 && part.len() == 2 && alpha {
            part.to_ascii_uppercase()
        } else if i > 0 && part.len() == 4 && alpha {
            // A script: Latn, Hant.
            let (first, rest) = part.split_at(1);
            first.to_ascii_uppercase() + &rest.to_ascii_lowercase()
        } else {
            part.to_ascii_lowercase()
        });
    }
    Some(out.join("-"))
}

impl Field {
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|f| f.id() == id)
    }

    /// The right an app declares to read this field: `profile:<field>:read`.
    pub fn app_right(self) -> Capability {
        Capability::new("profile", self.id(), "read").expect("valid capability")
    }

    /// The value as the profile keeps it, or why it doesn't fit the field.
    pub fn normalize(self, raw: &str) -> Result<String, String> {
        let v = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        let label = self.label();
        if v.is_empty() {
            return Err(format!("{label} is empty"));
        }
        if v.chars().count() > MAX_VALUE || v.chars().any(char::is_control) {
            return Err(format!("{label}: one line, {MAX_VALUE} characters at most"));
        }
        match self.format() {
            Format::Text => Ok(v),
            Format::Email => {
                let ok = v.split_once('@').is_some_and(|(name, domain)| {
                    !name.is_empty()
                        && !domain.contains('@')
                        && domain.contains('.')
                        && domain.split('.').all(|p| !p.is_empty())
                }) && !v.contains([' ', ',', ';', '<', '>']);
                ok.then_some(v)
                    .ok_or_else(|| format!("{label}: an address like name@example.com"))
            }
            Format::Phone => {
                let digits: String = v
                    .chars()
                    .filter(|c| !matches!(c, ' ' | '\u{a0}' | '-' | '.' | '(' | ')' | '/'))
                    .collect();
                // The two ways to write the international prefix.
                let digits = match digits.strip_prefix("00") {
                    Some(rest) => format!("+{rest}"),
                    None => digits,
                };
                let ok = digits.strip_prefix('+').is_some_and(|n| {
                    (7..=15).contains(&n.len())
                        && !n.starts_with('0')
                        && n.bytes().all(|b| b.is_ascii_digit())
                });
                ok.then_some(digits).ok_or_else(|| {
                    format!("{label}: a number with its country code, like +33 6 12 34 56 78")
                })
            }
            Format::Date => check_date(&v)
                .map(|()| v)
                .ok_or_else(|| format!("{label}: a date like 1998-04-23 (year, month, day)")),
            Format::Country => {
                let code = v.to_ascii_uppercase();
                COUNTRIES
                    .split(' ')
                    .any(|c| c == code)
                    .then_some(code)
                    .ok_or_else(|| {
                        format!("{label}: a two-letter country code (ISO 3166), like FR or GB")
                    })
            }
            Format::Language => normalize_language(&v)
                .ok_or_else(|| format!("{label}: a language code, like fr or en-GB")),
        }
    }
}

/// The fields as a plain `enum`: some models (Gemini) don't see the ones
/// derived as `$ref` and `oneOf`.
fn field_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let ids: Vec<&str> = Field::ALL.iter().map(|f| f.id()).collect();
    schemars::json_schema!({
        "type": "string",
        "enum": ids,
        "description": "The field. phone: with its country code (+33612345678). birth_date: YYYY-MM-DD. country: ISO code (FR). language: language code (fr, en-GB). nickname: what the user wants to be called, when it isn't their first name."
    })
}

fn fields_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let item = field_schema(g);
    schemars::json_schema!({
        "type": "array",
        "items": item,
        "description": "The fields the request needs, and only those."
    })
}

/// Keeps "`value` left out" (an error) apart from "`value: null`" (empty
/// the field).
fn given<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}

/// The arguments of `profile_set`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetArgs {
    #[schemars(schema_with = "field_schema")]
    pub field: Field,
    /// Its new value, or null to empty the field when the user asks for it.
    #[serde(deserialize_with = "given")]
    pub value: Option<String>,
}

impl SetArgs {
    /// `value` comes out as the profile keeps it.
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let mut a: SetArgs = parse(args)?;
        if let Some(v) = &a.value {
            a.value = Some(a.field.normalize(v).map_err(ToolError::Invalid)?);
        }
        Ok(a)
    }
}

/// The arguments of `profile_read`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadArgs {
    #[schemars(schema_with = "fields_schema")]
    pub fields: Vec<Field>,
}

impl ReadArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let a: ReadArgs = parse(args)?;
        if a.fields.is_empty() {
            return Err(ToolError::Invalid("fields: name at least one".into()));
        }
        Ok(a)
    }
}

/// The profile is part of Hubio's memory: `memory:profile:<action>`, covered
/// by its `memory:*:…` rights and by the setting "Ask me each time".
pub fn capability(action: &str) -> Capability {
    Capability::new("memory", "profile", action).expect("valid capability")
}

macro_rules! profile_tool {
    ($ty:ident, $name:expr, $action:literal, $effect:expr, $args:ty, $desc:literal) => {
        pub(crate) struct $ty;

        impl Tool for $ty {
            fn name(&self) -> &'static str {
                $name
            }
            fn description(&self) -> &'static str {
                $desc
            }
            fn input_schema(&self) -> Value {
                schema_of::<$args>()
            }
            fn effect(&self) -> ToolEffect {
                $effect
            }
            fn needs(&self) -> (&'static str, &'static [&'static str]) {
                ("memory", &[$action])
            }
            fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
                <$args>::parse(args)?;
                Ok(vec![capability($action)])
            }
            fn run(&self, _ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
                <$args>::parse(args)?;
                Ok(ToolRun {
                    output: String::new(),
                    labels: Labels::default(),
                    undo: None,
                })
            }
        }
    };
}

profile_tool!(
    ProfileSet,
    SET_TOOL,
    "write",
    ToolEffect::Write,
    SetArgs,
    "Fills or corrects one field of the user's profile (name, phone, email, address, language…), which the OS and the apps the user allowed rely on: call it when the user tells you one of these about themselves, once per field, instead of memory_save. Only what the user said about themselves: never a guess, nor someone else's details. The user sees it in Settings › Profile and can undo it. Say it is saved only after this tool succeeded."
);
profile_tool!(
    ProfileRead,
    READ_TOOL,
    "read",
    ToolEffect::Read,
    ReadArgs,
    "Reads fields of the user's profile that were not given to you at the start (phone, email, address, date of birth…), when the request needs them: ask only for those. A null value is an empty field: ask the user, then fill it with profile_set."
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_are_checked_and_normalized() {
        let ok = |f: Field, raw: &str, want: &str| assert_eq!(f.normalize(raw).unwrap(), want);
        ok(Field::FirstName, "  Jean \n Paul ", "Jean Paul");
        ok(Field::Phone, "+33 6 12.34-56 78", "+33612345678");
        ok(Field::Phone, "0033612345678", "+33612345678");
        ok(Field::Email, "a.b@example.co.uk", "a.b@example.co.uk");
        ok(Field::BirthDate, "2000-02-29", "2000-02-29");
        ok(Field::Country, "fr", "FR");
        ok(Field::Language, "EN_gb", "en-GB");
        ok(Field::Language, "zh-hant-tw", "zh-Hant-TW");
        for (f, raw) in [
            (Field::FirstName, " "),
            (Field::Phone, "06 12 34 56 78"),
            (Field::Phone, "+33 call me"),
            (Field::Email, "maxence"),
            (Field::Email, "a@b"),
            (Field::Email, "a@b@c.fr"),
            (Field::BirthDate, "1999-02-29"),
            (Field::BirthDate, "23/04/1998"),
            (Field::BirthDate, "+199-04-23"),
            (Field::BirthDate, "1é9-04-23"),
            (Field::Country, "France"),
            (Field::Country, "XX"),
            (Field::Language, "French"),
        ] {
            assert!(f.normalize(raw).is_err(), "{f:?} {raw}");
        }
        assert!(Field::City.normalize(&"x".repeat(MAX_VALUE + 1)).is_err());
    }

    #[test]
    fn arguments() {
        let a = SetArgs::parse(&json!({"field": "country", "value": "fr"})).unwrap();
        assert_eq!(a.value.as_deref(), Some("FR"));
        let a = SetArgs::parse(&json!({"field": "phone", "value": null})).unwrap();
        assert_eq!(a.value, None);
        assert!(SetArgs::parse(&json!({"field": "phone"})).is_err());
        assert!(SetArgs::parse(&json!({"field": "shoe_size", "value": "42"})).is_err());
        assert!(ReadArgs::parse(&json!({"fields": []})).is_err());
        assert_eq!(
            ProfileSet
                .required(&json!({"field": "city", "value": "Lyon"}))
                .unwrap()[0]
                .to_string(),
            "memory:profile:write"
        );
        // A plain enum in the schema, for every model.
        let schema = ProfileSet.input_schema().to_string();
        assert!(schema.contains("\"enum\":[\"first_name\""), "{schema}");
    }

    #[test]
    fn fields_have_distinct_ids() {
        for f in Field::ALL {
            assert_eq!(Field::from_id(f.id()), Some(*f));
            assert_eq!(serde_json::to_value(f).unwrap(), json!(f.id()));
        }
    }
}
