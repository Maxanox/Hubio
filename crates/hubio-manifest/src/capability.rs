use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Un droit, écrit `type:portée:action`.
///
/// - `type` : famille de ressource (`fs`, `net`, `task`, `ui`…), en minuscules ;
/// - `portée` : sur quoi le droit porte (un chemin, un hôte, `*`). Elle peut
///   contenir des `:` (par exemple `net:https://example.org:443:fetch`) : on coupe
///   au premier et au dernier `:`. Une portée ne contient jamais de segment
///   `..` : sans cela `fs:~/Downloads` couvrirait `fs:~/Downloads/../.ssh` ;
/// - `action` : ce qui est permis (`read`, `write`, `delete`, `delegate`…), ou `*`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Capability {
    kind: String,
    scope: String,
    action: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CapabilityError {
    #[error("capability « {0} » : il faut la forme type:portée:action")]
    Shape(String),
    #[error(
        "capability « {0} » : le type et l'action ne prennent que [a-z0-9-] (ou * pour l'action)"
    )]
    Charset(String),
    #[error("capability « {0} » : la portée est vide")]
    EmptyScope(String),
    #[error("capability « {0} » : la portée ne doit pas contenir de segment « .. »")]
    ParentSegment(String),
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Capability {
    pub fn new(kind: &str, scope: &str, action: &str) -> Result<Self, CapabilityError> {
        format!("{kind}:{scope}:{action}").parse()
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn action(&self) -> &str {
        &self.action
    }

    /// Vrai si `self` (un droit accordé ou déclaré) couvre `requested`.
    ///
    /// Le type doit être identique. L'action doit être identique, ou `*`.
    /// La portée `*` couvre tout ; sinon la portée demandée doit être égale, ou
    /// se trouver sous la portée accordée en coupant sur `/`
    /// (`~/Downloads` couvre `~/Downloads/a.pdf`, pas `~/DownloadsX`).
    pub fn covers(&self, requested: &Capability) -> bool {
        if self.kind != requested.kind {
            return false;
        }
        if self.action != "*" && self.action != requested.action {
            return false;
        }
        scope_covers(&self.scope, &requested.scope)
    }
}

fn scope_covers(granted: &str, requested: &str) -> bool {
    if granted == "*" || granted == requested {
        return true;
    }
    let base = granted.trim_end_matches('/');
    requested
        .strip_prefix(base)
        .is_some_and(|rest| rest.starts_with('/'))
}

impl FromStr for Capability {
    type Err = CapabilityError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (kind, rest) = s
            .split_once(':')
            .ok_or_else(|| CapabilityError::Shape(s.to_owned()))?;
        let (scope, action) = rest
            .rsplit_once(':')
            .ok_or_else(|| CapabilityError::Shape(s.to_owned()))?;
        if !is_ident(kind) || !(action == "*" || is_ident(action)) {
            return Err(CapabilityError::Charset(s.to_owned()));
        }
        if scope.is_empty() {
            return Err(CapabilityError::EmptyScope(s.to_owned()));
        }
        // On coupe aussi sur « \\ » : un chemin Windows ou une URL mal formée
        // ne doit pas faire passer « .. » par un autre séparateur.
        if scope.split(['/', '\\']).any(|segment| segment == "..") {
            return Err(CapabilityError::ParentSegment(s.to_owned()));
        }
        Ok(Self {
            kind: kind.to_owned(),
            scope: scope.to_owned(),
            action: action.to_owned(),
        })
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.kind, self.scope, self.action)
    }
}

impl Serialize for Capability {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Capability {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap(s: &str) -> Capability {
        s.parse().unwrap()
    }

    #[test]
    fn parse_simple() {
        let c = cap("fs:~/Downloads:read");
        assert_eq!(
            (c.kind(), c.scope(), c.action()),
            ("fs", "~/Downloads", "read")
        );
        assert_eq!(c.to_string(), "fs:~/Downloads:read");
    }

    #[test]
    fn scope_may_contain_colons() {
        let c = cap("net:https://example.org:443:fetch");
        assert_eq!(c.scope(), "https://example.org:443");
        assert_eq!(c.action(), "fetch");
    }

    #[test]
    fn rejects_bad_shapes() {
        assert!(matches!(
            "fs:read".parse::<Capability>(),
            Err(CapabilityError::Shape(_)) | Err(CapabilityError::EmptyScope(_))
        ));
        assert!(matches!(
            "fs".parse::<Capability>(),
            Err(CapabilityError::Shape(_))
        ));
        assert!(matches!(
            "FS:x:read".parse::<Capability>(),
            Err(CapabilityError::Charset(_))
        ));
        assert!(matches!(
            "fs::read".parse::<Capability>(),
            Err(CapabilityError::EmptyScope(_))
        ));
    }

    #[test]
    fn covers_paths_on_segment_boundaries() {
        let granted = cap("fs:~/Downloads:read");
        assert!(granted.covers(&cap("fs:~/Downloads:read")));
        assert!(granted.covers(&cap("fs:~/Downloads/a.pdf:read")));
        assert!(!granted.covers(&cap("fs:~/DownloadsX/a.pdf:read")));
        assert!(!granted.covers(&cap("fs:~/Downloads/a.pdf:write")));
        assert!(!granted.covers(&cap("net:~/Downloads:read")));
    }

    #[test]
    fn rejects_parent_segments() {
        for bad in [
            "fs:~/Downloads/../x:read",
            "fs:..:read",
            "fs:~/Downloads/..:read",
            "fs:../etc:read",
            "fs:~/a\\..\\b:read",
        ] {
            assert!(
                matches!(
                    bad.parse::<Capability>(),
                    Err(CapabilityError::ParentSegment(_))
                ),
                "{bad}"
            );
        }
        // Un nom qui contient des points reste valide.
        assert!("fs:~/Downloads/a..b.pdf:read".parse::<Capability>().is_ok());
        assert!("fs:~/.config:read".parse::<Capability>().is_ok());
    }

    #[test]
    fn wildcards() {
        assert!(cap("task:*:delegate").covers(&cap("task:org.hubio.x:delegate")));
        assert!(cap("fs:~/tmp:*").covers(&cap("fs:~/tmp/a:delete")));
        assert!(cap("fs:~/tmp/:read").covers(&cap("fs:~/tmp/a:read")));
    }
}
